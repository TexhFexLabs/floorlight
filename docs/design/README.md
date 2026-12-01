# floorlight UI redesign – design specification

> Status: approved by the owner on 2026-11-30 (decisions in the chat, recorded below as **[U]**). Calls Claude made on its own are marked **[C]**.
> Plan: [phase 8](../plan/phase-8-ui-redesign.md) · Steps: [details](../plan/details/phase-8-ui-redesign-steps.md) · ADRs: [0040](../decisions/0040-ui-design-system-on-egui.md), [0041](../decisions/0041-themes-v2.md), [0042](../decisions/0042-scene-cache-and-backdrop-blur.md), [0043](../decisions/0043-alerts.md)

## 1. Why

The app is fast and complete, but it looks like a default egui demo:
- stock egui widgets
- the Ubuntu font
- emoji and Unicode symbols as icons, which render as boxes on macOS

The owner designed a new look in Claude Design: a black "mission control" style with glass panels, light-weight display type, hairlines and small status dots. The goal of phase 8 is that floorlight **looks exactly like that design**, on every platform (macOS, Debian/Linux, the web client, the kiosk), while keeping every performance budget and every existing feature.

**Success:**
- The owner puts a screenshot next to the reference PNG and sees the same design.
- Every feature of today's app is reachable and styled in the same language.
- Animations are smooth: UI-only changes cost a blit plus egui, not a 3D frame.
- Idle still draws 0 frames.

**Anti-goals (a failure even if it works):**
- a second UI stack (HTML/webview) next to egui
- a budget silently loosened
- a feature lost because the mockup did not show it
- emoji or Unicode symbols used as icons anywhere
- a look that differs between native and web

## 2. Source material

| Path | What |
|---|---|
| `mockups/*.dc.html` | The six Claude Design screens (HTML + inline JS). They render in a browser with internet access (React and Babel come from unpkg): serve the folder with any static server and open a file. `theme.js` holds the six theme palettes. |
| `ref/*.png` | Renders of the mockups in the Obsidian theme (Chrome, 1440×900; `*-full.png` at 1440×2400; `3d-narrow.png` at 820×1180). **These are the visual reference for every preview.** |
| `mockups/claude-design-sync.md` | Claude Design's own map from screens to repo files. |

The owner's inspiration screenshots (third-party products) are **not** in the repo for copyright reasons. In short, they show:
- a dark mission-control map with glass callouts and leader lines
- floating cards with sparklines
- a KPI row with dotted area charts

The mockups already carry that language.

### Screen map

| Mockup | App page | Code today |
|---|---|---|
| Floorlight 3D | 3D view (stage, title block, tool column, segmented bar, markers, detail panel, floating info card) | `ui/src/app/shell.rs`, `ui/src/panel.rs`, `ui/src/devices/*`, `ui/src/overlay/*`, `ui/src/chrome.rs` |
| Floorlight Dashboard | Dashboard page (server dashboards) | `ui/src/dashboard/*` |
| Floorlight Einstellungen | Settings page (full page, not a window) | `ui/src/panels/settings.rs`, `hub_settings.rs`, `devices.rs` |
| Floorlight Koppeln | Web pairing page, native pairing dialog, connection banners | `hub/web/pair.html`, `ui/src/panels/pairing.rs`, `ui/src/hud.rs` |
| Floorlight Themes | Theme files + the theme gallery in Settings → Hub (the page itself is a design document, not an app screen) | `app/themes/*.toml`, `ui/src/ds/tokens.rs`, `ui/src/app/theme.rs` |
| FL Sidebar | Navigation rail | new |

## 3. Decisions (owner, 2026-11-30)

| # | Topic | Decision |
|---|---|---|
| U1 | UI technology | **egui stays**. Build a design system module `crates/ui/src/ds/` and rebuild every screen on it. No Iced, no Slint, no webview, no Vello (ADR 0040). |
| U2 | Icons | **Vector paths from SVG**: `cargo xtask icons` converts vendored SVGs (Lucide subset, ISC, plus our own) into Rust polylines. egui strokes them. No emoji, no Unicode symbols, no icon font. |
| U3 | Glass | **Scene cache + real backdrop blur at quality High**. At Low/Medium (and Pi/kiosk) glass panels are ~90 % opaque without blur (ADR 0042). |
| U4 | Navigation | Rail with 3D, Dashboard, List, Editor (admin only), and at the bottom the theme popover, Settings and the connection dot. Pairing becomes the first-run screen plus Settings → Devices. The theme gallery moves to Settings → Hub. |
| U5 | Phone and kiosk | Claude derives the layouts and the owner reviews them in a preview. |
| U6 | Notifications | Own rules in the core: open doors/windows, dashboard thresholds, unavailable bound devices, low battery. A bell with a list; a click flies to the object (ADR 0043). |
| U7 | Search | Full command palette (⌘K / Ctrl+K) over rooms, objects, entities, dashboards, settings pages and actions. |
| U8 | 3D look | Design-near and cheap: new theme colours, a ground grid fading at the edge, premixed wall side faces with bright top faces, lamp drop lines and halos, glow in the theme's `glow` colour. No real transparency. |
| U9 | Themes | Six new themes (Obsidian, Graphit Lime, Terminal, Ember, Blueprint Nacht, Papier); the defaults are Obsidian (dark) and Papier (light). Old "Blueprint dark/light" settings migrate to Blueprint Nacht and Papier. Old user theme files keep working (ADR 0041). |
| U10 | Previews | **Stop and ask** at fixed milestones: build, start on the Mac, deploy hub + web to the ZimaBoard, tell the owner what to look at, wait for the answer. |
| U11 | Tests | **Targeted**: TDD for logic. Existing UI tests are adapted, plus a few new flow tests. The look is verified in previews, not with per-widget pixel tests. |
| U12 | Dashboard data | Extend the Glances source (network, load, uptime, CPU temperature, container uptime, system info). The server dashboard gets the design layout. |
| U13 | Device identity | The header shows the device name (a client uses its pairing name; hub and standalone get a "Device name" setting that defaults to the hostname) and its role. |
| U14 | Motion | Switchable: **Subtle** (default) / **Expressive**, plus **Reduced** (automatic at quality Low and when the setting asks for it). |
| U15 | Object/device list | **Its own full page** (not a side panel). A row action jumps to the 3D view, flies to the object and opens its panel. |
| U16 | Editor | **Re-arranged in the design style**: a tool rail on the left, an inspector panel on the right, a context bar on top. |
| U17 | Repo | The mockup HTML and the rendered PNGs are committed. The inspiration images are not. |
| U18 | Workflow | One big branch `wp/8-redesign` (block 3). Commit per to-do and push. **No PR and no CI until the very end**; then the phase review, one PR, one CI run, merge, then release 1.0.0 (P6.5.3). |
| U19 | Preview data | **Real house and a demo mode.** `floorlight --demo` (also `--role hub --demo`) runs a built-in demo house that matches the mockup (ground floor with living room, kitchen, bedroom, bath and office; 9 lamps; TV; front door; homelab server). A demo source plays scripted HA entities and Glances metrics and pre-fills 24 h of history, so the side-by-side with `ref/*.png` works at once. Each preview shows the demo and the owner's real house through the ZimaBoard hub. The demo mode also produces the README screenshots. |
| U20 | Scope | **Everything is required for 1.0.0, ordered by priority.** Core first (design system, shell, 3D, panels, pages, editor), extras later (Expressive motion, phone polish), so the owner can still cut at a preview. |

