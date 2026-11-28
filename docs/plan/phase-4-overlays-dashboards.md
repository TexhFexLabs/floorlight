# Phase 4 – Overlays and dashboards

**Goal:** floating information and controls live in the 3D scene: media, room climate, weather/HydroNode, servers. A dashboard page shows server health with 24 h history.

Legend: see [phase 1](phase-1-foundation.md). The step-level plan is written when the phase starts.

---

## WP4.1 Overlay system · branch `wp/4.1-overlays`

### P4.1.1 Overlay framework · M
- **Crates:** ui, core.
- **Accept:**
  - `trait OverlayWidget` defines `anchor()`, `priority()`, `importance()`, `size_hint()` and `ui()`.
  - Each overlay sits at the projected anchor (object or room centroid), at constant screen size.
  - It fades over 0.6–1.0 of the max distance.
  - When overlays overlap, the one with lower priority is hidden. The layout is stable: no flicker during orbit, using a 4 px hysteresis.
  - Marker density can be set to None / Important / All. Per device, the setting is always, when active, or never.
  - Snapshot tests cover overlap resolution.
- **Deps:** P2.1.1

### P4.1.2 Redraw policy under live traffic · M · 🧪
- **Accept:**
  - Dirty tracking: an entity change marks a redraw only if the entity is bound to something visible. "Visible" means the current floor, a visible overlay, an open panel, or the open dashboard page.
  - All changes arriving between two frames are coalesced into one frame.
  - Numeric display values refresh at most 1×/s.
  - State flips are never throttled.
  - Bench `idle` with `NoiseTraffic` (50 changes/s on unbound entities, 1/s on one visible sensor): ≤ 1 frame/s and CPU < 2 % on the ZimaBoard.
- **Deps:** P4.1.1, P1.2.3

### P4.1.3 Room labels and climate badges · S
- **Accept:**
  - The room name label appears once the camera is closer than a configurable zoom distance.
  - Climate badges show temperature, humidity, CO₂ and generic numeric values. Formatting follows the locale and unit; `unavailable` displays as "–".
- **Deps:** P4.1.1

### P4.1.4 Heatmap · M · 👤
- **Crates:** render, ui.
- **Accept:**
  - A per-floor scalar field texture, at most 512², tints the room floors.
  - Value choices: temperature, humidity or CO₂.
  - Fixed default scales:
    - temperature 16–28 °C
    - humidity 30–70 %
    - CO₂ 400–1600 ppm
  - A legend is shown; the heatmap is a toggle.
  - Snapshot test.
  - 👤 Optics check.
- **Deps:** P4.1.3

## WP4.2 Media · branch `wp/4.2-media`

### P4.2.1 Media card · M · 👤
- **Accept:**
  - The card shows title, artist and artwork.
  - Artwork is fetched via `ureq` through the HA `entity_picture` proxy URL with auth, scaled to 256², and kept in an LRU cache of 16.
  - Controls: play/pause, next, previous, volume slider (rate-limited like other sliders), source list.
  - Play/pause and volume also sit directly on the overlay card.
  - 👤 Checked with the real Apple TV, TV and Sonos.
- **Deps:** P4.1.1

### P4.2.2 Sonos groups · S · 👤
- **Accept:**
  - The panel shows `group_members`; the user can join or unjoin players via `media_player.join` / `unjoin`.
  - The grouped state shows on every member's overlay.
  - 👤 Real Sonos test.
- **Deps:** P4.2.1

### P4.2.3 Apple TV remote · S · 👤
- **Accept:**
  - When the media player has a sibling `remote.*` entity (same device, or assigned manually), the panel shows a d-pad plus select, menu, home and play/pause.
  - Buttons send `remote.send_command`.
  - 👤 Real Apple TV test.
- **Deps:** P4.2.1

## WP4.3 Weather station and HydroNode · branch `wp/4.3-station`

### P4.3.1 Station widget · M
- **Accept:**
  - The widget binds to an HA device, or to a manual entity list when the registry is not permitted.
  - The user picks the values shown and their order.
  - The widget can be placed indoors or outdoors.
  - Only current values are shown, never a forecast.
- **Deps:** P4.1.1, P2.2.7

### P4.3.2 HydroNode profile · M · 👤
- **Accept:**
  - The HydroNode profile shows an incident badge, coloured by the highest severity.
  - The AQI band sets the widget's accent colour.
  - The panel shows the analysis summary, findings and recommendations.
  - The profile subscribes to `hydronode_incident` and `hydronode_analysis` events.
  - Fixtures are recorded from the owner's HA.
  - It follows the contract in SPEC §16; any deviations found update SPEC.
  - 👤 The owner captures the fixtures (`cargo xtask capture-ha --entities 'sensor.*hydronode*'` writes a redacted JSON file).
- **Deps:** P4.3.1

## WP4.4 Server dashboards · branch `wp/4.4-dashboards`

### P4.4.1 DataSource trait, HA source and history buffers · M
- **Crates:** sources, core.
- **Accept:**
  - `trait DataSource` defines `series()` and `poll_or_push`. The HA entity source pushes through the existing connection.
  - `HistoryStore` holds 1-minute buckets for 24 h, up to 256 series. Each bucket records min/avg/max as f32.
  - A hard cap of about 3 MB is asserted by a test. Nothing is written to disk.
- **Deps:** P1.3.1

### P4.4.2 Backfill from the HA recorder · S
- **Accept:**
  - On start, and after a reconnect, the store requests `history/history_during_period` for its bound series, covering 24 h with `minimal_response`.
  - Requests are batched at 20 entities each and bounded in time.
  - A failure leaves the buffers empty and does not crash.
  - Tested against the mock with a canned history.
- **Deps:** P4.4.1

### P4.4.3 Dashboard page · M · 👤
- **Accept:**
  - A tile grid lists servers, reachable by tab or swipe.
  - Default tiles: CPU %, load, temperature, RAM, disk per mount, net rx/tx, uptime, services/containers up/down.
  - Each tile has warning and critical thresholds with colouring.
  - Sparklines and line charts are drawn with the egui painter, with no allocation per frame for buffers that did not change.
  - Live values refresh every 5 s.
  - 👤 Layout feedback.
- **Deps:** P4.4.2

### P4.4.4 Server object mini overlay · S
- **Accept:**
  - The server/rack preset object shows CPU and RAM bars and its status.
  - A warning or critical state shows a marker.
  - Tapping it opens that server's dashboard page.
- **Deps:** P4.4.3, P4.1.1
