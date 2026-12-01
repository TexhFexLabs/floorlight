# Phase 8 – UI redesign (block 3)

**Goal:** floorlight looks like the owner's Claude Design redesign on every platform (macOS, Linux, web, kiosk), keeps every feature and every budget, and animates smoothly.

**Spec:** [../design/README.md](../design/README.md) · **ADRs:** [0040](../decisions/0040-ui-design-system-on-egui.md), [0041](../decisions/0041-themes-v2.md), [0042](../decisions/0042-scene-cache-and-backdrop-blur.md), [0043](../decisions/0043-alerts.md), [0031 addendum 19](../decisions/0031-dependency-policy-and-crate-selection.md) · **Steps:** [details/phase-8-ui-redesign-steps.md](details/phase-8-ui-redesign-steps.md)

**Branch and PR:** one branch, `wp/8-redesign`. Commit per to-do and push; CI does not run on branch pushes. The one PR is opened after the phase review (P8.R.1), then CI runs once and the session merges it. Release 1.0.0 (P6.5.3) follows.

Legend: see [phase 1](phase-1-foundation.md). New flag **👁 Preview stop**:
- build and deploy (Mac + ZimaBoard, [docs/dev/preview.md](../dev/preview.md))
- ask the owner in the chat and **wait** for the answer
- build the feedback in, then continue

The order is by priority (owner, 2026-11-30): the core first, the extras later, so the owner can still cut at a preview.

---

## WP8.0 Groundwork

### P8.0.1 Design references, ADRs and plan · S
- **Delivers:**
  - `docs/design/` (spec, mockups, reference PNGs)
  - ADRs 0040–0043 and ADR 0031 addendum 19
  - this phase file and its step plan, `docs/dev/preview.md`, and the master prompt's preview mode
- **Accept:** the owner approved the plan in the chat (2026-11-30).

### P8.0.2 Demo mode · M
- **What:** `floorlight --demo` (and `--role hub --demo`) runs a built-in demo house shaped like the mockup, with a demo source that plays HA entities and Glances metrics and pre-fills 24 h of history.
- **Accept:**
  - the demo starts with no config and no network
  - lamps toggle (optimistic, then confirmed by the demo source)
  - the dashboard shows 24 h charts at once
  - a web client of a `--demo` hub sees the same

## WP8.1 Design system foundation

### P8.1.1 Themes v2 · M
- **What:** six theme files with the mockup values, optional new keys, derivation, `ThemePalette` fields, and migration of the old Blueprint names (ADR 0041).
- **Accept:**
  - the defaults are Obsidian and Papier
  - an old user theme file and an old settings file load
  - contrast tests pass for all six themes

### P8.1.2 Tokens v2 · S
- **What:** `ds::tokens` with the full token set, OKLab mixing, the type scale, radii, spacing, status-pill colours and touch sizes.
- **Accept:** unit tests for mixing and contrast; `style.rs` callers compile against the new tokens.

### P8.1.3 Fonts · M
- **What:** Geist and Geist Mono embedded, egui's default and emoji fonts removed, named families, `ds::text` helpers (eyebrow, display, mono). The Terminal theme maps everything to mono.
- **Accept:**
  - the glyph test is rewritten
  - web first load ≤ 5 MiB gzip (`cargo xtask web-size-check`)
  - binary ≤ 40 MB

### P8.1.4 Icons · M
- **What:** `cargo xtask icons` (SVG → polylines), the vendored Lucide subset plus our own SVGs, `ds::icon::paint`. Every emoji and symbol glyph in the UI is replaced.
- **Accept:**
  - converter unit tests pass
  - `--check` is clean
  - no symbol glyph is left in `ui/src` or the `.ftl` files

### P8.1.5 Motion · S
- **What:** `ds::motion` with the Subtle, Expressive and Reduced modes, easing and springs, and an animation helper that requests repaints only while moving.
- **Accept:** a settled animation produces 0 further frames (test).