## 4. Design system (`crates/ui/src/ds/`)

### 4.1 Tokens

These come from the theme file; [ADR 0041](../decisions/0041-themes-v2.md) has the derivation when a field is missing:
- surfaces: `bg`, `surface`, `panel`, `card`
- text: `text`, `dim`, `faint`
- accent: `accent`, `on_accent`
- status: `ok`, `warn`, `alert`, `info`
- scene: `wall`, `floor`, `block`, `edge`, `glow`
- lines and overlays: `line` (7 % text on dark, 8 % on light), `line2` (13 % / 15 %), `glass` (`panel` at 84–90 %), `shade` (the shadow colour)

Colour mixing uses **OKLab** (`ds::color::mix_oklab`). It matches the mockup's `color-mix(in oklab, …)`.

| Token | Value |
|---|---|
| Type scale (logical px) | eyebrow 10.5 (uppercase, +0.16 em tracking) · small 11.5 · body 12.5 · title 14 · section 20 · display 26 / 33 (Light 300). About 7 % under the mockup's CSS sizes (owner, preview 1) |
| Radii | 6 (chips), 8 (buttons), 10 (inputs, tool buttons), 14 (sections, cards), 16 (panels), 18 (large cards), 999 (pills) |
| Spacing | 4 · 8 · 12 · 16 · 20 · 24 · 28 |
| Hairline | 1 px `line`; card border 1 px `line`; floating surfaces 1 px `line2` |
| Shadow | floating panels: 0 30 80 `shade`; popovers: 0 24 60 `shade` (egui `Shadow`) |
| Touch | mouse density: control height 30–36; touch density (kiosk, phone, touch input seen): minimum 44 × 44 for anything tappable |
| Status pill | fill 12 %, border 35 % of the status colour, text in the full status colour |

**Contrast rules (tested over all six themes)** [C]:
- `text` ≥ 7:1 on `panel`
- `dim` ≥ 4.5:1 on `panel`, `card` and `surface`
- `faint` ≥ 3:1 on `panel`, `card` and `surface`, and only for non-essential text (hints, axis labels)
- status text ≥ 3:1 on its own pill (12 % fill) on every surface; `on_accent` ≥ 4.5:1 on `accent`
- Theme audit (P8.8.4): the given `faint` of Obsidian, Papier, Graphit Lime and Ember was 2.8–2.9:1 on `card`; `dim` and `faint` are now nudged against all three surfaces

The mockup's Obsidian `faint` (#5f5f68 on #111113, ≈ 2.9:1) is nudged up until it passes.

### 4.2 Typography

- Geist (Light 300, Regular 400, Medium 500, SemiBold 600) and Geist Mono (Regular 400, Medium 500), static TTFs under SIL OFL 1.1 in `crates/ui/assets/fonts/`, registered as named egui font families.
- egui's default fonts and emoji fonts are removed (`default_fonts` and `monochrome_emoji_fonts` off).
- Numbers that must line up (values, codes, IDs, entity ids, times in tables) use Geist Mono.
- Big numbers are always Light.
- The Terminal theme sets `font = "mono"`: every family maps to Geist Mono.
- Text shadows do not exist in egui. Room labels get a soft halo (the label drawn in `bg` at 4–8 offsets with low alpha, then the label) [C].

### 4.3 Icons

- Sources: `crates/ui/assets/icons/*.svg`, 24×24, stroke-based. Lucide for the general set (ISC, the version recorded in `assets/icons/README.md`), plus our own: the floorlight cube logo and anything Lucide lacks.
- `cargo xtask icons` flattens path/circle/rect/line/polyline/polygon/ellipse into polylines (arcs and Béziers flattened to 0.05 units). It writes `crates/ui/src/ds/icons_gen.rs` with an `Icon` enum and `const` point data.
- `--check` mode fails when the generated file is stale; a unit test runs it.
- Drawing: `ds::icon::paint(painter, Icon, rect, colour, stroke_width)` with round caps and joins (stroke 1.6 in the rail, 1.7–1.8 in buttons, 2.0–2.2 in marker discs).
- **No emoji or Unicode symbol in any UI string.** A test scans `ui/src` and the `.ftl` files. Allowed: typographic characters Geist covers (· – … ° ² ₂ → ←).

