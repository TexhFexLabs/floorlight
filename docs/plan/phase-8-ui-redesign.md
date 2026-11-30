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

### P8.8.7 Preview 5: final · S · 👁
- **Show:** everything: Mac (demo and real), ZimaBoard hub, iPhone, 800×480 window, all themes.

## WP8.R Review and merge

### P8.R.1 Phase 8 review · M
- **What:** mode B. A fresh reviewer writes `docs/reviews/phase-8.md`; critical and important findings are fixed on the branch.

### P8.R.2 PR, CI, merge · S
- **What:** one PR (checklist; to-do IDs; screenshots), one CI run, fixes if red, merge. Then P6.5.3 (release 1.0.0).