### P8.1.6 Layout and density · S
- **What:** `ds::layout` with the Desktop/Compact/Phone breakpoints, the Mouse/Touch density, `columns` and `row`.
- **Accept:** breakpoint and column tests.

### P8.1.7 Input components · L
- **What:** Button, IconButton, Segmented, Switch, Slider (three styles), Stepper, TextField, CodeInput, Checkbox, SwatchRow.
- **Accept:** behaviour tests (value changes, keyboard, OSK hook); the look is checked in the gallery.

### P8.1.8 Surface and data components · L
- **What:**
  - Card, Section, SettingsRow, GlassPanel, FloatingBar, Popover/Menu, Sheet
  - Banner, Toast, DirtyBar, EmptyState, Skeleton
  - Chip, Pill, StatusDot, Avatar, KeyValueGrid
  - Sparkline, AreaChart, CellBar, Table, KpiTile
  - NavRail, TabBar, Header, SideNav
- **Accept:**
  - the AreaChart's dotted mesh is cached per data revision (test)
  - the Sheet snaps to half and full (test)

### P8.1.9 Component gallery · S
- **What:** `floorlight --gallery` and web `?gallery=1`: every component in every state, with a theme and motion switcher.
- **Accept:** it opens natively and in the browser.

### P8.1.10 Preview 1: foundation · S · 👁
- **Show:** the gallery in all six themes, both motion modes, Mac and iPhone (web via the ZimaBoard).
- **Ask:** typography, icons, components, colours.

## WP8.2 Render

### P8.2.1 Scene cache · M · 🧪
- **What:** a persistent scene texture, scene vs UI-only frames, a blit + egui present path, the `scene_renders` counter, and the `ui-anim` bench with its budget (ADR 0042).
- **Accept:**
  - a hover does not render the scene (test)
  - all existing budgets hold
  - `ui-anim` meets 8.3 ms p95 on the ZimaBoard

### P8.2.2 Backdrop blur · M · 🧪
- **What:** a dual-Kawase chain after scene frames only, an egui native texture, GlassPanel sampling, and `QualitySettings::backdrop_blur` (High only).
- **Accept:**
  - snapshot test of a blurred panel
  - no blur pass on UI-only frames (counter)
  - Medium shows the opaque fallback

### P8.2.3 Scene look v2 · M
- **What:** the ground grid with a radial fade, premixed wall side faces with bright tops, the theme `glow` for lamps, and new edge alpha.
- **Accept:** snapshots updated for Metal and lavapipe; the orbit budget holds.

### P8.2.4 3D overlays v2 · M
- **What:**
  - room labels (eyebrow caps, sub line, halo)
  - lamp dots with a dashed drop line, halo and selection ring
  - device callouts (pill on a leader line, icon disc)
  - collision handling that tries the mirrored side before it hides a marker
- **Accept:** the layout tests cover the mirrored candidate; overlap stays resolved.

## WP8.3 Shell

### P8.3.1 Navigation and pages · L
- **What:**
  - the rail (3D, Dashboard, List, Editor for admins; at the bottom the theme popover, Settings and the connection dot)
  - the header (breadcrumb with the house picker, search field, HA chip, bell, identity)
  - the page router (3D, Dashboard, List, Editor, Settings)
  - the Compact rail and the Phone tab bar
- **Accept:**
  - navigation tests
  - the editor entry is hidden for non-admins and in a kiosk without the touch editor
  - the old 3D/Dashboard toggle and ⚙ button are gone

### P8.3.2 3D view chrome · M
- **What:**
  - the title block
  - the tool column (zoom, north, home, walls, layers popover with markers, roof, exploded, saved views and quality)
  - the bottom bar (floors, heatmap, walls)
  - the status text
  - the camera APIs `zoom_step` and `face_north`
- **Accept:** button tests; every function of the old toolbar is reachable.