### 4.4 Motion

| Mode | Behaviour |
|---|---|
| Subtle (default) | 120–220 ms, ease-out cubic. Panel slide (200), sheet (220), segmented pill slide (160), switch knob (150), hover fade (120), number count-up (300, values only on first show), card fade (160), camera fly-to (450, ease-in-out) |
| Expressive | Like Subtle, plus a critically damped spring with a slight overshoot for panels and the pill, a staggered list entry (30 ms per row, at most 8 rows), and a warning glow pulse on alert markers (at most 3 pulses, then steady) |
| Reduced | Fades only, at most 120 ms; camera cuts instead of flying. Automatic at quality Low; selectable in Settings |

Hard rule: an animation requests repaints only while it moves. Idle after settling = 0 frames (tested).

### 4.5 Layout

| Breakpoint | Rule | Chrome |
|---|---|---|
| Desktop | width ≥ 1000 and height ≥ 560 | rail 64, header 56, detail panel 330 docked left (the stage shifts right) |
| Compact | 600 ≤ width < 1000, or height < 560 (kiosk 800×480) | rail 56, header 48, no search field (search icon opens the palette), detail panel as a bottom sheet |
| Phone | width < 600 | no rail: bottom tab bar (3D, Dashboard, List, Settings); compact header; panels as bottom sheets with half/full snap; settings as list → detail navigation |

- `ds::layout::columns(available, min_width, gap)` replaces CSS `grid auto-fit`.
- `ds::layout::row` lays out label/help on the left and the control on the right, and wraps the control under the label when it is narrow.
- Density is Touch when the kiosk flag is set, the window is Phone, or the last pointer event was touch.

### 4.6 Components

Every component takes `&Tokens` (via `ds::tokens(ctx)`) and has a light and a dark look, a hover state (mouse only), a pressed state, a disabled state and a focus ring (keyboard).

- **Inputs:**
  - `Button` (primary/secondary/ghost/danger; icon + label; sizes S/M/L)
  - `IconButton` (glass tool button 40, plain 28/44)
  - `Segmented` (sliding pill; optional eyebrow heads and separators, as in the bottom bar)
  - `Switch`
  - `Slider` (styles: thin accent; thick gradient bar for brightness; gradient track with ring knob for colour temperature)
  - `Stepper`
  - `TextField` (plain, mono, password; OSK hook)
  - `CodeInput` (six boxes, auto-advance)
  - `Checkbox`
  - `SwatchRow`
- **Display:**
  - `Chip`, `Pill` (status), `StatusDot` (with a ring)
  - `Avatar` (initials)
  - `Eyebrow`, `Display` (big light number with unit)
  - `KeyValueGrid` (the info grid in Settings)
- **Surfaces:**
  - `Card`, `Section` (eyebrow title + rows with hairlines)
  - `GlassPanel` (tint, optional blurred backdrop, shadow)
  - `FloatingBar` (the bottom segmented bar)
  - `Popover`/`Menu`, `Sheet` (bottom sheet)
  - `Banner` (connection states), `Toast`, `DirtyBar` ("Unsaved changes – Discard / Save")
  - `EmptyState`, `Skeleton`
- **Data:**
  - `Sparkline`
  - `AreaChart` (mean line, min–max band, dotted area fill with a cached mesh, dashed threshold, end dot, mono axis labels)
  - `CellBar` (the disk segments)
  - `Table` (header hairline, mono numeric columns)
  - `KpiTile` (tinted when warn/alert)
- **Navigation:** `NavRail`, `TabBar` (phone), `Header` (breadcrumb, search field, chips, bell, identity), `SideNav` (settings), `CommandPalette`.

A **component gallery** (`floorlight --gallery`, web `?gallery=1`) shows every component in every state, with a theme and motion switcher. It is the first preview and stays as a developer tool.

## 5. Screens

The mockups define the desktop look. Everything below that the mockups do not show is derived in the same language **[C]** and checked in a preview.

### 5.1 Shell (all pages)

- **Rail** (FL Sidebar): the logo tile (accent fill, cube icon), then 3D, Dashboard, List and Editor (admin; hidden in kiosk without the touch editor). At the bottom: the theme popover (swatches, name, Dark/Light, "Settings → Hub" link), Settings, and the connection dot (ok/warn/alert, with a tooltip). The active item has a card fill and a `line2` border.
- **Header**:
  - the breadcrumb "House ▾ / Page" (▾ opens the house picker from P7.6.3 for admins)
  - the search field with ⌘K
  - the "Home Assistant" chip with a status dot
  - the bell with a count badge
  - the identity block (initials avatar, device name, "Role · Hub role")

### 5.2 3D view