### P8.3.3 Identity and HA info · S
- **What:**
  - `HaInfo { version, entity_count }` (appended to the protocol)
  - `Welcome` carries the device's own `DeviceInfo`
  - the `device_name` setting (default: the hostname)
  - the header identity block
- **Accept:** protocol round trip; the mock HA's `ha_version` reaches the UI.

### P8.3.4 Banners and HUD · S
- **What:** the four connection banners in the mockup style; the debug HUD in mono.
- **Accept:** the existing HUD tests are adapted.

### P8.3.5 Preview 2: shell and 3D · S · 👁
- **Show:** the demo against `ref/3d.png`, the real house via the ZimaBoard, the iPhone web client, quality High and Medium.

## WP8.4 Detail panels

### P8.4.1 Panel frame v2 · M
- **What:**
  - docked left (Desktop) with the stage shifted, or a bottom sheet (Compact/Phone)
  - the header with "Lamp 1 of 9", ◀ ▶ and ✕
  - title, sub line and chips
  - the "In the room" rows with sparklines
  - "Changed … ago"
- **Accept:** prev/next order and wrap tests; room rows list only the room's bound sensors.

### P8.4.2 Device panels · M
- **What:** light per the mockup; switch, contact, sensor (AreaChart), cover, climate, fan, lock and trigger in the same language.
- **Accept:** the existing device panel tests pass with the new widgets.

### P8.4.3 Media panel · M
- **What:** artwork card, transport, volume, source, the Apple TV d-pad, Sonos group chips.
- **Accept:** the existing media tests pass.

### P8.4.4 Floating card, station, server · S
- **What:**
  - the floating info card for server/media/door callouts ("Open dashboard", "Hide")
  - the station/HydroNode panel
  - the server overlay
- **Accept:** opening and hiding tests.

## WP8.5 New functions

### P8.5.1 Alerts · M
- **What:**
  - `core/src/alerts.rs` (the rules of ADR 0043)
  - the appended `ServerMsg::Alerts` and the replica field
  - `hub.toml [alerts]` thresholds
- **Accept:** rule tests with a mock clock; the message is sent only on change; no per-frame work.

### P8.5.2 Notifications UI · S
- **What:** the bell badge and popover, the title-block line, the marker tint; a click flies to the object or opens the dashboard; "Hide" is local.
- **Accept:** flow tests.

### P8.5.3 Command palette · M
- **What:**
  - ⌘K, Ctrl+K and `/`
  - an index of rooms, objects, entities, dashboards, settings pages and actions
  - subsequence scoring, keyboard and touch use, the OSK
- **Accept:** scoring and ranking tests; action dispatch tests.

## WP8.6 Pages

### P8.6.1 Glances extensions · S
- **What:** network, load, uptime, sensors (CPU temperature), container uptime, system info.
- **Accept:** parse tests on recorded bodies.

### P8.6.2 Dashboard page v2 · L
- **What:**
  - the header with server tabs and a Thresholds button
  - the KPI row
  - CPU 24 h chart, disks, services table, network
  - the generic tile grid
  - the dashboard setup restyled
- **Accept:** the existing dashboard tests are adapted; tiles without data are hidden.

### P8.6.3 Settings page v2 · L
- **What:**
  - a full page with SideNav and draft forms with the DirtyBar
  - all tabs of the spec §5.4, including the new rows (motion, device name, alert thresholds, HA status card, data sources)
- **Accept:**
  - Save and Discard tests
  - leaving with a dirty draft asks first
  - every setting from before phase 8 is present

### P8.6.4 List page · M
- **What:** search, the tabs Objects/Devices/Unplaced, groups by floor and room, rows with value and sparkline, inline switch, "Show in 3D"; editor actions Place and Assign.
- **Accept:** the list tests are adapted; "Show in 3D" switches the page, flies to the object and opens its panel.

### P8.6.5 Pairing and first run · M
- **What:** the web `pair.html` per the mockup (Geist woff2, code boxes, works without JS), the native pairing dialog, the first-run page.
- **Accept:** the hub serves the fonts; the pairing flow tests pass.

### P8.6.6 Preview 3: panels, alerts, search, pages · S · 👁
- **Show:** the demo against `ref/dashboard*.png`, `ref/settings*.png` and `ref/pairing*.png`; the real house; the iPhone.

## WP8.7 Editor

### P8.7.1 Editor shell · L
- **What:**
  - the context bar (floor, Plan/3D/Wall, undo/redo, thickness, triggers, dashboards, import, PIN, save)
  - the tool rail
  - the inspector panel
  - the plan view restyled
- **Accept:** the editor tests are adapted; every editor function is reachable.

### P8.7.2 Editor forms and touch input · M
- **What:** room, station, floors, triggers and picker; the gizmo; the elevation view; the PIN pad; the on-screen keyboard.
- **Accept:** the existing tests pass; touch targets are ≥ 44 at Touch density.

### P8.7.3 Preview 4: editor · S · 👁

## WP8.8 Responsive, motion, finish

### P8.8.1 Phone layout · M
- **What:** the tab bar, sheets, settings as list → detail, a one-column dashboard, list cards, safe-area insets in the web client.
- **Accept:** layout tests at 390×844.

### P8.8.2 Kiosk 800×480 and touch density · S
- **Accept:** layout tests at 800×480 show nothing clipped, and the OSK fits.

### P8.8.3 Motion pass · M
- **What:** all transitions of the spec §4.4; Expressive (springs, stagger, a bounded pulse); Reduced at quality Low.
- **Accept:** idle is 0 frames after any animation (test per animation kind).

### P8.8.4 Theme audit · S
- **Accept:** contrast tests over all themes; the Papier scene and panels are checked in the preview.

### P8.8.5 Strings, docs, screenshots · S
- **What:** every new string in DE/EN; `docs/guide` updated; README screenshots from the demo mode; CHANGELOG.

### P8.8.6 Performance verification · S · 🧪
- **What:** every bench scenario on the ZimaBoard, including `ui-anim`; Mac report; web size; RSS. Written to `docs/perf/redesign.md`.

### P8.8.7 Preview 5 · S · 👁
- **Show:** everything: Mac (demo and real), ZimaBoard hub, iPhone, 800×480 window, all themes.

## Additions after preview 4 (owner, 2026-12-01)

The owner asked for these after preview 4 (design [§11](../design/README.md), ADRs [0044](../decisions/0044-floor-views-v2.md)–[0048](../decisions/0048-home-assistant-add-on.md)). Everything is part of 1.0.0 (U21). They start after 👁 preview 5 (P8.8.7) and end with 👁 preview 6 (P8.14.3), then the phase review.

## WP8.9 Scene polish

### P8.9.1 Wall end caps and clean wall lines · M · 👤
- **What:**
  - End-cap quads on every mitre and free wall end, on the wall's slot, plus their feature edges (ADR 0044).
  - Look at the wall edge lines for doubled or broken lines at joins.
  - 👤 The owner sends a screenshot of the see-through corner first.
- **Accept:**
  - `mitre_has_end_cap`, `free_end_has_end_cap`
  - snapshot of a corner with one wall low and one high (Metal and lavapipe)
  - the owner's corner looks closed

### P8.9.2 Earlier cutaway · S
- **What:** `CUTAWAY_DOT` from 0.2 to about −0.1 (start value; tuned at preview 6).
- **Accept:** `cutaway_dot_lowers_wider_arc`; the existing cutaway tests are adapted.

### P8.9.3 Lifted floors and faded hidden markers · M
- **What:**
  - In "All", floors are lifted by `i × 0.5 m`, animated.
  - Markers and callouts under a higher visible slab fade to 35 % and 85 % size; hover, selection and an open panel bring them back.
  - The occlusion test runs on camera, view or house change only.