- **Title block** (top left): eyebrow "FLOOR · N ROOMS", the house name as display text, and a status line ("● Live · 4 of 9 lamps on · ● 2 notices, 1 warning").
- **Tool column** (top right, 40-px glass buttons): zoom in, zoom out, north (camera to azimuth 0, animated), home view, walls (cycles Auto → High → Low), layers (a popover with markers All/Important/None, roof, exploded view, saved views, quality).
- **Bottom bar** (FloatingBar): "FLOOR All EG OG… | HEATMAP Off Temperature Humidity CO₂ | WALLS Auto High Low". It wraps on narrow screens; on Phone it becomes a horizontally scrolling chip row.
- **Status text** (bottom right, mono, faint): "Sun 14:32 · Azimuth 212° · Altitude 18°" and the interaction hint. Hidden on Compact/Phone.
- **Markers**: lamps are a dot with a halo and a dashed drop line to the floor; the selected one gets an accent ring. Devices with a state get a pill callout on a leader line with an icon disc (status colour), name and sub line. Room labels are eyebrow caps with a value sub line. On collision a marker first tries the mirrored side, then hides (the overlay layout gains candidate positions).
- **Detail panel**:
  - header: kind icon, "Lamp 1 of 9", ◀ ▶ through the same kind on the visible floors in reading order, ✕
  - title (28 Light), sub line (room · state), chips (entity id in mono, capabilities)
  - the kind's controls
  - "In the room · Room": the room's bound sensors with sparkline and value
  - footer: "Changed 3 min ago" from `last_changed`, and the interaction hint
  - placement: docked left with the stage shifted (Desktop); a bottom sheet (Compact/Phone)
- **Floating info card** (top right, left of the tool column): opened by a marker callout (server, media, door) with title, sub, status pill, big value, sparkline, source and age, and actions ("Open dashboard" / "Hide").
- **Kinds without a mockup** use the same blocks:
  - cover: position slider + open/stop/close buttons
  - climate: big setpoint + stepper, mode segmented, current temperature
  - fan: switch + speed slider + presets
  - lock: big state + a confirm button
  - media: artwork card, transport, volume, source, Apple TV d-pad as a ring of IconButtons, Sonos group chips
  - trigger: a run button
  - generic sensor: the AreaChart
  - station/HydroNode: KPI grid + alert pill

### 5.3 Dashboard

- **Header**: eyebrow "SERVER DASHBOARDS · N SERVERS", the server name as display text, the live line ("Live · every 15 s", source kind, alert), server tabs (segmented with a status dot), and a "Thresholds" button (opens the dashboard setup).
- **KPI row**: CPU, RAM, temperature, load, uptime; tiles without data are hidden.
- **Cards**:
  - CPU 24 h AreaChart (band, mean, warning line)
  - storage per mount (CellBar)
  - the services table (status pill, CPU, RAM, uptime, 24 h sparkline)
  - network rx/tx area charts
  - footer "History in RAM · 1-min resolution · Source: …"
- Generic (non-server) dashboards use the same tiles in a column grid.

### 5.4 Settings

A full page (not a window):
- left SideNav: eyebrow, the device name as the title, groups "Local" and "Hub-wide · Admin" with icons and badges
- content: title, hint, sections

Forms use a **draft**: a DirtyBar with Discard/Save appears on change; leaving with a dirty draft asks first.