- **Accept:**
  - `all_floors_are_lifted`, `marker_under_upper_slab_is_hidden`, `marker_beside_upper_slab_is_not`, `hidden_marker_full_on_hover`
  - `alloc_orbit` stays green
  - the orbit budget holds

### P8.9.4 Right-side chrome: floor stack, heatmap and walls buttons · M
- **What:**
  - The floor stack under the tool column: plates per floor, the name on hover, "All" on top, a double-click for exploded.
  - Walls and heatmap as tool buttons with popovers.
  - The bottom segmented bar is removed.
  - Phone and Compact variants.
- **Accept:**
  - `floor_stack_selects_floor`, `floor_stack_all_and_exploded`, `walls_popover_sets_mode`, `heatmap_popover_sets_value`
  - every old bottom-bar function is reachable
  - `kiosk_800x480_nothing_clipped` and `phone_390x844_nothing_clipped` still pass

### P8.9.5 Halftone rooms and mini legend · M
- **What:**
  - The floor shader draws a world-space dot grid inside rooms that have a value (dot colour from the ramp, radius by value) plus a dashed room outline.
  - The title block shows the mini scale with one dot per room; hovering a dot highlights its room.
  - The old legend box is removed.
- **Accept:**
  - snapshot of the halftone on a two-room floor
  - `legend_dots_one_per_room_with_value`, `legend_hidden_when_heatmap_off`, `legend_hover_highlights_room`

### P8.9.6 Quality Ultra · M · 🧪
- **What:** `Quality::Ultra`: SSAA 1.5× capped at 4096, half-res SSAO, 16-tap PCF, AA edge quads. Desktop only; the `orbit-ultra` Mac scenario (ADR 0045).
- **Accept:**
  - `ultra_preset_values`, `ultra_scale_capped_at_4096`, `auto_never_picks_ultra`, `ultra_hidden_on_web_and_kiosk`
  - an Ultra snapshot (Metal)
  - `orbit-ultra` p95 ≤ 16.7 ms on the Mac (report-only venue), or numbers to the owner

## WP8.10 Objects

### P8.10.1 Shape kit and mesh atlas · L
- **What:**
  - `house/src/shapes.rs`: `RoundedBox`, `Lathe`, `Extrude`, each with two LODs.
  - `render`: a static object mesh atlas with instanced draws per shape, and feature edges from the crease pass (ADR 0046).
  - The existing presets keep rendering through the atlas.
- **Accept:**
  - `rounded_box_is_closed_and_bounded`, `lathe_profile_revolves`, `extrude_l_outline`, `low_lod_has_fewer_triangles`
  - render snapshots unchanged for the old presets (or updated on purpose)
  - `alloc_orbit` green

### P8.10.2 Object drafts and gallery tab · M
- **What:** 2–3 drafts each for sofa, bed, kitchen, lamp, speaker and sensor in the Soft Minimal style; a gallery tab "Objects" (`--gallery`, `?gallery=1`) with an orbiting preview per draft.
- **Accept:** the gallery opens natively and on the web; a snapshot per group.

### P8.10.3 Preview 5b: object drafts · S · 👁
- **Show:** the object gallery on the Mac (High and Ultra) and the web, and the demo house furnished with the drafts.
- **Ask:** which draft per group, the level of detail, and edge lines yes/no.

### P8.10.4 Full catalogue · L
- **What:**
  - About 45 objects per design §11.3, built on the chosen drafts. Lamps and sensors keep their kind and get an optional `look` (ADR 0046).
  - Library groups in the editor.
  - Old ids map to new shapes.
  - The demo house is refurnished.
- **Accept:**
  - `every_catalogue_id_builds_within_u16`, `old_preset_ids_map`, `catalogue_has_every_group`
  - the orbit budget with the furnished demo house holds on the ZimaBoard (🧪 in P8.14.2)

## WP8.11 Bottom bars

### P8.11.1 Media pill · M
- **What:**
  - Active-player rules (last started, pin, switch chip).
  - Artwork, title, artist and transport.
  - Position interpolated from `media_position` and `media_position_updated_at`, with a 1 Hz UI tick only while playing and visible; seek when the player supports it.
  - Group and Source popovers.
  - Device settings: show/hide, pinned player, extra players (ADR 0047).
- **Accept:**
  - `active_player_is_last_started`, `pinned_player_wins`
  - `tick_only_while_playing_and_visible`, `tick_off_when_dimmed`
  - `position_interpolates`, `seek_only_with_feature`
  - `group_popover_joins_and_unjoins`, `source_popover_selects`
  - the `ui-anim` "playing" case: 1 frame per second, 0 scene renders

### P8.11.2 Quick access pill · M
- **What:**
  - `hub.toml [quick]` (admin, Settings → Hub) and the device override `quick = "hub" | "hidden" | [list]` (Settings → This device).
  - An entity picker (palette-style) for 1–10 entries.
  - Toggle, run and mode chips.
  - The default list reaches every role in a new appended `QuickList` message (hub settings are admin-only).
- **Accept:**
  - `quick_list_reaches_viewer_and_controller`, `quick_device_override_hidden_and_list`, `quick_rejects_unsupported_domain`, `quick_max_10`, `select_chip_sets_option`, `toggle_chip_is_optimistic`
  - a protocol round trip of the hub settings

## WP8.12 Editor and platform

### P8.12.1 Placement ghost · S
- **What:** the chosen object, door or window follows the pointer before the click, snapped as the final placement; Esc or a right-click drops it.
- **Accept:** `ghost_follows_pointer_snapped`, `ghost_opening_snaps_to_nearest_wall`, `esc_drops_ghost`, `click_places_where_ghost_was`.

### P8.12.2 macOS unified title bar · M · 👤
- **What:**
  - A transparent, full-size title bar.
  - Traffic lights centred on the header row at the top of the rail, kept in place after a resize and a fullscreen exit.
  - The logo below them.
  - The empty header area drags the window, and a double-click zooms.
  - Uses `objc2-app-kit` (ADR 0031 addendum 21). A short spike first checks that the header widgets still get clicks.
- **Accept:**
  - `header_drag_area_excludes_widgets`, `rail_head_reserves_traffic_lights_on_macos`
  - 👤 the owner checks the look and the dragging on the Mac

### P8.12.3 Pairing polish · S
- **What:** a copy button, a live mm:ss countdown and an expiry bar, and "Pair a device" in the connection-dot popover and the palette (admin only).
- **Accept:** `countdown_ticks_only_while_code_shown`, `copy_puts_code_on_clipboard`, `pair_entry_admin_only`.

## WP8.13 Home Assistant add-on

### P8.13.1 Hub add-on mode · M
- **What:**
  - Detect `SUPERVISOR_TOKEN`; connect to `ws://supervisor/core/websocket`; use `/data` for config and houses.
  - Spike first: can the Supervisor token read `config/auth/list`? If not, use the `admin_users` fallback.
- **Accept:** `addon_mode_uses_supervisor_ws`, `addon_paths_under_data`, `admin_list_cached`, `admin_users_fallback`.

### P8.13.2 Ingress listener and auth · M
- **What:**
  - A second listener (7421) that accepts only `172.30.32.2` and maps `X-Remote-User-*` to a role (HA admin → admin, else controller) as a session.
  - Every URL is prefixed with `X-Ingress-Path`.
- **Accept:** `ingress_rejects_other_peers`, `ingress_maps_admin_and_user`, `ingress_paths_are_prefixed`, `ingress_websocket_upgrades`.

### P8.13.3 Web client under ingress · M
- **What:**
  - Relative URLs for the WebSocket, fonts, artwork and assets.
  - No pairing page in the panel.
  - The house is cached in `localStorage` for a fast re-mount.
- **Accept:** `relative_urls_under_prefix`, `cached_house_shows_before_connect`; the wasm check passes.