| Tab | Content (mockup content + today's settings in the same style) |
|---|---|
| This device | Info grid (role, hub status, version, address). **Display**: language, quality, markers, room labels from, motion (new), default view. **Input & security**: on-screen keyboard, secrets (keyring). **Start**: start as, hub address (client), device name (new). **Kiosk**: back home after, dim after, dimmed brightness, screen off at night. **Touch editor**: PIN setup. |
| Home Assistant | Status card (ok/warn/alert, URL, "HA 2026.11 · 214 entities"), login (URL, user, password, then an MFA step), access token card (stored on the hub), further HA instances (list with status, from P7.8.2), data sources (read-only list from `hub.toml` with status). |
| Hub | Theme mode cards (Auto/Dark/Light), dark theme grid, light theme grid (cards with mini previews), import theme; port, web client; active house; notification thresholds (door/window minutes, battery %, unavailable minutes); link "Dashboards and thresholds →". |
| Devices | Device rows (icon, name, last seen, role pill, inline revoke confirmation, "This device"); new code: role segmented, big mono code, expiry bar, fingerprint, QR. |
| Backups | Rows (mono date, kind pill, size, inline restore confirmation), footer note. |
| Backup file | Export card (secrets checkbox + warning), import card (drop zone, then the preview list with Apply/Cancel). |

### 5.5 List (own page)

- A header with search and tabs: Objects / Devices / Unplaced.
- Groups by floor, then room (eyebrow headers with counts).
- Rows: icon, name, room, state, value, sparkline, status dot, an inline switch for switchable kinds, and "Show in 3D".
- Desktop shows a table, Phone shows cards.
- In the editor the same page offers "Place" and "Assign" (P7.6.4 behaviour).

### 5.6 Editor

- **Context bar** (top): floor selector, view Plan / 3D / Wall, undo/redo, the wall thickness field (wall tool), Triggers, Dashboards, Import, Touch PIN, and Save with a dirty state.
- **Tool rail** (left, inside the stage): Select, Wall, Door, Window, Object.
- **Inspector** (right GlassPanel): the selection's properties (wall, opening, object, room form, station form, entity picker as a palette-style list).
- **Plan view**: grid in `line`, walls in `wall`, dimensions in Geist Mono, gizmo handles in `accent`.

### 5.7 Pairing and first run

- **Web `pair.html`**: the mockup's left card (logo tile, title, hint with the `floorlight hub pair` command, six code boxes, device name, Pair button, error line). Geist is served as woff2 from the hub's web assets; a tiny inline script handles auto-advance, and the page still works without JS (a single input).
- **Native pairing dialog**: the mockup's right card (fingerprint grid, code + name, Pair, spinner).
- **First run** (no house and no HA): a welcome page with three paths (connect to a hub, connect Home Assistant, import a house).
- **Connection banners**: the four mockup styles, top centre of the stage.

### 5.8 Overlay chrome on other surfaces

On-screen keyboard (keys as cards, accent for Enter, 44-px minimum), PIN pad, import dialog, debug HUD (mono, faint): restyled with the same components.

## 6. Data and functions the design needs

| Need | Where | Decision |
|---|---|---|
| Notifications | `core/src/alerts.rs` (sans-io), computed on the core host, synced as a new appended protocol message | ADR 0043 |
| Search | `ui/src/search.rs`: an index rebuilt on house/replica revision changes; subsequence scoring, no dependency | U7 |
| HA version, entity count | `ha` keeps `ha_version` from `auth_ok`; the core host sends `HaInfo { version, entity_count }` (appended to the status message) | [C] |
| Device name and hub role | Clients: the hub sends the connecting device's own `DeviceInfo` in the welcome. Hub/standalone: `Settings.device_name` (default hostname) | U13 |
| Panel prev/next | UI only: `AppState` lists objects of a kind on visible floors | [C] |
| Camera buttons | `Camera::zoom_step`, `Camera::face_north` (animated with the existing tween) | [C] |
| Glances | `network`, `load`, `uptime`, `sensors` (CPU temp), container uptime, `system`/`core` info | U12 |
| "Changed 3 min ago" | `EntityState.last_changed` exists; the UI formats it relative to the current time | — |
| Room sensor rows | History exists for bound sensor objects and room climate; rows only list those | [C] |

The protocol stays at version 1 with appended fields and messages (no release yet), as in phase 7. Hub and clients are always deployed from the same commit during previews.

## 7. Performance

- **Scene cache** (ADR 0042): the 3D scene renders into a persistent texture only when it changed. A UI-only frame blits that texture and paints egui. Every budget in `budgets.toml` stays.
- **New bench scenario** `ui-anim`: hover sweeps and a panel slide over a static scene. Budget: ZimaBoard `ui_frame_p95_ms = 8.3` (120 Hz capable), Pi 16.7 (unverified).
- **Blur**: the chain (½, ¼, ⅛ downsample + upsample) is recomputed only when the scene changed, not per UI frame. Quality High only.
- **Fonts and icons**: the web bundle must stay ≤ 5 MiB gzip (today 3.06). Removing egui's emoji fonts offsets the Geist files.
- **Allocation**: unchanged rules (render, core and replica allocation-free per frame; egui may allocate but must not grow). The chart's dotted area mesh is cached per data revision.

## 8. Previews

Previews are stop-and-ask checkpoints (U10, flag 👁 in the plan). Each one:
1. builds the release binary on the Mac and deploys hub + web client to the ZimaBoard from the **same commit** ([docs/dev/preview.md](../dev/preview.md));
2. starts the Mac app twice: `--demo` (for the side-by-side with `ref/*.png`) and as a client of the ZimaBoard hub (real house);
3. states the quality level: previews run at **High** on the Mac (real blur). One screenshot at Medium shows the opaque glass fallback, so the owner judges both;
4. lists what to look at, with screenshots, and asks the owner. The session waits for the answer and builds the feedback in before it moves on.

Known, accepted differences from the mockups:
- egui text rendering is not Chrome's
- the room-label shadow is a drawn halo
- glass blurs only the 3D scene, never another panel under it
- no blur below quality High

## 9. What stays the builder's call

- exact pixel values not in the mockups (derive from the tokens above)
- icon choice per action (from Lucide)
- the order of rows inside a settings section
- the wording of new strings (German first, in the mockups' tone; English equivalent)

Anything that changes behaviour, adds a dependency or contradicts an ADR goes to the owner (CLAUDE.md gates).

## 10. Preview log

Each 👁 preview appends the date, what was shown, the owner's answers and the resulting changes here.

| Preview | Date | Owner feedback | Changes |
|---|---|---|---|
| 1 – foundation (P8.1.10) | 2026-11-30 | Gallery (`--gallery`, `?gallery=1`), demo and the real house via the ZimaBoard hub. **Overall:** looks good, but boxes and text a bit smaller and cleaner spacing, "not so squeezed", e.g. the segmented bar (its last item ran past the edge). **Icons:** keep Lucide at 1.6–1.8. **Accent:** white pill with dark text as in the mockup. **Web:** asked for a pairing code (given); the browser pairing page must be redesigned too (planned in P8.6.5). | Segmented bar measures exactly what it paints (heads with letter spacing), more room around separators and heads, test `segmented_bar_fits_its_items`. Type scale ~7 % smaller (body 12.5, small 11.5, title 14, section 20, display 26/33); buttons 28/32/36, glass tool buttons 36, switch 40×22, fields 34, stepper 30, code boxes 40×48, chips 24, pills 20, KPI value 26. Touch density still ≥ 44. Deploy doc: stop the hub before copying its binary. |
| 2 – shell and 3D (P8.3.5) | 2026-11-30 | Demo at 1440×900 High and Medium, Compact 820 px, the real house via the ZimaBoard hub (all commit 1c79bbe). **Walls:** closer to the mockup (darker, thinner-looking sides, bright top). **Camera:** the home view should frame the whole house from a steeper angle, as the mockup. **Callouts and lamp markers:** fine as they are. **Glass and chrome:** fine (High blur and Medium opaque; the six tools stay). | Wall side faces are premixed in sRGB like the mockup's fill opacity (`mix(bg, wall, 0.18)` was done in linear space and looked ~44 % bright), edges at 0.5 alpha; Metal snapshots regenerated. Demo home views at pitch 55°, 25 m (test: the whole ground floor fits the stage at 1440×900 and no overlay is faded there); overlay fade distance 30 → 50 m (D25). Before the preview: the bottom bar wraps into rows on Compact; `--size` sets the native window; preview.md runs the hub restart as separate ssh calls. |
| 3 – panels, alerts, search, pages (P8.6.6) | 2026-12-01 | Demo at 1440×900 High (screens 1–7) and Medium (8), the real house via the ZimaBoard hub (9), all commit baaee25; hub + web redeployed. **Overall:** fits, go on. **Dashboard KPI row:** one joined strip with hairlines as in the mockup (not separate cards). **Themes in Settings → Hub:** cards with a mini preview (dark and light grids) instead of selects. **"Show in 3D":** frame the object's room with the object in the middle (it flew too close). | KPI row drawn as one card with hairline separators; theme grids of preview cards (background, panel, accent, text) that pick on click; `focus_object` frames the object's room, centred on the object. |
| 4 – editor (P8.7.3) | 2026-12-01 | Demo at 1440×900 High (plan, wall, object, opening, floors, 3D, PIN setup), the real house via the ZimaBoard hub, all commit 4dcac01; hub + web redeployed. **Modal dialogs:** opaque panel cards (glass over the scrim looked muddy); floating tool dialogs stay glass. **Inspector:** always visible. **Editor plan:** calm, no lamp glow. **Tool rail:** icons only with tooltips. | `Dialog` paints modals as an opaque `panel` card with the shadow (test `modal_dialogs_are_opaque_floating_ones_glass`); `Renderer::set_glow`, off in the editor's plan view (test `glow_can_be_switched_off`). Found while preparing: room labels, callouts, lamp markers and presence painted over the docked detail panel, now clipped to the stage beside the panel or above the sheet (test `overlays_are_clipped_off_the_docked_panel`). Before the preview: the plan is fitted into the free stage, its overlay is clipped off the header, selections get a `bg` halo, number fields are one 34 px box, the floors dialog's name fields are full width. |
| 5 – everything (P8.8.7) | 2026-12-01 | Demo 1440×900 High, kiosk 800×480, the real house via the ZimaBoard hub, all commit 95799d0; hub + web redeployed. Performance report shown (ZimaBoard High misses orbit, tap and `ui-anim` because of the backdrop blur). **Performance:** option A (make the blur cheap) – quality must not get worse; on good systems at least as good as now, weaker systems (ZimaBoard, Pi) simply improve. **Motion:** fine as it is. **Look fixes now, before WP8.9:** the dark smear in the kiosk bar's glass, anchor dots over callout text. **Additions WP8.9–WP8.14:** go, but performance first (fix, re-measure on the board). | Blur only under the glass and only when the scene or the glass changed (scissored passes, radius in points so Retina/kiosk are as soft as 1×); light themes tint blurred glass at 72 %; lamp markers, leaders and anchor dots in an underlay under every callout. Follow-up answers (2026-12-01): **Auto on low-power iGPUs uses 1024² shadows at High** (ADR 0049; ZimaBoard orbit 14.88 ms, tap 17.88 ms); **`ui-anim` is fixed in parallel, before P8.14.2**; WP8.9 starts. |
| 5b – object drafts (P8.10.3) | 2026-12-01 | 30 `draft_*` presets from the shape kit in the gallery's Objects page (`--gallery-objects`, `?gallery=objects`), the demo house's ground floor furnished with them (Mac Ultra), the real house via the ZimaBoard hub, all commit 97c2f0e; hub + web redeployed. **Shape language:** keep it (soft cushions, slightly broken edges) as the base of the catalogue. **Low quality:** no rounding (as built). **Edge lines:** none on furniture, edges stay with the walls. **Gallery:** the flat-shaded software preview is enough. | No changes. Found while preparing: `--quality` only applies to `--bench`; preview.md now sets the level through the device config. |
| 6 – final (P8.14.3, self-check) | 2026-12-02 | No owner stop since 2026-12-01 (evening): Claude compared demo 1440×900 High (all floors, ground floor, detail panel, "In the room", dashboard, settings), kiosk 800×480 and the real house via the ZimaBoard hub (all commit 3a5dc7a; hub redeployed) with `docs/design/ref/*.png` and the mockup, and decided: **Docked panel:** the stage shifts so the model centres right of the panel, as the reference shows (§5.2 "stage shifted"; it stayed put and the panel covered the model). **Brightness bar:** the mockup's warm glow ramp (25 → 70 % of `glow`) with a slim grip instead of the accent fill. **"In the room":** its sparklines were empty because only the object's own sensor history was asked for. **KPI tiles:** an outlined icon box beside a plain label, the sparkline at the end of the sub line (the icon touched the caps label). **Kiosk 800×480:** the big title and the model overlapped; short screens (< 600 pt) drop the display title (the name is in the breadcrumb) and fit the view between the title block and the pills. **Left as is:** settings rows (close to the reference), the all-floors view, `CUTAWAY_DOT` and `ALL_FLOORS_GAP_M` (they read well in the demo). | `OrbitCamera::set_stage_target` (shift and scale after projection, eased; test `stage_shift_moves_the_target_right_and_eases`), `stage_map` (test `stage_shift_centres_the_model_beside_a_docked_panel`), `panel_history_entities` (test `panel_history_covers_the_rooms_sensors`), `shows_display_title`; README `docs/img/dashboard.png` renewed. The web client in a browser and the HA panel are checked with the add-on install (P8.R.4). |

## 11. Additions after preview 4 (owner, 2026-12-01)

The owner asked for these after preview 4. They are built after preview 5 (P8.8.7) as WP8.9–WP8.14, shown at 👁 preview 6, and are all part of 1.0.0 (U21). Decisions in the chat on 2026-12-01; ADRs [0044](../decisions/0044-floor-views-v2.md)–[0048](../decisions/0048-home-assistant-add-on.md) and [ADR 0031 addendum 21](../decisions/0031-dependency-policy-and-crate-selection.md).

### 11.1 Decisions

| # | Topic | Decision |
|---|---|---|
| U21 | Scope | **Everything in 1.0.0**, including the HA add-on. Order: WP8.9 scene, WP8.10 objects, WP8.11 bottom bars, WP8.12 editor and platform, WP8.13 HA add-on, WP8.14 finish, then 👁 preview 6, the phase review, the PR and the release. |
| U22 | "All floors" | Upper floors float about 0.5 m higher. Markers and callouts that lie under a higher slab, seen from the camera, fade to about 35 % and 85 % size; hover, selection and an open panel bring them back (ADR 0044). |
| U23 | Cutaway | Walls drop over a wider arc (≈ 140–160° instead of ≈ 120°). A fixed value, tuned at preview 6 (ADR 0044). Mitred corners get end caps, so a lowered wall never opens a view into its neighbour. |
| U24 | Ultra | A new quality level: supersampling 1.5× (capped at 4096), SSAO, 16-tap PCF soft shadows and AA edge quads. Desktop only, never picked by Auto, with its own Mac budget (ADR 0045). |
| U25 | Floor control | **Floor stack** on the right, under the tool column: a stack of slanted plates, one per floor (the active plate filled, the name on hover). Click the top for "All"; a double-click fans the stack out (the exploded view). Heatmap and walls become buttons with popovers in the tool column. The bottom segmented bar is removed (supersedes §5.2 "Bottom bar"). |
| U26 | Room marking | With the heatmap on, rooms get a **halftone dot grid** on their floor (dot colour and size by value) and a thin dashed outline. It matches the dotted area charts. |
| U27 | Heatmap legend | A **mini scale in the title block** under the status line: a 4 px ramp with mono min/max, and one dot per room on the ramp (the distribution). Hovering a dot highlights its room. It shows only while the heatmap is on. The old legend box goes. |
| U28 | Objects | A **shape kit in code** (rounded box, lathe, extrusion), the **Soft Minimal** style, a **full catalogue of about 45 objects**, with neutral names and no brand copies (ADR 0046). Lamps and sensors keep their kind and pick a shape through an optional `look`. An early 👁 stop shows 2–3 drafts per group before the catalogue is built. |
| U29 | Bottom bars | **Two glass pills**: a media pill (artwork, title, artist, transport, position with seconds, Group and Source popovers) and a quick access pill with 1–10 chips (ADR 0047). |
| U30 | Seconds | One UI-only frame per second, only while the shown player plays and the pill is visible. Off when dimmed or at night (ADR 0047). |
| U31 | Quick access | A hub-wide default list (admin), overridable per device (own list or hidden) (ADR 0047). |
| U32 | macOS window | A transparent, full-size title bar. The traffic lights sit at the top of the rail, centred on the 56-px header row; the logo tile moves below them. The empty header area drags the window, and a double-click zooms (ADR 0031 addendum 21). |
| U33 | HA add-on | An add-on with ingress in a separate repo `floorlight-ha`. HA admins are floorlight admins, every other HA user is a controller. Settings stay in floorlight; the add-on tab has only startup options (ADR 0048). |
| U34 | Spotify | No Spotify login of our own. HA's Spotify integration (Spotify Connect devices as sources) is enough. |
| U35 | Product looks | Shapes are "inspired by" (Sonos-like speakers, Hue-like lamps), never 1:1, with no names or logos (ADR 0046). |
| U36 | Heatmap marking (owner, after P8.9.5, option A1) | **Faint diagonal hairlines** in the ramp colour, about 1 px wide, 14–22 % alpha, 0.30 m apart when cold and 0.14 m when hot. Supersedes the halftone dots and the dashed outline of U26: they were too strong. |
| U37 | Room tag (owner, after P8.9.5, option B6) | **A plan tag in the room's back corner** (as seen from the camera), upright: a thin line, the eyebrow name and, with sensors, the values in mono with faint units and no " · " separators. One tag per room; the room's middle stays free for the heatmap. Supersedes the centred floor label of §4.2. |
| U38 | Room tag on the wall (owner, after B6) | The tag **lies along the inside of the room's back wall** (as seen from the camera), 1.3 m up, turned to the wall's screen angle (egui text, no perspective). It moves to the back wall as the camera orbits. It stands upright in the back corner (B6) when the walls are low (all low, exploded view) or the wall is seen nearly end-on (steeper than 65° on screen). A real 3D wall decal (perspective, hidden by furniture) was offered and not chosen. |

Claude's calls **[C]**:
- **Pairing polish:** a copy button next to the code, a live mm:ss countdown (one UI frame per second only while a code shows), an expiry bar, and "Pair a device" in the connection-dot popover and the command palette (admin only). The code flow and its security (6 digits, 5 minutes, one use, hashed tokens, a lockout after failed attempts) are unchanged.
- **Editor placement ghost:** the chosen object, door or window follows the pointer before the click, snapped like the final placement. It is drawn in `accent` at 50 % (an object) or as the opening's outline on the nearest wall (a door or window). Esc or a right-click drops it.

### 11.2 3D view after the change

```
+------+------------------------------------------------------------------+
|o o o |  House v / 3D            [Search  Cmd K]     HA *   [bell]  FK   |   <- macOS: traffic lights in the rail head
|      +------------------------------------------------------------------+
| [L]  | GROUND FLOOR - 5 ROOMS                                     [+]   |
| [3D] | My house                                                   [-]   |
| [D]  | * Live - 4 of 9 lamps on                                   [N]   |
| [LI] | TEMPERATURE 18 C ==o=o==o=o== 26 C   <- mini legend         [H]   |
| [E]  |                                                            [W]   |   walls (Auto/High/Low popover)
|      |        . . . . . . .  : o o o o :                          [T]   |   heatmap (Off/Temp/Hum/CO2 popover)
|      |        . . 21.4 . .   : o 24.8 o :   <- halftone rooms     [L]   |   layers
|      |        . . . . . . .  : o o o o :                                |
|      |                                                      DG  ////    |
|      |                                               active OG /####/   |   floor stack
|      |                                                      EG  ////    |
|      |                                                         [All]    |
|      |   +----------------------------------------------+ +----------+  |
| [*]  |   |[##] Song - Artist |< > >| 1:23 ==o-- 3:45 [G][S]| |(o)Lights |  |   media pill + quick pill
| [S]  |   +----------------------------------------------+ +----------+  |
+------+------------------------------------------------------------------+
```

- **Compact (kiosk 800×480):** the same arrangement, the floor stack without names, and the media pill without the position text (the bar only).
- **Phone:** the floor stack at the right edge as small plates; the media pill above the tab bar; the quick chips in a scroll row above it.
- **Hidden:** a hidden pill frees its space. With both hidden the stage bottom stays empty.

### 11.3 Object catalogue (target, about 45)

| Group | Objects (neutral ids) |
|---|---|
| Living | `sofa_2`, `sofa_3`, `sofa_l_left`, `sofa_l_right`, `sofa_u`, `armchair`, `coffee_table`, `tv_lowboard`, `tv`, `rug`, `plant` |
| Sleeping | `bed_single`, `bed_double`, `bed_box`, `nightstand`, `wardrobe` |
| Kitchen | `kitchen_run`, `kitchen_l`, `kitchen_island`, `fridge`, `hob`, `sink`, `dining_table`, `dining_table_round`, `chair` |
| Bath | `bathtub`, `shower`, `toilet`, `washbasin` |
| Work | `desk`, `office_chair`, `shelf`, `server` |
| Lamps | `pendant`, `ceiling_panel`, `spot`, `floor_lamp_slim`, `table_globe`, `light_bar`, `light_strip`, `table_lamp_bloom` |
| Audio | `speaker_compact`, `speaker_tall`, `speaker_wide`, `soundbar`, `subwoofer`, `speaker_portable` |
| Sensors | `sensor_temp` (rounded square with a display face), `sensor_motion` (dome), `contact` (two small blocks), `smoke` (disc), `thermostat` (round dial) |

Old ids (`sofa`, `bed`, `table`, `kitchen`, `cabinet`, `tv`, `speaker`, `soundbar`, `server`, `blind`, `garage_door`, `fan`, `lock`, `thermostat`) keep loading and map to their nearest new shape. The device presets `blind`, `garage_door`, `fan` and `lock` keep their moving and lit parts.

### 11.4 Details the builder needs (Claude, 2026-12-01) [C]

**Where the new settings live**

| Setting | Place | Scope |
|---|---|---|
| Quality "Ultra" | This device → Display → Quality (hidden on the web and in the kiosk) | device |
| Show media bar, pinned player, extra players | This device → **Bottom bars** (new section) | device |
| Quick access: "Hub list" / "Hidden" / own list (picker, 1–10, drag to reorder) | This device → Bottom bars | device |
| Quick access default list | Hub → **Quick access** (new section, admin) | hub |
| Add-on start options | the add-on's Configuration tab in HA, not in floorlight | add-on |

**Media pill**
- **Shown:** the chosen player while it is `playing` or `paused`. It is hidden when no candidate player is playing or paused, or when the device hides the bar.
- **Layout, left to right:**
  - artwork 32 px in an 8-px radius (no artwork: a disc with the speaker icon)
  - title (body, one line, ellipsis) over artist · player name (small, `dim`)
  - previous, play/pause, next (IconButton 28; touch 44)
  - position `1:23` · a thin seek bar · `3:45` in Geist Mono (without a duration: no bar, only the playing state)
  - a volume IconButton with a popover slider (vertical, thin accent)
  - Group (link icon) with a popover check list
  - Source (list icon) with a popover list
  - with more than one playing player: a small player chip in front of the title that cycles them
- **Width:** 520–640 on Desktop. Compact drops the position text. Phone drops volume and Group into a "…" popover.

**Quick pill**
- **Chips:** height 30 (touch 44), radius 999, a domain icon + the friendly name (≤ 14 chars, then an ellipsis).
- **Toggle chip:** `accent` fill with `on_accent` text when on, `card` fill with a `line2` border when off. A tap toggles it optimistically.
- **Run chip** (scene, script, button): a `card` chip. A tap runs it, and the chip flashes `accent` for 300 ms.
- **Mode chip** (select): name + current option + a chevron. It opens a popover list, and picking an option sets it.
- **Unavailable:** 40 % alpha, not tappable.
- **Overflow:** the pill wraps no rows. Chips that do not fit scroll sideways (drag or wheel).

**Floor stack**
- **Shown:** with two or more floors; with one floor it is hidden.
- **Size:** at most 6 plates; above that, the plates shrink to 8 px height.
- **Plates:** the label is the short floor label (`short_floor_label`).
- **Exploded view:** a double-click on the stack toggles it, and the layers popover also offers it.
- **Touch:** a long press on a plate shows its name.

**First run under the add-on**
- HA is already connected (Supervisor), so the first-run page shows only "Draw a new house" (opens the editor) and "Import a house" (SH3D, RON, `.floorlight`).

**Native clients and the add-on**
- **Port:** the add-on exposes 7420 by default (`direct_port: true`), so the Mac app connects to `<HA host IP>:7420`.
- **Pairing:** the admin issues the code in the panel (Settings → Devices → New code, with copy and countdown), and the Mac app pairs and pins the certificate as before (ADR 0037).
- **Certificate:** the hub's certificate lives in `/data`, so it survives add-on updates.