### P8.13.4 Image, add-on repo and docs · M · 👤
- **What:**
  - A release workflow job that builds the multi-arch images (amd64, aarch64) to GHCR.
  - The new public repo `TexhFexLabs/floorlight-ha` (`repository.yaml`, `config.yaml` with ingress, `panel_admin: false`, options `log_level` / `web` / `direct_port` / `admin_users`, `DOCS.md`, icon, logo, DE/EN translations).
  - `docs/guide/home-assistant-addon.md`.
- **Accept:**
  - The image runs locally with a mock Supervisor (testkit).
  - 👤 The owner adds the repo URL in HA OS, installs the add-on, and opens the panel on the Mac, the iPhone HA app and via Nabu Casa, as an admin and as a non-admin user.
  - 👤 Creating the repo and making the GHCR package public needs the owner's OK (an outward-facing action).

## WP8.14 Finish of the additions

### P8.14.1 Strings and docs · S
- **What:** every new string in DE/EN; `docs/guide` (floor stack, media and quick bars, Ultra, add-on); README screenshots redone from `--demo`; CHANGELOG.

### P8.14.2 Performance of the additions · S · 🧪
- **What:**
  - On the ZimaBoard: every scenario again with the furnished demo house, plus the `ui-anim` "playing" case.
  - On the Mac: `orbit-ultra`.
  - Web size and RSS.
  - Appended to `docs/perf/redesign.md`. A miss goes to the owner with numbers.

### P8.14.3 Preview 6: final · S · 👁
- **Show:** everything from WP8.9–WP8.13 on every venue (Mac demo and real house, High and Ultra, the ZimaBoard hub, the iPhone, 800×480, the HA panel), with the cutaway angle and the floor lift tuned live.
- **Ask:** the go for the phase review.

## WP8.R Review and merge

### P8.R.1 Phase 8 review · M
- **What:** mode B. A fresh reviewer writes `docs/reviews/phase-8.md` (covering WP8.0–WP8.14, ADRs 0040–0048); critical and important findings are fixed on the branch.

### P8.R.2 PR, CI, merge · S
- **What:** one PR (checklist; to-do IDs; screenshots), one CI run, fixes if red, merge.

### P8.R.3 Release candidate · S
- **What:**
  - With the owner's OK in the chat (a tag push is outward-facing), tag `v1.0.0-rc.1` on `main`.
  - The release workflow builds the **draft** pre-release: `.deb`, tarballs, `floorlight-<version>-macos.zip`, and the add-on images `floorlight-addon-{amd64,aarch64}:1.0.0-rc.1` on GHCR.
  - The add-on repo `floorlight-ha` gets `version: 1.0.0-rc.1`.
  - The release workflow accepts `-rc.N` tags and marks them as pre-releases.
- **Accept:** the draft has every artefact; `docker pull` of both images works anonymously; the add-on repo shows version 1.0.0-rc.1 in HA's add-on store.

### P8.R.4 Owner acceptance: clean install · S · 👤 · hard wait
- **What:** the owner wipes floorlight from the ZimaBoard and the MacBook and sets everything up from scratch, following only the guides:
  1. `docs/guide/clean-slate.md` (new): what to stop and delete on the ZimaBoard (hub process, binary, config and data dirs; **not** the CI runner) and on the Mac (app, config, data, cache, keyring entries), with exact commands and a "check that it is gone" line each.
  2. `docs/guide/home-assistant-addon.md`: add the repository, install, start, open "floorlight" in the sidebar, draw or import the house.
  3. `docs/guide/install.md` (macOS part): download the zip from the draft release, install, open it, connect to the add-on hub, pair with a code issued in the panel.
- The session writes a German checklist for the owner into the chat (what to do, what to look at) and **waits**. Every problem the owner reports is fixed test-first on `wp/8-rc-fixes` (PR, CI, merge), followed by a new `-rc.N`, until the owner says go.
- **Accept:** the owner's go in the chat.

Then P6.5.3 (release 1.0.0).
