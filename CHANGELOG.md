# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [2.1.0] – 2026-12-27

Major visual & mobile UX release building on the `v2.0.0` Svelte 5 + Three.js WebGL2 engine:
procedural architectural furniture materials, Dark Architectural Glass + Neon visuals,
borderless room typography, perfected iOS Home Assistant Companion app framing & touch
controls, and clean floor-slab heatmaps — all under 200 KiB gzip with 0% idle GPU.

### Added

- **Two-finger touch twist rotation**: Twisting two fingers (e.g. one finger up, one down)
  on mobile smoothly rotates the 3D floor plan 1:1 around its vertical axis alongside pinch
  zoom and pan.
- **Procedural architectural furniture materials (since `rc.3`)**: Per-preset, per-part
  curated materials (smoked architectural walnut & Scandinavian natural oak wood grain,
  plush woven oatmeal/sand upholstery with velvet sheen, honed stone countertops, satin
  warm-white bathroom porcelain, brushed metals, obsidian OLED glass with live active glow,
  and two-tone botanical foliage in terracotta pots), live room-bound lamp illumination on
  all furniture surfaces, and single-draw-call soft ground contact shadows.

### Changed

- **Dark Architectural Glass + Neon 3D visuals & borderless room labels (since `rc.1`)**:
  Dark slate-glass walls with floor-crease AO, subtle midnight atmosphere glow, crystalline
  translucent glass windows (warm amber when open), textured terrace deck, borderless
  floating room typography with semantic temperature tints, and compact top-right mobile
  3D controls.

### Fixed

- **Heatmap wall-top color bleed & striping**: Restricted heatmap and room-selection fills
  strictly to floor slabs so tall walls and wall top caps stay crisp dark architectural
  glass with zero cross-wall room-index interpolation artifacts.
- **iOS Home Assistant Companion app borders & mobile framing (since `rc.1` / `rc.2`)**:
  Eliminated duplicate safe-area black bars via embedded ingress detection, replaced
  portrait startup zoom with exact perspective bounding-box framing, made room/device tap
  focus aspect- and span-aware, shifted the 3D stage upward when the mobile bottom sheet
  opens, and rounded room climate KPI values cleanly.

## [2.1.0-rc.3] – 2026-12-27

Release candidate transforming all 3D furniture & objects with procedural architectural
materials (Warm Architectural + Cozy Studio), live room-bound lamp illumination on furniture,
and soft ground contact shadows — zero extra textures, still <200 KiB gzip.

### Added

- **Procedural architectural furniture shader (`createFurnitureMaterial`)**: Replaces flat
  grey instanced furniture with per-preset, per-part curated materials (smoked architectural
  walnut & Scandinavian oak with fine procedural wood veneer grain, plush woven oatmeal/sand
  upholstery with velvet Fresnel wrap lighting, honed stone countertops, satin warm-white
  bathroom porcelain, brushed titanium/chrome/brass metals, obsidian OLED glass, and
  two-tone botanical foliage in terracotta pots).
- **Live room-bound lamp illumination on furniture**: All 24 active room-bound lights now
  illuminate furniture surfaces and cast soft specular glints directly onto tables, sofas,
  and counters (matching wall & floor light pools), plus active OLED TV screen & smart
  speaker ring glow states.
- **Soft ground contact shadows**: Single-draw-call instanced AO contact shadow pads beneath
  all floor-standing furniture for grounded studio depth at 0% idle GPU cost.

## [2.1.0-rc.2] – 2026-12-26

Release candidate refining mobile 3D camera framing, room/device tap zoom, and bottom-sheet
vertical centering on iPhone.

### Fixed

- **Mobile startup camera framing**: Replaced heuristic portrait zoom with exact perspective
  bounding-box math (`hTan` / `vTan` + front-corner margin) and automatic initial refit when
  iOS WKWebView settles viewport dimensions, keeping the entire floor plan framed with
  comfortable breathing room on launch.
- **Room & device tap zoom on mobile**: Focus distance is now aspect-ratio and room-span
  aware instead of using a fixed desktop distance, preventing aggressive zoom-in into walls
  or furniture when tapping a room on phones.
- **Mobile bottom-sheet vertical stage shift**: Opening a room or device bottom sheet on
  mobile smoothly shifts the 3D camera projection upward so the selected room stays centered
  in the visible upper half above the sheet.
- **Room climate KPI rounding**: Format room temperature (1 decimal), humidity, CO₂, and
  power cleanly inside the room detail sheet.

## [2.1.0-rc.1] – 2026-12-26

Release candidate with polished Dark Architectural Glass + Neon 3D aesthetics, borderless
room typography, and iOS Home Assistant Companion app layout fixes.

### Changed

- **Dark Architectural Glass + Neon 3D visuals**: Deep dark slate-glass walls with subtle
  floor-crease ambient occlusion, refined cool/warm architectural 3-point lighting, soft
  midnight atmosphere glow under the floor plan, richer room-bound lamp light pools with
  additive 3D lamp halos, crystalline translucent glass windows (warm amber accent when
  open), and textured timber/slate terrace surfaces.
- **Borderless architectural room labels**: Replaced heavy dark pill boxes on the 3D floor
  plan with weightless floating typography, semantic cool/mild/warm temperature tints, and
  subtle breathing presence indicators.
- **Mobile 3D chrome**: Compact horizontal 4-tool capsule docked top-right on phones (no
  longer overlapping the floor plan) and portrait-aware camera framing so the full apartment
  fits comfortably on iPhone screens.

### Fixed

- **iOS Home Assistant Companion app borders**: Detect HA Ingress iframe embedding
  (`data-embedded="true"`) so WKWebView no longer applies duplicate top/bottom safe-area
  black bars below the native HA navigation header.

## [2.0.0] – 2026-12-26

Major web architecture & design overhaul: ultra-lightweight Svelte 5 + Three.js WebGL2
frontend with Design System v3, sub-second loading over Home Assistant Ingress, and
strict Render-on-Demand 3D performance (ADR 0078). Native Mac/iOS/Linux apps remain
100% protocol-compatible on `/ws` (`PROTOCOL_VERSION = 6`).

### Added

- **New Svelte 5 + TypeScript + Three.js WebGL2 web client (`web/`)**:
  - First-load bundle reduced from 3.87 MiB gzip (10.11 MiB uncompressed over HA Ingress)
    to **185.6 KiB gzip** (~20×–53× smaller), enforced by a strict `350 KiB` gzip budget
    in `cargo xtask web-size-check`.
  - Strict **Render-on-Demand** 3D engine (0 FPS idle, completely paused on 2D pages) with
    custom GLSL Neon-Plan shaders, smooth GPU-animated collinear wall cutaway, room-bound
    lamp light pools, live opening swings, and heatmap hatching.
  - Reliable quality auto-detection: Mac/Desktop browsers (including Home Assistant Companion
    app) start cleanly at **High** (up to 2.0× DPR) and phones at **Mobile** (1.5× DPR),
    never getting stuck on Low.
  - **Design System v3 (Vercel/Linear minimalism + Neon 3D)**: single-row 48 px header with
    OS-aware `⌘K` / `Ctrl K` Command Palette, calm Zoom-LOD room pills & device markers with
    strict viewport clamping, Controls-first right-docked detail drawer (360 px desktop) and
    touch-draggable bottom sheet (phone), unified brightness & Kelvin sliders, smart devices
    first on the Devices page, lazy-loaded Dashboard/Devices/Settings/2D-Editor routes, and
    live GPU/DPR/frame-time telemetry in Settings → This Device.
- **Hub Web API (`crates/hub`)**:
  - `/ws/web` JSON + raw binary WebSocket endpoint on both direct port (`7420`) and Home
    Assistant Ingress (`7421`), with smart entity filtering (cutting initial snapshots by
    80–90% while supporting on-demand `subscribe_entities` / `subscribe_all`), live JSON
    house validation, and raw binary media/bundle frames.
  - `GET /api/web/geometry` (immutable revision-cached, auto-compressed by HA Ingress),
    `POST /api/web/geometry` (editor live preview), and `GET /api/web/presets`.

### Changed

- `cargo xtask web-build` now builds the Vite/Svelte 5 client into `dist/` (keeping
  `--demo` intact for the static GitHub Pages demo); `sw.js` and `web_assets.rs` serve
  Vite hashed CSS/JS/SVG/WOFF2 assets as immutable.
- CI (`web` job) and Release (`linux`/`macos` jobs) run `npm ci`, `svelte-check`, Vitest,
  and `cargo xtask web-build` without requiring `wasm-bindgen-cli` or `binaryen`.

## [1.3.0-rc.3] – 2026-12-13

Third release candidate: fixes and the new look from the owner's rc.2 test.

### Changed

- The 3D scene looks like a neon floor plan (ADR 0077): in Neon and in Mono Dark, the
  default dark theme, the lines glow softly at every quality level, phones and the Home
  Assistant panel included, wall and object bodies turn dark like glass, and lamps light
  brighter pools on the floor. Quality Ultra still adds its wider glow on top. Neon's glow
  is a little stronger (0.6); other themes look as before. A theme file turns the look on
  with `edge_glow`.

### Fixed

- Walls: the automatic cutaway no longer leaves walls standing that you look at from the
  front or lowers walls you look at from behind. A wall line that is a facade on one part and
  an inside wall on the other is now decided per part, a facade next to a terrace faces the
  terrace, and inside walls drop as soon as they hide part of the room behind them (they stay
  up when seen edge-on or from above). ADR 0075.
- Quality "Auto" climbs back up when the device has headroom (Low → Mobile → Medium → High),
  ignores the first second and single hitches, and no longer gets stuck at Low after one slow
  first load. ADR 0076.

## [1.3.0-rc.2] – 2026-12-13

Second release candidate: the owner's decisions on the open questions and fixes from the
first phone test.

### Changed

- The heatmap's extra source (power, signal strength, light, …) is kept after a restart, in
  the same `heatmap` setting as temperature, humidity and CO₂ (`power`, `sensor:<kind>`), and
  syncs with the device profile like them.
- Cameras: a viewer device (a hallway kiosk, a guest phone) only sees pictures of cameras
  placed in the house; cameras Home Assistant has but the house does not show stay hidden
  for it.
- Room sheet: single devices can opt out of "All on" / "All off" (a fridge or server plug):
  a switch in the editor's object inspector, `room_switch: false` in the house file.
- A tap on a robot vacuum asks before it starts a clean; pausing still works with one tap.
- iOS app: after scanning a pairing code that carries the hub's fingerprint, the app asks once,
  "Pair with <hub>?", instead of pairing on its own.
- iOS app: coming back from the background, it tries the direct LAN connection first (up to
  3 s) and only then Home Assistant, so at home it no longer stays on the slower route.
- iOS app icon: written without an alpha channel, as the App Store requires.
- iOS app on a device without LiDAR: **Import** opens Files to pick a RoomPlan export (JSON)
  and imports it like a scan, instead of only saying that scanning needs LiDAR.

### Fixed

- Pairing a browser on the hub's own address works again: the page made browsers send
  `Origin: null`, which the hub refused as "foreign origin".
- The pairing page fits phones (fields, text and button ran past the screen edge, the
  button's label was cut off), follows the system's light or dark mode, and no longer makes
  iOS Safari zoom into the code fields.
- Editor: a floor-plan picture larger than 1 MiB no longer drops the connection from the web
  client or the iOS app (on the LAN and through Home Assistant); up to 8 MiB is accepted, well
  inside Home Assistant's 16 MiB ingress limit.
- Phone: status callouts in the 3D view stay on screen and no longer lie under the title or
  the tool buttons; the status line under the title keeps each item whole when it wraps.

## [1.3.0-rc.1] – 2026-12-13

Release candidate for 1.3.0, for the owner's tests in Home Assistant and on the phone.

### Added


- Deep links (ADR 0073): `floorlight://open?room=…&show=…&view=…&page=…`, and the same
  parameters in the web client's address, open floorlight at a room, a device, a saved view
  or a page; usable from Home Assistant notification actions
  ([guide](docs/guide/deep-links.md)).
- iPhone and iPad app (ADR 0071): a thin Swift host around the same Rust renderer and egui
  UI as the other clients, built with Xcode from `ios/`. It pairs with the hub by address
  or by scanning the pairing code, keeps the pairing in the Keychain, uses the system
  keyboard, stops drawing in the background and reconnects at once when it comes back,
  and has an offline demo ([guide](docs/guide/ios.md)). When the hub stops accepting the
  phone (removed device, new hub certificate, revoked Home Assistant login), the app
  deletes its stored login, says why and offers pairing again.
- Remote access for native clients through Home Assistant (ADR 0072): the iOS app signs in
  to Home Assistant and reaches the add-on's hub through its ingress, from anywhere HA is
  reachable; at home it keeps the direct, pinned connection. Only `https://` Home Assistant
  addresses are accepted for this route, and a login is kept only once the add-on
  answered; a phone paired at home can add the route later.
- RoomPlan import (ADR 0074): a room scan from an iPhone or iPad with LiDAR (or its JSON)
  becomes walls, doors, windows, rooms, floors and furniture. The scan can be cancelled,
  and RoomPlan's storey numbers decide the floors.
### Changed

- New look: design system v2, a clean monochrome web-app style. Two new default themes,
  Mono Dark and Mono Light; solid panels instead of glass (no backdrop blur); a new type
  scale with semibold headings; cards with header and footer; a blue keyboard focus ring
  (ADR 0060).
- Navigation tabs under the header replace the side rail; back (browser, Android
  gesture, mouse button, Esc) walks back through the pages; deep links
  (`?page=&room=&show=&view=`) open a page, a room, a device or a saved view.
- The media controls are hidden by default; turn them on in the layers menu.
- Phone 3D view: the title and status line no longer run under the tool buttons; the
  tools form one compact group; the bottom bars give way to an open sheet.
- Dialogs are real modals (a click beside them or Esc closes them, nothing reaches the
  3D view below); popovers close on an outside click without passing it on.
- Notices appear as toasts at the bottom right (above the tab bar on a phone).
- The dashboard thresholds editor, the list page, the settings page and the browser
  pairing page use the new components; pages keep a centred column on wide screens.
- Settings always open as a page (the settings window over the editor is gone).
- 3D view: wall lines come from the merged outline of the walls: no fake vertical lines
  on flat facades, no doubled lines, clean thickness steps and T junctions; floor lines only
  where no wall stands (none across doorways). Lines are about one pixel wide on every
  screen (scaled with the display), smoothed at every quality level, with closed corners
  (ADR 0063, 0064).
- 3D view: the cutaway lowers a straight run of walls as one piece and no longer flickers
  while orbiting; inner walls between rooms stay up unless they hide what you look at.
- Ceiling lamps have a new look: a canopy disc in a ring that lights up, readable from
  above. Spots never shrink below 10 px on screen.
- House files are written with `schema: 2` (ADR 0067). Files from 1.0–1.2 (`schema: 1`)
  still load: they are backed up first and need no changes. A house saved by 1.3 cannot be
  opened by 1.2.
- Protocol 6 (ADR 0068): the 1.3 app, web client and hub (add-on) must be updated together;
  a 1.2 app and a 1.3 hub refuse each other with a clear message.

### Fixed

- No more big black bars above and below floorlight in the Home Assistant app.
- Phone: the dashboard's server tabs and KPI cards no longer run past the screen edge.
- A terrace drawn over part of a room no longer flickers against the room's floor.


## [1.2.3] – 2026-12-07

### Fixed

- Smooth 3D view on low-power Intel boards (ZimaBoard and other Apollo/Gemini Lake
  iGPUs) again: since 1.1.0, quality Auto turned on the contact shadows there, which cost
  about 10 ms per frame (orbit p95 24 ms instead of 14 ms, budget 16.7 ms). Auto now leaves
  them off on these GPUs; High picked by hand keeps them (ADR 0059).

### Security

- `serde_json` 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650: unchecked `RawValue` from a
  map, stack overflow on deeply nested untrusted JSON).

## [1.2.2] – 2026-12-06

### Fixed

- macOS: the Mac app shows the floorlight icon in the Dock when started as a bare binary
  (`cargo run`, `target/release/floorlight`), not the generic "exec" icon.
- CI: the vertical-slice tests no longer crash now and then on Linux (lavapipe); they use
  the GPU one test at a time.

## [1.2.1] – 2026-12-06

### Fixed

- Announcements on Home Assistant Cloud stayed silent: the hub sent the bare language
  (`de`), which HA Cloud refuses ("Language de is not supported"). The hub now asks HA
  which languages each TTS engine speaks and sends one of them (`de-DE`).
- "Play test" now says whether Home Assistant played the announcement, with HA's message
  if it did not, or that the device has no speaker. A failed alert announcement is logged.

### Changed

- Settings → Hub → Announcements: pick the voice (engine) first, then its language by
  name ("German (Austria)"), searchable, with the seven most used languages on top.
- Settings: every section spans the window, text fields and selects share one width, and
  the backup file tab uses the same rows as the other tabs.
- The demo has two TTS engines, so the voice picker can be tried without Home Assistant.
- Protocol 5 (ADR 0058): update the add-on and every app together.

## [1.2.0] – 2026-12-06

### Added

- A new app icon: an open box with a lit floor. `cargo xtask brand` renders it from the
  masters in `assets/brand/` into every size (16–1024 px PNGs, a macOS `.icns` on Apple's
  icon grid, PWA icons with a maskable variant, a favicon, the add-on icon and logo);
  `cargo xtask brand --check` in CI keeps the files in step with the masters.
- The new icon in every package: the macOS app bundle (`floorlight.icns`), the `.deb` and
  the Linux tarball (a desktop entry with a 256 px icon), the web client's manifest (with a
  maskable icon for Android home screens) and a favicon. The rail logo is now a line
  drawing of the same open box, and the HA sidebar entry uses `mdi:cube-outline`.
- Alert announcements through Home Assistant (Settings → This device → Announcements): a new
  alert is spoken once per speaker with `media_player.play_media` and an HA TTS source
  (`announce: true`, no chime), in the device's language, from a minimum severity and
  outside quiet hours (default: the kiosk night). Speaker "Automatic" takes the player in
  the device's location room, else one in the HA area with the room's name. Devices count
  while offline. "Play test" speaks a test text on this device's speaker.
- Settings → This device: Notifications All / Warnings / None per device. The bell's badge and
  list, the title line and the warning tint of callouts follow it.
- Settings → This device: hidden floors and rooms per house. A hidden floor leaves the floor
  stack and the 3D view; a hidden room's objects, label, badge and door/window markers go,
  and neither shows in the lists, search, quick access pill or notifications. Walls stay.
  It is a display filter, not a permission; the editor still shows everything. Ids the
  house no longer has are ignored.
- The location room's start view also applies when the device's first profile arrives
  after start, until the user touches the screen, and stands a little farther back than a
  double tap.
- Settings → This device: UI size 90–130 % in 5 % steps (`ui_scale`). Buttons and text grow or
  shrink, layouts follow the scaled width, the 3D view keeps its resolution. egui's own
  Cmd/Ctrl +/- zoom is off, so the setting stays the only source.
- Settings → This device: a location room per house. The camera starts framed on it, the kiosk
  returns to it (it beats the default view; a room the house no longer has falls back to
  the default view, then the home view), and its devices lead the quick access pill. The
  default view now applies at start too.
- Settings → Devices (admins) lists every device with a profile (apps, the hub display,
  HA panel browsers): kind, role, online state and last seen; devices not seen for 90
  days show greyed with a Remove button. Opening one shows its form with a lock per field
  and the actions Identify (its name full screen for 5 s), Reload, Copy from …, Rename,
  Reset to defaults and Remove. The device's name heads the page under a "Devices"
  breadcrumb; the actions are settings rows, Reset and Remove sit in their own card at
  the end.
- Settings rows line the control up with the label, keep label, help and the lock /
  default line together, and give every control the same height. On a phone the device
  list keeps the role next to the name and opens with a chevron.
- Settings → Devices starts with "Add a device": a tile per role (icon, what the role may
  do, "Create code"), the one-time code with its countdown and the QR code beside it; all
  devices follow below.
- Settings: a Defaults tab (admins) sets what every device uses until it picks its own
  value; it is the device form without the name, quality and per-house fields. Settings →
  Hub gets the voice (TTS engine) for alert announcements (`tts_engine` in `hub.toml`).
- Settings: the device form shows "Default (…)" on every field that follows the default,
  a "Use default" link on an own value, "Locked by an admin" on read-only fields, and
  "Reset to defaults" with a confirmation; only the fields you touched are sent.
- Device profiles (phase 10): a typed profile model with three layers (device override,
  admin default, built-in), per-house values and admin locks (`floorlight-protocol::profile`).
- Protocol 4 (ADR 0055): messages to read and write device profiles, defaults and locks,
  list devices and act on them; HA panel browsers identify themselves after the greeting.
- Hub: device profile store `hub/device-profiles.toml` (ADR 0054); the hub-wide theme in
  `hub.toml` moves to `[device_defaults]` on first read.
- Hub: every session gets its device profile after the greeting and after every change;
  devices edit their own unlocked fields, admins every device, the defaults and the locks;
  stale edits are answered with the current profile and a conflict notice.
- Hub: admins list every device (paired apps, the hub display, HA panel browsers) and
  reload, identify, reset, rename, remove or copy settings from another device.
- Apps and browsers take their settings from their device profile on the hub, keep the last
  one locally for a flash-free start, upload their 1.1 settings once, and send edits made
  while the hub was away when it is back.
- Themes v3 (ADR 0056): three new built-in themes, Neon (dark), Fjord (dark) and Sand
  (light); each device picks its own theme mode and dark and light theme from its profile,
  the hub settings set the default for all devices.
- The theme picked in the rail is saved for this device at once, for every role; a theme an
  admin locked on this device shows a lock and does not switch. The device form has the same
  choice in a Themes section, so an admin can set and lock another device's theme.
- A test announcement needs the controller role, a device of its own and waits 10 s between
  two tests; viewers do not see Play test.
- Themes may set their own glass tint (`glass = "#rrggbbaa"`); Sand uses it.
- Themes may set `edge_glow` (0–1); Neon draws a soft glow on its edge lines at quality Ultra
  (one extra draw call, nothing at Low, Medium or High).
- Settings: one save bar floats over the whole form at the bottom of the screen on every
  settings form (this device, Home Assistant, hub); the old inline save buttons are gone.
  Leaving a form with unsaved changes (another page, another settings tab, closing the
  window) asks "Save changes?" with Save, Discard and Cancel; Cmd/Ctrl+S saves the form, and
  the browser asks before it leaves or reloads the page while a form is unsaved.
- Web: a browser in the Home Assistant panel keeps a random device id in its storage and
  names itself to the hub with it, so each panel browser has its own settings; a private
  window without storage uses the defaults.
- Browser demo (ADR 0053): after a few seconds without input the house turns slowly; any
  touch, click or key stops it. `?tour` plays a 26 s tour (a full turn, a flight into a room,
  lamps off and on, the heatmap) for recordings, and `?lang=en|de` picks the language.

### Changed

- Docs: a new guide [Device settings](docs/guide/device-settings.md) (layers, rights, locks,
  the Devices and Defaults tabs, location room, UI size, hidden rooms, announcements); the hub
  guide, the README and the help skill list the nine themes, the per-device theme and
  `edge_glow`; the README shows the new icon.
- An HA panel browser no longer flashes the default theme on load and no longer copies the
  admin defaults into its own settings on its first connect.
- Browser demo: new link preview (one floor, English) and title "floorlight · Your smart home
  in 3D, live demo"; new description. README screenshots show the one-floor demo flat.

### Fixed

- Hub: a client frame with deeply nested attribute values is rejected instead of crashing the
  hub; attribute values from Home Assistant nest at most 32 levels.
- Home Assistant: an entity list request pending when the connection drops fails at once;
  after the reconnect it no longer swallows replies meant for new commands.
- A GPU error no longer crashes the app or freezes the page: it is logged and counted. A
  lost GPU device reloads the page (browser) or restarts the app (native).
- Home Assistant login: a token renewal that finishes after a new sign-in is ignored; it can
  no longer replace the new token or mark the new login as revoked.
- Device settings saved while the hub was away are no longer lost when an admin changed the
  device meanwhile: they are merged onto the hub's newer profile, and the UI no longer flips
  back to the old values while the hub answers.
- A theme pick in the rail (and Save in the editor's settings window) changes only the
  fields it touches; own values that equal the admin default stay own.
- Alerts: an entity of an extra source that drops out counts as unavailable from that moment;
  the two-minute grace time is no longer skipped, so a short blip raises no alert or
  announcement.
- A downloaded bundle (it may hold credentials) is written readable by you only (0600).
- Web client: a cached house whose geometry no longer builds is dropped instead of leaving
  the page blank on every load.
- Fewer allocations per frame: plain UI texts are no longer copied (heap blocks per UI pass
  with the demo house: 3D 644 → 599, List 1958 → 1902, Dashboard 147 → 131).
- An entity state without a translation (e.g. `heat_cool`) no longer logs "missing
  translation" on every frame; the state words share one lookup (List: 1902 → 1889 heap
  blocks per UI pass).
- Save in the save-or-discard question saves every settings form with edits, not only the
  first one; closing the window no longer drops the others.
- Devices tab: an HA panel browser is listed as "Safari iPad", "Chrome Windows" and so on
  instead of its raw user agent; a device's own name is capped at 64 characters like a
  rename; an admin save of the defaults keeps keys written by a newer hub.
- The hub display's form in the Devices tab offers no locks any more: the hub display writes
  as an admin, so a lock there had no effect.
- Hub: at most 256 HA panel browsers are stored; when the list is full, a browser unseen for
  90 days makes room, else a new browser works without a stored profile. A device keeps
  per-house settings for at most 16 houses.
- Announcements: an alert that comes back for the same device within 30 minutes (for example
  an open window after a Home Assistant restart) is not spoken again, and a threshold that
  falls from critical to warning is not announced; only a rise in severity is.
- Two quick settings changes on one device (for example two theme picks over a slow link)
  no longer end in a false "changed by an admin" notice: the second waits for the hub's
  answer to the first.

## [1.1.2] – 2026-12-04

### Fixed

- Touch: a two-finger twist turned the house against the fingers; it now turns with them.
- Taps and clicks on the settings and list pages no longer reach the hidden 3D view behind
  them (they switched lamps); the mouse wheel there no longer zooms the camera.

## [1.1.1] – 2026-12-04

### Added

- Live demo in the browser (https://texhfexlabs.github.io/floorlight/): the web client with the
  built-in demo house runs fully in the browser, no hub or Home Assistant needed
  (`cargo xtask web-build --demo`; published to GitHub Pages with every release).

### Changed

- Demo: the demo house has only the ground floor (with the terrace); clearer to look at.
- Phone (web panel and browser): the media pill is a compact bar across the screen (cover,
  title, back/play/next, volume; the timeline, group and source stay in the detail panel),
  and the quick access pill hides while the media pill shows.
- Start view: the camera fits the whole house on any window shape (it used only the vertical
  field of view, so a portrait phone cut the house off) and follows rotation and resizing until
  you zoom; a home view saved too close still shows the whole house.
- Phone layout: the header shows the house only (the tab bar names the page); the 3D tool
  column keeps home, walls, heatmap and floors (zoom and turn are pinch and twist); the media
  bar fits its play button; the demo hint moves under the header and hides after 8 s.
- Touch: a finger tap tolerates 12 px of wobble; two-finger zoom, pan and the new twist-to-turn
  each start past a threshold, so resting fingers keep the view still; no iOS text magnifier or
  page bounce under a long press or a pinch.

## [1.1.0] – 2026-12-02

### Added

- Outdoor areas (ADR 0051): a room can be marked **outdoor** (`outdoor: true` in the house
  file) for a terrace or a balcony. It gets no roof and no ceiling, its floor uses the new
  theme colour `outdoor_floor`, and it needs no walls. Objects, climate sensors, its tag and
  the heatmap work as in any room. The title line and the editor count rooms and outdoor areas
  apart; the list page shows them under **Outdoors**.
- Editor: the **area tool** draws an outdoor area corner by corner (a click on the first
  corner or Enter closes it, Esc cancels); the room inspector has an **Outdoors** switch.
- Double casement windows (`kind: DoubleWindow`, requires floorlight 1.1+): a centre post
  and two sashes hinged at the outer edges that swing open 90° left and right like French
  doors (patio doors). Supports an optional second contact sensor (`contact_right`): one
  sensor opens both sashes together, two sensors open left and right independently. The
  opening inspector switches between **Door**, **Window** and **Double**; the plan and wall
  elevation view show the centre post. Old house files are unchanged.
- Themes: the optional colour key `outdoor_floor`; every built-in theme sets one, other
  themes derive it from their `floor`.
- Room lighting in the 3D view (ADR 0052): faces are lit by sky, ground and the real sun
  (warmer and weaker when it is low, a calm moonlight at night); every lamp that is on lights
  its own room in its colour and brightness, shaped by its kind (walls stop it, an open door
  lets a little through); contact shadows (ambient occlusion) at quality High and Ultra.

### Changed

- Entity picker: 840 px wide (capped to the screen), combining the real device and entity
  name (`Großes Fenster · Tür`) with the Home Assistant room/area and integration
  (`Schlafzimmer · Matter`) on the first line and the technical entity id on the second;
  search also matches room/area and integration. At least eight rows high; a **Suggested**
  section lists what fits the object first (door and window contacts by device class for
  doors and windows, lights and switches for lamps, media players for TVs and speakers, the
  room climate slot's own sensor type by device class or unit, …), then all others, also
  while searching. Lamps accept switches (a lamp on a smart plug).
- Stations: **Bind station** picks a whole station in one click and shows all of its values
  (diagnostics left out, weather order: temperature, humidity, pressure, wind). HydroNode
  stations are listed first (found by their integration or their incident sensor; nothing
  in HydroNode changes), then weather stations (a `weather.*` entity, or a device with
  temperature, humidity and pressure or wind), then other devices, with a search. A
  `weather.*` entity shows its current temperature, humidity, pressure and wind in the
  station panel.
- Editor: **Add object** always shows the whole library (it closes the selected object's
  form, also when the tool is already active); the library has a search field at the top.
- HA add-on: **Show in sidebar** is on by default on fresh installs. At its first start the
  add-on sets its own `ingress_panel` through the Supervisor API once (marker
  `/data/sidebar-panel-set`, with retries if the Supervisor is busy at boot), so a later
  "off" stays off and existing pre-1.1 installs keep their setting; no `hassio_api` needed.
- Wire protocol 3 (the theme palette gained `outdoor_floor` and an open list of named extra
  colours for later ones): update the app and the hub together.
- Editor: refused edits (a crossing outdoor area, crossing walls, …) are explained in German
  and English; deleting an outdoor area also removes its own corner nodes.
- Security hardening (hub & web): bounded concurrent TCP connections (`256`) and HTTP header
  read timeout (`10 s`) against slowloris; `Referrer-Policy: no-referrer`,
  `X-Content-Type-Options: nosniff`, `Cache-Control: no-store` and `X-Frame-Options: DENY` on
  `/pair` (and `SAMEORIGIN` on HA ingress); `Sec-Fetch-Site` check on browser pairing POSTs;
  `/index.html` redirected through cookie auth; `Cache-Control: no-store` on `GET /api/house`.

### Fixed

- HA panel: a tab left in the background no longer ends on a "401 Unauthorized" page. When Home
  Assistant's panel session expires the web client keeps retrying instead of going to `/pair`,
  reconnects immediately when the tab becomes visible again (including dropping a stale socket
  after sleep), and after three consecutive failures reloads the HA page once (at most every two
  minutes) so HA creates a new session. The ingress listener now also serves `GET /auth`.
- Web panel clipboard & shortcuts (F13): the browser client now detects the host OS (so
  macOS uses `⌘A / ⌘C / ⌘V / ⌘X / ⌘Z` and Windows/Linux use `Ctrl+…`), mirrors copied text
  to the browser clipboard (`navigator.clipboard.writeText` with an `execCommand("copy")`
  fallback), and receives real browser pastes via native DOM `paste` events (with an async
  clipboard fallback for Safari).
- Every shown value has at most two decimals (one shared formatter); the panel's sub line
  showed raw sensor states such as `-1.3500000000238`.
- Heatmap legend: outdoor areas get no dot and do not count as a source; the "no sensor yet"
  hint sits under the value's name instead of running across it.
- Entity picker: the list no longer shrinks to one row after a search is typed and cleared.
- Editor & 3D picking: LED strip polylines and thin objects (strips, wall lamps, small
  sensors) now have a 12 px minimum pick target so they are easy to click and tap, and a
  selected strip highlights its polyline in the plan. Clicking or double-clicking an object
  in the editor selects only that object and closes any open room form, so room and object
  settings never stack in the inspector.

## [1.0.2] – 2026-12-02

### Fixed

- Web panel and HA add-on: **Import a house** opens the browser's file picker and imports a
  floorlight house (`.ron`); before, the button did nothing. Sweet Home 3D plans are imported
  in the Mac or Linux app, and the panel says so. The import from bytes lives in
  `floorlight-house` (`import::import_bytes`), used by the native app too.

## [1.0.1] – 2026-12-02

### Fixed

- Tests: `idle_live` no longer fails on loaded CI runners (it checks the throttle, not timing
  noise; the frame budget is unchanged and measured on hardware); the hub's stop-signal handler
  is installed before it listens.

### Changed

- The repository holds the product and its public docs; the maintainer's plans, reviews,
  design files and agent instructions stay local (git-ignored). Contributors start with
  `skills/floorlight-developer/`.

## [1.0.0] – 2026-12-02

The first public release: the UI redesign (phase 8), the Home Assistant add-on, the
extras of phase 7 and everything before. Release candidates rc.2–rc.9 were tested on a real
Home Assistant OS with the add-on, the Mac app and the web panel.

### Redesign

- Docs: the README and `docs/guide/install.md` explain the three setups (Home Assistant add-on
  as the recommended way, standalone hub, hub with a display) with diagrams; new
  `docs/guide/connect-devices.md` (browser and phone, macOS app, Linux app) and
  `docs/guide/house-api.md` (P8.H.2).
- AI skills in `skills/`: `floorlight-help` (setup and usage), `floorlight-floorplan` (a floor
  plan picture → a house file, imported or uploaded through `/api/house`; its example is
  checked by a test) and `floorlight-developer` (architecture, rules, recipes) (P8.H.3).
- `GET/PUT /api/house` on the hub port: read the house with any paired device's token,
  replace it with an admin token (validated, every app reloads at once); for scripts and the AI
  floor-plan skill (P8.H.1).
- The headless hub ends cleanly (exit 0) on SIGTERM/SIGINT; the add-on was killed after 10 s
  on every stop and update (P8.G.7). The add-on repository has a changelog for HA's update
  dialog (P8.G.8).
- Media player panel: a collapsed **Sound** section with the setup controls of the player's
  Home Assistant device (bass, treble, balance, loudness, night sound, speech enhancement,
  sub, surround …) as sliders, switches and menus with HA's limits; new messages
  `GetDeviceControls` / `DeviceControls`, answered by the core from the entity registry
  (P8.G.5).
- Editor: the entity picker names the integration ("Sonos", "Alexa Devices") and lists a
  voice assistant's twin of a speaker after the real player (P8.G.4).
- Add-on: the Home Assistant page says "Through the Home Assistant add-on (Supervisor). No
  sign-in needed." and hides the URL, token and sign-in sections, also when opened over Nabu
  Casa (`HubSettings.addon`, P8.G.3).
- Media pill: after a tap or drag on the timeline the position jumps to the target and counts
  on from there until Home Assistant reports a newer position (Sonos often sends none after a
  seek) (P8.G.2).
- Add-on: media cover art loads (the HTTP base of the Supervisor URL kept `/core`; before, HA
  answered 403) (P8.G.1).
- Web client: after a hub update (an add-on update with the panel open) a protocol mismatch
  loads the page again, which fetches the matching client; at most once a minute, else the
  hub's message stays (found at the rc.6 re-check, P8.F.9).
- ADR 0040 addendum 1 lists the legacy windows that still use raw egui widgets and are exempt
  until rewritten (P8.F.7, review M7).
- The zero-allocation test covers the backdrop blur under the glass and UI-only frames from the
  scene cache (P8.F.5, review M5).
- Viewer role: the quick access chips, the media pill, the trigger bar and the panel controls are
  shown disabled, and a command from a viewer is not sent and flips nothing; the scene is not
  greyed (P8.F.6, review M6). The info card has only navigation actions and stays as it is.
- Settings: a link from one settings tab to another keeps unsaved device edits, and hub-settings
  edits survive new hub settings (a theme pick, another admin's save) and are covered by the
  leave prompt (P8.F.4, review M2, M3).
- Quick access: an entry of a second Home Assistant keeps its source through a save (`hub.toml`
  `[quick]` and the device list store `<source>:<id>`; plain ids stay source 0) (P8.F.3, review M1).
- `ui-anim` budget on low-power iGPUs (the ZimaBoard class of ADR 0049): no dropped frame at
  60 Hz (p95 ≤ 16.7 ms); 8.3 ms stays the goal on every other GPU. The bench report carries
  the adapter class (P8.F.1, ADR 0050).
- Wire protocol version 2 (phase 8 changed the messages): an app and a hub from before
  phase 8 refuse each other with "update floorlight" instead of misreading (P8.F.2, ADR 0047
  addendum 1).
- The arm64 `.deb` declares `Depends: libc6 (>= 2.31)` (cargo-deb variant `arm64`; the
  release job checks that no `.deb` has an empty `Depends`) (P8.F.8).
- Import: a floorlight house file (`.ron`) imports from the app's file dialog too (the
  first-run card promised it, only Sweet Home 3D worked; found at P8.R.4).
- First run on a hub with Home Assistant but no house (the add-on's clean install, P8.R.4):
  admins get "Set up your house" with **Draw the house** (opens the editor) and **Import a
  house**; before, the connected panel showed an empty grid.
- Release candidates (P8.R.3): 1.0.0-rc.4 is the first complete one; rc.5 adds the two fixes from its clean install; rc.6 carries the follow-ups WP8.F (protocol 2, review minors), rc.7 the web client's reload after a hub update, rc.8 the owner's feedback on rc.7 (WP8.G: cover art in the add-on, seek, the add-on's HA page, the picker's integration, the Sound section), rc.9 the clean stop of the add-on (`v1.0.0-rc.1` was the
  release workflow's test tag; rc.2's amd64 binary needed glibc 2.43, so both Linux targets
  are now built with `cross`; rc.3 stopped at a broken trust-store check in the job).
- Phase 8 review (P8.R.1, `docs/reviews/phase-8.md`): alerts keep per-tile state and a
  deadband, the add-on image carries CA certificates on a newer base and is checked before the
  push, panels reconnect when the HA admins change, plus smaller fixes (M4, M8, M9, M11).
- Preview 6 (self-check, P8.14.3): the model moves beside the docked detail panel, the
  brightness bar has the mockup's warm glow, "In the room" shows sparklines, KPI tiles follow
  the mockup, and a kiosk at 800×480 fits the model between the title and the pills.
- Performance of the additions measured on the ZimaBoard and the Mac (`docs/perf/redesign.md`);
  the bench workflow samples the GPU clock and runs any list of houses, and the bench has
  the `noblit`, `noegui` and `nopanel` knobs (P8.14.2).
- Quick access pill: it ends after the last chip that fits whole instead of cutting one at
  its edge; the others scroll in.
- Docs: the add-on and pairing entries in the guides, the shape kit and add-on mode in
  `docs/architecture.md`, a new README screenshot (P8.14.1).
- Home Assistant add-on packaging: `deploy/addon/Dockerfile`, a release job that pushes
  `ghcr.io/texhfexlabs/floorlight-addon-{amd64,aarch64}` images on a tag, the add-on
  repository's content in `deploy/addon/repo/`, and the guide
  `docs/guide/home-assistant-addon.md`; the public add-on repository
  `TexhFexLabs/floorlight-ha` (P8.13.4).
- Web client: every URL (WebSocket, `auth`, `pair`, manifest, icons, service worker) is
  relative to the page, so it works under the Home Assistant ingress prefix; the last house
  is cached in `localStorage` and shows at once on the next start (P8.13.3).
- Home Assistant add-on: an ingress listener on port 7421 for the sidebar panel. Only the
  Supervisor proxy may connect; HA administrators are floorlight admins, every other HA user
  is a controller; no pairing in the panel. The pairing port 7420 is unchanged (P8.13.2).
- Home Assistant add-on mode: with `SUPERVISOR_TOKEN` set the hub connects through the
  Supervisor proxy with its token, keeps its files in `/data` and reads its startup options
  from `/data/options.json`; HA administrators are read from `config/auth/list` (cached for
  5 minutes, `admin_users` as the fallback) (P8.13.1).
- Pairing: a copy button next to the code, a live m:ss countdown with an expiry bar, and
  "Pair a device" in the connection dot's popover and the command palette (admins; P8.12.3).
- macOS: the title bar merges into the app. The window buttons sit at the top of the rail,
  centred on the header row, the logo moves below them; the empty header drags the window
  and a double-click zooms it (P8.12.2).
- `floorlight --demo` (also `--role hub|hub+app --demo`): the built-in demo house of the
  design mockups (ground floor with five rooms, nine lamps, TV, front door, homelab server;
  an upper floor with two rooms) and a deterministic demo source in place of Home Assistant
  (scripted lights, media, contacts, room climate, three server dashboards and 24 h of
  history at once). Its files live in their own directory below the cache dir (P8.0.2).
- Themes v2 (ADR 0041): six built-in themes from the design (Obsidian and Papier as the
  defaults, Graphit Lime, Terminal, Ember, Blueprint Nacht) replace Blueprint dark/light;
  old settings migrate. Theme files gain optional `surface`, `card`, `dim`, `faint`,
  `on_accent`, `ok`, `alert`, `info`, `glow` and `font = "mono"`, derived in OKLab when
  missing, with dim/faint text nudged to their contrast minimum (P8.1.1).
- Design system module `ui::ds` with tokens v2: surfaces, text, status, hairline, glass and
  shade colours, the mockups' type scale, radii and spacing, density and motion mode; OKLab
  colour mixing; every built-in theme is contrast-tested (P8.1.2).
- Geist and Geist Mono (OFL, release v1.9.2) as the only UI fonts, one egui family per
  weight; the Terminal theme maps every family to Geist Mono. egui's default and emoji
  fonts are gone: the web client's first load drops from 3.06 to 2.71 MiB gzip (P8.1.3).
- Vector icons: 84 Lucide icons (ISC, tag 1.72.0) plus the floorlight cube, converted by
  `cargo xtask icons [--check]` (paths, arcs, curves, circles, rounded rects flattened to
  0.05 units) and stroked by `ds::icon`. Every emoji and symbol glyph in the UI is gone;
  a test allows only typographic characters. Selected buttons use the theme's
  `on_accent` text colour (P8.1.4).
- Motion: `ds::motion::anim` eases values (Subtle: ease-out cubic 120–220 ms; Expressive:
  a spring with under 5 % overshoot; Reduced: linear, at most 120 ms, automatic at
  quality Low) and asks for repaints only while moving. New device setting `motion`
  (`[viewer] motion = "subtle" | "expressive" | "reduced"`) (P8.1.5).
- Layout: Desktop / Compact / Phone breakpoints (800 × 480 is Compact), Mouse / Touch
  density, `ds::layout::columns` for auto-fit grids and the wrapping settings row (P8.1.6).
- Input components in `ds::widgets`: buttons (primary, secondary, ghost, danger; S/M/L),
  icon buttons (plain, glass), segmented control and bar with a sliding pill, switch,
  sliders (thin, brightness bar, gradient), stepper, text field, six-digit code input,
  checkbox and swatch row; hover, pressed, disabled and focus looks, 44 px at Touch (P8.1.7).
- Surface, data and navigation components: card, section, key/value grid, glass panel
  (blurred backdrop when available), floating bar, popover, bottom sheet with half/full
  snapping, banner, toast, unsaved-changes bar, chip, status pill and dot, avatar, empty
  state, skeleton; sparkline, area chart (band, mean, cached dotted fill, dashed
  threshold), disk cell bar, table, KPI tile; navigation rail, phone tab bar, header and
  settings side navigation (P8.1.8).
- Component gallery: `floorlight --gallery` (runs on the demo) and `?gallery=1` in the web
  client show every component, the six themes, motion and density switches, the three
  breakpoint frames and the icon set (P8.1.9).
- Preview 1 feedback: type scale and control sizes about 7 % smaller, cleaner spacing in
  the segmented bar, which no longer overflows (P8.1.10).
- Scene cache (ADR 0042): `Renderer::render` draws into a persistent render-scale texture
  and `Renderer::present` blits it onto the surface; UI-only frames (hover, panels) skip
  the 3D pass. Added `ui-anim` bench scenario and `ui_frame_p95_ms` budgets (Mac 1080p:
  p50 0.12 ms, p95 0.38 ms, 1 scene render) (P8.2.1).
- Backdrop blur (ADR 0042): dual-Kawase blur chain (`½ → ¼ → ⅛ → ¼`) runs after scene
  frames only at quality High (+2.6 MiB GPU at 1080p; Mac High `orbit` p95 0.38 ms) and
  feeds `ds::GlassPanel` / `ds::FloatingBar` via an egui native texture; Low and Medium
  fall back to opaque glass (P8.2.2).
- Scene look v2: 1 m ground grid on the active floor elevation with `smoothstep` AA and
  radial fade, premixed vertical wall faces (`mix(bg, wall, 0.18)`) with bright top caps,
  alpha-blended crisp edges (0.6 alpha), and theme-tinted `glow` for neutral/warm lamps
  while saturated RGB lights preserve their hue (P8.2.3).
- Identity and HA info: `HaClient` retains HA's version from `auth_ok`; `ServerMsg::HaInfo`
  delivers HA version and entity count, and `ServerMsg::Welcome` carries the client's own
  paired `DeviceInfo` on remote hub sessions; `Replica` exposes `ha_info()` and
  `this_device()`; `[device] name` in `config.toml` overrides the system hostname fallback
  for standalone/hub; `ds::nav::Header` supports a prominent version-mismatch pill (P8.3.3).
- Shell navigation and pages: left navigation rail (64 px Desktop, 56 px Compact) with logo,
  3D/Dashboard/List/Editor (admin only, hidden in kiosk without touch editor), live theme
  popover with swatches, Settings and connection dot; phone bottom tab bar; top header with
  house picker breadcrumb, search bar, HA status chip, bell, version-mismatch pill and
  device identity; page router (`ui::app::page::Page`) with unsaved-editor-changes guard;
  old 3D/Dashboard pill and floating settings/list buttons removed (P8.3.1).
- 3D view chrome: non-interactive title block (floor & room count eyebrow, house name, live
  dot and active lamp count), six-button glass tool column (`+`, `-`, north, home, walls
  cycle, layers), anchored layers popover (markers density, roof, exploded view, quality,
  saved views, import), bottom glass segmented bar (floors, heatmap, walls) with horizontal
  scroll on narrow screens, and desktop-only mono status text (sun azimuth/altitude and
  interaction hint); `OrbitCamera::zoom_step` and `face_north` animated helpers; old
  `wall_toggle`, `views_menu`, viewer `floor_switcher` and `viewer-import` areas replaced
  (P8.3.2).
- 3D overlays v2: device overlays (sensor, media, server, station) are glass callouts on a
  leader line with a status-coloured icon disc, name and sub line; on collision a callout
  first moves to the mirrored side of its anchor, then hides. The media disc is the
  play/pause button (volume and artwork stay in the panel). Lamps get a dot with a dashed
  drop line, a `glow` halo while on and an accent ring when selected. Room labels are
  eyebrow caps with a soft halo and the room's values on one sub line (P8.2.4).
- Connection banners in the mockup's look: a floating card at the top centre of the stage
  with a status dot, the text and a dim note ("Controls paused", "in 4 s") or an action
  ("Open settings" opens Settings → Home Assistant for an admin; "Pair again" opens
  Settings → This device). The F3 debug HUD is mono and faint on glass (P8.3.4).
- The 3D bottom bar wraps its groups into centred rows when the stage is too narrow
  (Compact, e.g. 820 px); only Phone scrolls it horizontally (P8.3.2 follow-up).
- `--size WxH` now sets the native window's size (also a windowed kiosk), as the preview
  guide expects; before it reached only the bench.
- Preview 2 feedback: wall side faces are premixed in sRGB like the mockup (darker sides,
  bright tops), wall edges at 0.5 alpha; the demo's home views frame the whole house at
  55° from 25 m; overlays fade from 30 to 50 m (was 18 to 30 m) (P8.3.5).
- Detail panel frame v2: a glass panel docked left on Desktop (330 px, the stage and its
  chrome start right of it; the title block stays above it), a bottom sheet with half/full
  snap on Compact and Phone (the chrome moves above it; the tool column becomes a row
  when the stage is too short). Header with the kind icon, "Light 1 of 9" and prev/next
  through the same kind on the visible floors, the title in display type, a "room ·
  state" sub line, chips (entity id, light capabilities), "In the room" rows with the
  room's sensors and sparklines, and a footer "Changed 3 min ago" (P8.4.1).
- Device panels in the design's look: lights get the on/off card with the tap hint, a thick
  brightness bar, a warm-to-cold colour temperature track labelled with the light's own
  range ("warm 2.200 K / kalt 6.000 K") and eight colour swatches (the free colour picker
  stays under "Custom colour"); switches and other on/off entities get the same card;
  covers, locks and triggers use the design buttons; climate shows the setpoint in display
  type with a stepper and mode buttons; fans the card and a speed slider; contacts and
  plain entities their state in display type. The "State: …" line is gone (the sub line
  under the title shows it) (P8.4.2).
- The media panel in the design's look: a now-playing card (artwork or the kind icon, a
  state pill, title, artist, album or app), previous / a round play-pause disc / next,
  the volume in percent over a thin slider, the source as a select field with a popover
  list, Sonos group chips, and the Apple TV d-pad as a ring of icon buttons around an OK
  disc. New `ds` pieces: `Select`, `MenuItem`, `IconButton::primary` and `Chip::toggle`;
  popovers under an anchor near the bottom edge open above it; the panel reserves room for
  its scroll bar. The demo TV gets a remote (P8.4.3).
- The floating info card at the top right of the 3D view (left of the tool column): a
  server, media or door callout opens it with a status dot and pill, the sub line, the big
  value and its label, the change in the last hour with a sparkline, the source and age,
  and "Open dashboard" / "Details" / "Hide" (Escape closes it too). Open doors and windows
  get their own callout ("Haustür · Offen seit 4 Min.") while the contact reports open.
  The station opens in the detail panel frame (docked or as a sheet) with an incident pill,
  KPI tiles per value and the HydroNode details; severity colours come from the theme.
  Room labels and climate badges no longer swallow clicks meant for a callout under them
  (P8.4.4).
- Alerts (ADR 0043): the core host runs floorlight's own rules (a door, window or garage
  open longer than 10 min, a dashboard tile over its warn/crit value, a bound entity
  unavailable for 2 min, a battery below 15 %) on entity changes and every 30 s, and sends
  the list as the new `Alerts` message only when it changed (also in the greeting and on
  resync). Thresholds live in `hub.toml` `[alerts]` (`open_min`, `unavailable_min`,
  `battery_pct`); the replica keeps the list (P8.5.1).
- Notifications UI: the header bell counts the warnings (or every alert when there are
  none) and opens the list (severity dot, "Haustür offen seit 12 Min.", "Homelab-Server:
  Temperatur 87 °C", "backup ausgefallen"); a click flies to the object and opens its
  panel (a door: its info card) or opens the server's dashboard; "Hide" hides an alert on
  this device until a new episode. The 3D title line shows "2 Hinweise, 1 Warnung". A
  service of a `Services` tile that is down is a critical alert, as on the dashboard
  (P8.5.2).
- Command palette (⌘K / Ctrl+K, or the header's search field): one search over rooms,
  objects, entities, server dashboards, pages, the settings tabs and the home view, with
  umlauts folded ("kuche" finds "Küche") and prefix and word-start matches first. Arrow
  keys select, Enter runs: a room flies there, a light or switch toggles, another object
  flies there and opens its panel, a page opens; Escape or a click outside closes it. The
  index is rebuilt only when the house, the entities, the dashboards or the language
  change (P8.5.3).
- Glances source: the network rate of the busiest interface (Mbit/s in and out), the load,
  the boot time from the uptime, the CPU temperature, the containers' uptime and a system
  line ("Ubuntu 24.04 · 4 cores"); each extra endpoint is optional. The dashboard's
  automatic tiles now also map Glances entities (CPU, RAM, disks per mount, network, load,
  temperature, uptime, containers) (P8.6.1).
- Dashboard page v2 in the design's layout: eyebrow "Server dashboards · 3 servers", the
  server name in display type, a live line with the system ("Ubuntu 24.04 · 4 cores") and
  the warnings, server tabs with status dots and a "Thresholds" button (admin, opens the
  setup); a KPI row (CPU, RAM, temperature, load, uptime; tiles without data are hidden;
  warn/crit tinted); the CPU 24 h area chart with min–max band and warning line; storage
  per mount as cell bars; the services table (problems first, status pills, CPU, RAM,
  uptime); network in/out charts; other tiles in a column grid; and the footer "History
  in RAM · 1-minute resolution · Source: …". A tile opens its 24 h chart over the page
  (P8.6.2).
- Settings page v2 (ref/settings.png): a side navigation (the device name, "Local" and
  "Hub-wide · Admin" with badges), the tab's title and hint, and every tab in sections and
  rows of the design components. This device: info grid, Display (language, quality,
  markers, room names from, the new motion setting, default view), Input & security,
  Start (start as, hub address, device name), Kiosk. Home Assistant: a status card
  (connected, URL, "HA 2026.11 · 214 entities"), the sign-in form and the token access.
  Hub: active house, theme mode and themes, port and web client, notification thresholds
  (door/window minutes, unavailable minutes, battery %) and theme import. Devices, Backups
  and Backup file: rows with pills and inline confirmations. The device form is a draft
  with an "Unsaved changes – Discard / Save" bar, and leaving with unsaved changes asks
  first (P8.6.3).
- List page v2: the title with the object count, tabs Objects / Devices / Unplaced and the
  search; objects grouped by floor and room with counts, each row with its icon, name,
  entity id, state (status dot and word or value), an inline switch for lights, switches
  and fans, and "Show in 3D" (opens the 3D view, flies there and opens the panel); devices
  and unplaced devices as rows with a placed dot (P8.6.4).
- Pairing and first run: the browser pairing page in the design (logo tile, light title,
  the `floorlight hub pair` hint, six code boxes with auto-advance and a single field that
  works without JavaScript, device name, Pair) with Geist served by the hub under
  `/fonts/…` (cached for a year); the native pairing dialog as a glass card (fingerprint,
  six-box code, name, Pair with a spinner); and a first-run card when there is no house
  and no Home Assistant: connect to a hub, connect Home Assistant, import a house
  (P8.6.5).
- Preview 3 feedback: the dashboard's KPI row is one joined strip with hairlines and
  tinted warn/alert cells; Settings → Hub picks the dark and light themes from cards with
  a mini preview; "Show in 3D" (list, bell, palette) frames the object's room with the
  object in the middle instead of a close-up (P8.6.6).
- Editor shell: a context bar under the header (floor, Plan / 3D / Wall, undo and redo,
  the wall thickness, triggers, objects, dashboards, import, touch PIN, save view, and
  Save with an "Unsaved" pill; on a short bar the dialogs fold into a "More" popover),
  a glass tool rail inside the stage (Select, Wall, Door, Window, Object) and a glass
  inspector on the right that holds the wall fields (length, thickness, height, wall
  view), the opening, object and room forms, the object library and the floor's numbers.
  The plan grid uses the theme's hairlines and selections the accent; lengths are in
  Geist Mono (P8.7.1).
- Editor forms and touch input: the opening, object, room, floors, roof, triggers,
  station and picker forms use the design components (number fields that drag and type,
  segmented choices, select menus, entity rows with Choose and Remove, danger Delete);
  the floating windows became glass dialogs (`ds::surfaces::Dialog`, modal over a scrim
  or floating with a close button); the entity picker is a palette-style list with domain
  icons; the on-screen keyboard and the PIN pad use key caps (`ds::widgets::Key`, accent
  Enter/OK, at least 44 px) and the PIN dots are drawn, not typed symbols (P8.7.2).
- Preview 4 feedback: modal dialogs are opaque panel cards (floating ones stay glass); the
  editor's plan view draws no lamp glow; the plan is fitted into the free stage and its
  overlay stays off the header; room labels, callouts, lamp markers and presence no
  longer paint over the docked detail panel or the bottom sheet (P8.7.3).
- Phone layout: Settings opens as a list of tabs and each tab as its own page with a back
  button; the list page stacks its tabs over the search field and shows two-line cards
  (name, entity, state; a tap shows the object in 3D); the web client keeps the header and
  the tab bar inside the iPhone's safe area (`env(safe-area-inset-*)`, D23); phone pages
  use 16 px margins (P8.8.1).
- Kiosk 800×480: layout tests walk every page (nothing leaves the screen, no clipped text)
  and check that every control is a 44 px touch target; the 3D title block is plain
  text, not selectable (P8.8.2).
- Motion pass: the docked detail panel slides in (200 ms), the info card fades in
  (160 ms), KPI values count up when they first show (300 ms), camera flights take 450 ms
  ease-in-out (a cut when Reduced); Expressive adds the staggered list entry (30 ms per
  row, at most 8) and three warning glow pulses on warn/alert callouts. Every animation
  settles to 0 frames (P8.8.3).
- Theme audit: a test checks text, dim and faint on panel, card and surface, status
  text on its pill and the accent's label in all six themes; `dim` and `faint` are now
  nudged to their contrast minimum on cards and surfaces too (four themes had `faint` at
  2.8–2.9:1 on cards) (P8.8.4).
- Strings, docs, screenshots: `style.rs` is gone (`ds::apply`, `ds::tokens`,
  `ds::set_motion`, `ds::set_density`); count messages use plural selectors ("vor 1 Tag",
  "1 entity") and `cargo xtask i18n-check` is clean; the guides name the new places
  (rail, List page); the README shows four screenshots from `--demo`; the architecture
  doc gains a design-system section; a long hint on the power card wraps left of the
  switch instead of running under it (P8.8.5).
- Performance verification: `docs/perf/redesign.md`; the bench workflow runs `ui-anim`
  and takes quality and scenario inputs for manual runs. On the ZimaBoard at High the
  backdrop blur costs about 6.8 ms per scene frame (orbit p95 19.38 ms, tap → visible
  23.38 ms, `ui-anim` 10.62 ms against 16.7 / 20 / 8.3 ms); at Medium orbit and tap are
  in budget. No budget was loosened; the decision is with the owner (P8.8.6).
- Preview 5 feedback: the backdrop blur runs only under the glass on screen and only
  when the scene or the glass changed (scissored passes, `Renderer::blur_backdrop`); its
  radius follows the display scale; light themes tint blurred glass at 72 %; lamp
  markers and callout anchors lie under every callout. Auto uses the 1024² shadow map at
  High on low-power Intel iGPUs (ADR 0049; ZimaBoard orbit p95 14.88 ms, tap 17.88 ms).
  The bench takes an experiment knob and reports the CPU part of a UI frame (P8.8.7).
- Wall end caps: every joint between two walls is closed by an end cap on the wall's own
  slot, so a lowered wall no longer shows the inside of its high neighbour; the outline
  is taken without the caps, so two high walls keep a clean mitre (P8.9.1, ADR 0044).
- Earlier cutaway: in Walls Auto a wall drops when the camera is within about ±96° of its
  outward normal (was ±78°), so side-on walls no longer block the view (P8.9.2, ADR 0044).
- Lifted floors: in "All floors" each floor sits 0.5 m above the one below, so the eye can
  look between them (also for picking and room focus). Markers, callouts and lamp dots
  under a higher floor's slab, seen from the camera, fade to 35 % and 85 % size; hover,
  selection or an open panel bring them back. The test is a CPU ray against the room
  polygons, allocation-free (P8.9.3, ADR 0044).
- Right-side 3D chrome: a floor stack at the bottom right (slanted plates, one per floor,
  the active one in the accent; the top tile picks "All"; hover shows the floor's name; a
  double-click toggles the exploded view; hidden with one floor). Walls and heatmap are
  tool-column buttons with popovers; the bottom segmented bar is gone (P8.9.4, U25).
- Heatmap v2: rooms get faint diagonal hairlines in the ramp colour, denser the warmer,
  instead of a flat tint (the owner's choice A1 after a first halftone version). A mini
  scale under the title's status line (mono min/max, a 4 px ramp, one dot per room with a
  value) replaces the legend box; hovering a dot outlines its room (P8.9.5, U27, U36).
- Room tags: one tag per room with the name and the values in mono with faint units. It
  lies along the inside of the back wall as seen from the camera, turned to the wall
  (U38); with the walls low or a wall seen end-on it stands upright in the back corner
  after a thin line (owner's choice B6, U37).
- Occupied rooms and presence markers follow the lifted floors in "All" (P8.9.5 follow-up
  of P8.9.3).
- Quality Ultra (ADR 0045): High plus supersampling (1.5×, 1.25× on HiDPI, capped at 4096
  per side), half-resolution SSAO with a 4×4 blur, 16-tap Poisson PCF soft shadows and
  anti-aliased edges. Desktop only (hidden on the web client and in kiosk mode, where a
  configured `ultra` falls back to High); Auto never picks it. New bench scenario
  `orbit-ultra` (Mac, report-only, 16.7 ms): p95 1.88 ms on an M4 Pro at 1440×900 @2×
  (P8.9.6).
- Shape kit and mesh atlas (D34): rounded boxes, lathe solids and extrusions built in code
  (`house::shapes`, two levels of detail, closed and inside the unit cube), a new part
  shape `Shape::Kit`, and one vertex/index buffer for every part shape. Objects draw one
  instanced call per shape group, binding the vertex buffer at the shape's offset (WebGL2
  has no base vertex). The existing look is unchanged (P8.10.1).
- Object drafts: 30 `draft_*` presets across the eight catalogue groups (living, sleeping,
  kitchen, bath, work, lamps, audio, sensors) built from the shape kit; preset parts can
  use a kit shape and be turned so a profile faces the side or the front, and every preset
  has a library group. The gallery gains an Objects page (`--gallery-objects`,
  `?gallery=objects`) that shows the drafts of one group as turnable flat-shaded views;
  one render snapshot per group (P8.10.2).
- The object catalogue (ADR 0046): 52 neutral ids in eight groups (living, sleeping,
  kitchen, bath, work, lamps, audio, sensors) replace the box presets; old ids (`sofa`,
  `bed`, `table`, `kitchen`, `cabinet`, `speaker`) and the preview drafts load as their
  nearest new shape. Lamps, sensors and the server keep their kind and gain an optional
  `look` (a catalogue id of their group; `None` = the kind's default, e.g. the pendant,
  slim floor lamp, bloom table lamp, spot, temperature and motion sensors, contact). The
  editor's library is grouped and the object form offers the looks of the kind. The
  demo house is furnished from the catalogue (P8.10.4).
- Media pill (ADR 0047): a glass pill at the bottom of the 3D stage shows the player that
  most recently started playing (or the device's pinned one) with artwork, title, artist
  and player, previous / play-pause / next, the position in seconds with a seek bar (when
  the player supports seeking), and volume, Group and Source popovers; a chip cycles
  several playing players. While the shown player plays with a known duration the UI
  draws one frame per second (never when dimmed or hidden). Settings → This device →
  Bottom bars: show the pill, pin a player (stored in `[media]` of `config.toml` and in
  the web client's settings). The demo gains two music players (P8.11.1).
- Quick access pill (ADR 0047): 1–10 chips beside the media pill (the two are centred as
  a pair). Lights, switches, input booleans and fans toggle optimistically; scenes,
  scripts and buttons run and flash; selects open a popover with their options;
  unavailable entities are dimmed; chips that do not fit scroll sideways. Admins edit the
  hub-wide list in Settings → Hub → Quick access (`hub.toml` `[quick]`); it reaches every
  role in the new `ServerMsg::QuickList`. A device follows the hub's list, hides the
  pill or keeps its own (`quick` in `config.toml`). The demo has a scene and a house mode
  (P8.11.2).
- Editor placement ghost: with the object tool the chosen object's footprint follows the
  pointer in `accent` at 50 %, with the door and window tools the opening shows on the
  nearest wall; both come from the same snap the click uses, so the click places exactly
  there. Esc or a right click drops it (back to the select tool) (P8.12.1).

### Added

- Cargo workspace with all `floorlight-*` crates and `xtask`, pinned dependencies,
  lint policy, `rustfmt.toml` and `deny.toml` (P1.1.2).
- GitHub Actions CI: fmt, clippy, test (lavapipe), MSRV 1.95, aarch64 via `cross`,
  wasm32 check and `cargo deny`; nightly macOS job (P1.1.3).
- Contributing guide, code of conduct, security policy, issue and PR templates (P1.1.4).
- `docker/Dockerfile.ci` and `cargo xtask docker-test` to run the Linux CI checks locally (P1.1.5).
- `floorlight-protocol`: entity wire types (`EntityRef`, `EntityState`, `AttrValue`, `EntityDiff`)
  and versioned `ServerMsg` / `ClientMsg` with a postcard codec (P1.3.1, P1.3.2).
- `floorlight-core`: `EntityCache` with HA `subscribe_entities` diff semantics, the client
  `Replica` with optimistic commands (confirm, take over, revert, 5 s timeout, no flicker on
  rapid re-taps) and a bounded in-process transport with batched wake-ups (P1.3.1–P1.3.4).
- `floorlight-ha`: HA WebSocket message types, compressed `subscribe_entities` decoding and a
  sans-io client state machine (auth, subscribe, `get_config`, `call_service`, reconnect
  backoff 1 s → 30 s ±20 %, ping keepalive) (P1.4.1, P1.4.2).
- `floorlight-testkit`: scriptable mock Home Assistant (token auth, scripted entities, service
  calls, faults `bad_auth` / `drop_after_frames` / `delay_ms` / `reject_services`, noise
  traffic) (P1.4.3).
- `floorlight-app`: XDG path resolution and `credentials.toml` loading that refuses files with
  permissions looser than `0600` (P1.4.5).
- `floorlight-house`: RON house schema v1 (validation, schema check with migration hook,
  byte-stable serialisation, atomic save behind feature `fs`), `examples/houses/minimal.ron`
  and the generated reference scene `bench.ron` (`cargo xtask gen-bench-house`) (P1.5.1).
- Wall extrusion with mitered junction footprints (bevel at sharp reflex corners), door and
  window holes with sill, lintel and reveal faces, hinge pivots, room floors, a shadow-only
  ceiling slab per floor and feature edges for the outline pass (P1.5.2–P1.5.4).
- Measurement tooling: allocation-free `FrameStats` histogram (0.25 ms buckets to 100 ms),
  `LatencyProbe` and `StartupMarks` in `floorlight-core`; `rss_bytes()` in `floorlight-app`
  and the `GpuMemTracker` with tracked buffer/texture wrappers in `floorlight-render`
  (P1.2.1, P1.2.2).
- Native HA connection: `floorlight-core::Core` (authoritative cache, upstream events → client
  messages, welcome snapshot on `Hello`), `ws://` / `wss://` transport in `floorlight-ha`
  (feature `tokio`; rustls with `ring`, platform verifier, optional custom CA file) and the
  `floorlight-app` I/O thread on a tokio `current_thread` runtime (P1.4.4).
- Native app shell: winit window, wgpu surface, render on demand (idle = 0 frames,
  `WaitUntil` only for long-press polls, command timeouts and egui repaints), surface
  recovery without busy loops, pointer and touch input, `--house` / `--ha-url` (P1.6.1).
- egui layer after the 3D pass: connection banner, F3 debug HUD (FPS, frame p95, RAM,
  GPU memory) and Fluent localisation with embedded German and English `.ftl` files;
  the language follows `FLOORLIGHT_LANG` or the system locale (P1.6.7).
- Benchmarks: `floorlight --bench idle|orbit|toggle|startup` renders offscreen and writes a
  `BenchReport`; `cargo xtask bench` runs it against the mock HA (bound entities plus noise
  on unbound sensors), `cargo xtask budget-check` compares reports with `budgets.toml`
  (absolute, relative to a `main` baseline, or report-only) and `cargo xtask size-check`
  guards the 40 MB binary budget; CI runs orbit and idle on lavapipe at 800 × 600 (P1.2.3).
- ZimaBoard self-hosted runner guide (`docs/dev/zimaboard-runner.md`) and the `bench.yml`
  workflow for absolute budgets on real Intel hardware, never on fork PRs (P1.1.6).
- Vertical slice: tapping a lamp toggles its HA light; the optimistic state is drawn in the
  very next frame (emissive tint from `rgb_color` / warm white × brightness), the
  confirmation changes nothing, an error reverts in the next frame; drags never toggle
  (P1.7.1).
- Allocation checks: a dhat test asserts zero per-frame allocations in floorlight's render
  path, core and replica over 300 steady orbit frames and prints wgpu's own count; a
  10-minute soak (nightly) asserts live-heap growth below 1 MiB with egui on (P1.7.2).
- Phase 1 budget report `docs/perf/phase-1.md`: lavapipe, Mac and (pending) ZimaBoard (P1.7.3).
- Redraw policy foundation: only entities bound to house objects (and connection changes)
  trigger a frame (P1.2.3).
- `floorlight-render`: GPU context with Pi-capped limits, u16/u32 index and MSAA detection;
  instanced block, wall/floor and screen-space edge pipelines with flat blueprint shading
  (bench house in 3 draw calls); headless snapshot tests per adapter class (lavapipe, Metal);
  `OrbitCamera` with clamps and inertia; CPU ray–OBB picking (P1.6.2–P1.6.6).
- `floorlight-ui`: pointer/touch gesture recognizer (tap, double tap, long press, orbit, pan,
  pinch, wheel) (P1.6.5).
- Device kinds (phase 2, WP2.1): the `DeviceKind` trait and `DeviceRegistry` with the
  `light`, `switch`, `contact`, `onoff` and display-only `generic` kinds; objects are drawn
  as parts (lamp types ceiling, pendant, floor, table, spot, LED strip polyline, generic;
  cylinders as a second instanced mesh); light colour from `rgb_color`, `hs_color` or
  `color_temp_kelvin` with brightness as intensity (P2.1.1, P2.1.2).
- Door leaves and window sashes swing (90°) or tilt (30°) from their contact sensor over
  300 ms ease-out; idle returns to 0 frames (P2.1.3).
- Long press or right click opens the detail panel (side panel in landscape, bottom sheet in
  portrait) with only the light controls `supported_color_modes` allows; sliders send at most
  one command per 100 ms and always the final value; a confirmation hook for future kinds
  (P2.1.4, P2.1.5).
- While disconnected, the scene is greyed out, taps and panels are locked with a hint, and a
  pending slider value is dropped; reconnecting restores everything (P2.1.6).
- `examples/houses/devices.ron` with one object per device kind.
- House editor (phase 2, WP2.2; `E` on the desktop): plan view with a 10 cm grid and live 3D
  preview (`Tab`), undo/redo 200 steps (Ctrl/Cmd+Z, Shift), per-floor geometry rebuilds
  (P2.2.1); wall tool with snapping (endpoint, wall, right angle, 15°, grid; Alt off), live
  lengths and typed lengths, wall splitting at T-junctions and crossings (P2.2.2); room
  detection by double click, with open wall ends marked (P2.2.3); door and window tool with
  drag along the wall and a properties form (P2.2.4); floors window and floor switcher
  (P2.2.5); object library with furniture presets, lamps and sensors, a move/rotate/scale
  gizmo at 1 cm and LED strip polylines (P2.2.6); entity picker from the HA registry with a
  state-list fallback (`ListEntities` / `EntityList`, protocol version unchanged) (P2.2.7);
  atomic save with the last 20 backups and a backup before schema migrations (P2.2.8);
  PIN-protected touch editor (`--touch-editor`) that may only move objects and assign
  entities and locks after 2 minutes (P2.2.9).
- Views (phase 2, WP2.3): wall cutaway — camera-facing walls drop to a 0.30 m plinth over
  250 ms, with an auto / all high / all low toggle — driven by a per-slot float texture in the
  vertex shaders, so nothing is rebuilt (P2.3.1); floor views (active floor, below dimmed to
  25 %, above hidden) and an exploded view (1.5 × height gaps, walls low), animated over
  300 ms, with objects and picking following their floor (P2.3.2); camera flights, saved
  views, a home view per floor and double-tap room focus (P2.3.3).
- Sweet Home 3D import (phase 2, WP2.4): the `Importer` trait and an `import-sh3d` feature that
  reads `Home.xml` from `.sh3` files (levels, walls, doors, windows, rooms, furniture as boxes;
  unknown or broken items are counted, the result always validates) (P2.4.1); "Import …" in
  the editor with the native file dialog on the desktop and a browser confined to `/media` in
  kiosk mode, plus `--import <file>` and `--kiosk` (P2.4.2).
- House file: optional `Object.device`, `Object.points` and `View.home` (schema stays 1;
  ADR 0013 addendum 1).
- Hub server (phase 3, WP3.1): `--role hub` (headless) and `--role hub+app` serve the protocol
  on port 7420 (`--port`); a sans-io session fan-out routes commands and results per client,
  broadcasts state and resyncs stalled clients (P3.1.1). Pairing with 6-digit single-use codes
  (5 min, lock after five failures), 256-bit device tokens stored as SHA-256 in
  `hub/devices.toml`, roles viewer / controller / admin per message, a one-time admin code on
  first start, `floorlight hub pair --role <role>`, and a devices panel with revoke (P3.1.2).
  TLS and plain HTTP on one port with a self-signed ECDSA certificate (or your own files);
  native clients pin its fingerprint, which is printed next to every code (P3.1.3). The core
  host owns the house: clients save with a base revision, stale saves conflict and are
  exported to `<house>-conflict-<unix>.ron` (P3.1.4). Hub-wide settings move to `hub.toml`
  (old `config.toml` files are split, with a backup) and are editable by admins (P3.1.5). HA
  credentials can be set through the hub only over TLS or on the hub machine itself, and
  `floorlight import <file|bundle> [--with-secrets]` works without a window (P3.1.6).
- Client role (phase 3, WP3.2): `floorlight --role client --connect host[:port]` shows a
  pairing dialog on the first run (the hub certificate's fingerprint to compare and the code),
  stores token and fingerprint in `credentials.toml` `[hub]` (0600) and then connects over TLS
  pinned to that certificate. Losing the hub shows the same banner and backoff as losing HA; a
  version mismatch or a revoked device stops with a message. `cargo xtask bench --scenario
  toggle --remote [--connect <hub>]` measures through a hub; `budget-check` allows the remote
  toggle 5 ms more than the local one (P3.2.1). `floorlight pair --connect <hub> --code <code>
  [--fingerprint <…>]` pairs without a window (kiosks, scripts); it checks the fingerprint
  before anything is sent.
- Web client (WP3.3): the shell shared with the native binary runs in the browser on WebGPU,
  with WebGL2 as the fallback (`?backend=webgl2` forces it) (P3.3.1). Browsers pair on `/pair`
  with a code and keep an HttpOnly, SameSite=Strict cookie; the WebSocket accepts browsers
  only from the hub's own origin (P3.3.2). `cargo xtask web-build` builds, optimises and
  compresses the client (first load 2.48 MiB gzip, budget 5 MiB); `--features web` embeds it
  in the hub, which serves it as an installable PWA (P3.3.3). `?stats=1` shows the frame-time
  p95 and the graphics API for device tests (P3.3.4). Remote-access guide for Tailscale and
  Caddy (P3.3.5). `cargo xtask mock-ha` runs a mock Home Assistant for manual tests.
- Phase 4, overlays (WP4.1): an overlay framework in `floorlight-ui::overlay` (projected
  anchors at constant screen size, distance fade, priority collision with a 4 px hysteresis,
  marker density None / Important / All as a device preference) (P4.1.1); a redraw policy
  that draws only for visible bindings and refreshes numbers at most once per second, with
  the `idle-live` bench and a report-only `tap_to_confirmed_p95_ms` (P4.1.2); room labels and
  climate badges with temperature, humidity, CO₂ and further values, edited in a new room
  form (P4.1.3); a per-floor heatmap of temperature, humidity or CO₂ with a legend (P4.1.4).
- Phase 4, media (WP4.2): media players glow while playing, a tap plays or pauses, and the
  panel has artwork, title, artist, transport, volume and source controls; a media card
  overlay with artwork, play/pause and volume. Artwork is fetched by the core host (`ureq`,
  HA token only for HA-relative URLs, 256² RGBA, LRU 16) and sent to clients, which never
  see the HA URL or token (P4.2.1). Sonos groups join and unjoin from the panel and show on
  every member's card (P4.2.2). An Apple TV remote pad uses the assigned or sibling
  `remote.*` entity (P4.2.3).
- Phase 4, stations (WP4.3): a station object shows chosen values of one HA device (or a
  hand-picked entity list), current state only, indoors or outdoors, with its own panel
  (P4.3.1); the HydroNode profile adds an incident badge by severity, the air quality band as
  accent and the analysis with live `hydronode_*` events, which the core now subscribes to and
  forwards; `cargo xtask capture-ha` records a redacted fixture (P4.3.2).
- Phase 4, server dashboards (WP4.4): `DataSource` trait, `HaEntitySource` and 24 h
  in-memory ring buffers (`HistoryStore`, 4.5 MiB cap per ADR 0038, allocation-free live
  recording) (P4.4.1); batched HA recorder backfill (`history/history_during_period`) on
  the core host with client mirroring via `GetHistory` (P4.4.2); viewer "3D | Dashboard"
  tab bar, server tabs + horizontal swipe, responsive tile grid with thresholds, cached
  24 h sparklines, detail min/max line charts, admin dashboard setup persisted in
  `hub.toml` `[[dashboards.servers]]` (P4.4.3); server object mini overlay (CPU/RAM bars,
  worst-tile status dot, warning marker at `Important` density, tap to open its dashboard)
  (P4.4.4).
- Phase 5, lamp glow (WP5.1): every lit lamp glows in one extra additive, instanced pass —
  camera-facing billboard (floor, table, generic lamps), floor decal clipped to the lamp's
  room (ceiling, pendant, spot), translucent spot cone and LED strip line glow; glow colour
  and strength follow the emitter's emissive (staged with it, no per-frame allocation) and
  the cutaway and floor views; bench scenario `orbit-lit` with every bench-house lamp on,
  checked against the orbit budget (P5.1.1).
- Phase 5, sun and shadows (WP5.2): the core host computes the live sun (NREL SPA via
  `solar-positioning` 0.8.0, from HA's `get_config` location) and broadcasts `ServerMsg::Sun`
  only when it moved ≥ 1° or day/night flipped (P5.2.1); a cached 2048² sun shadow map with
  3×3 PCF, cast by walls, floors, the shadow-only ceiling slabs and objects, so sunlight
  enters only through windows; re-rendered only when the sun, the house or a door/window leaf
  changes; night ambient below the horizon; bench reports `shadow_frame_p95_ms` (P5.2.2).
- Phase 5, themes and quality (WP5.3): built-in Blueprint dark and light theme files plus
  user themes (`<config>/themes/*.toml`, robust against broken files) on the core host,
  sent as `ServerMsg::Theme`; Auto mode switches at sunrise/sunset, a manual mode wins;
  render palette and egui visuals follow; theme mode and pickers in Hub settings (P5.3.1).
  Quality presets Low/Medium/High/Auto (MSAA, shadow map size, render scale, spot cones),
  per device, with Auto stepping down after 3 s of slow interaction frames (P5.3.2).

- Phase 6, settings (WP6.1): one settings window (⚙ top right, editor bar) with tabs This
  device (role, hub status and versions, language live, quality, markers, start view,
  on-screen keyboard, startup role with restart, kiosk timings), Home Assistant, Hub
  (themes, theme import, dashboards), Devices, Backups and Backup file. Device settings are
  validated and written atomically; `HubInfo`/`HubLink` tell a client its hub's state and
  version (P6.1.1). `.floorlight` bundle export and import in the app with a preview and
  credentials only on request over a secure connection; the CLI uses the same code
  (P6.1.2). Daily house backups for 14 days, a 50 MiB cap and restore from the app (P6.1.3).

- Phase 6, authentication (WP6.2): sign in to Home Assistant with username, password and
  MFA from the settings, no browser needed; access and refresh token are stored 0600 and
  the access token renews itself; a revoked login asks to sign in again (P6.2.1).
  Optional `keyring` feature: the HA secrets in the macOS Keychain, falling back to the file
  (P6.2.2).
- Phase 6, kiosk (WP6.3): an on-screen keyboard (QWERTZ/QWERTY, symbols for URLs) for
  kiosk and touch (P6.3.1); `--kiosk` fullscreen with cursor hiding, return home after
  2 min, dim after 5 min, screen off in the night window, wake by touch without switching,
  sysfs backlight or overlay dimming, `docs/guide/kiosk.md`, a cage systemd unit and a udev
  rule (P6.3.2).

- Phase 6, localisation (WP6.4): `cargo xtask i18n-check` in CI (key parity, unknown keys,
  untranslated egui strings, plural selectors for counts); every remaining hard-coded text
  and raw error goes through Fluent; count messages use plural selectors; the browser
  pairing page speaks the browser's language (P6.4.1).

- Phase 6, design pass (WP6.6): design tokens from the theme palette for both themes
  (spacing, type scale, radii, panel/card/text/status colours) and shared widgets; the
  dashboard, server overlay, charts, banners and editor colours follow the theme (P6.6.1).
  The left list gets a Devices tab (grouped, unplaced first, focus on click) (P6.6.2).
  Pairing by QR code: the issued code is shown as a QR of the hub's pairing page, which
  fills the code in (P6.6.3).
- V1 performance report `docs/perf/v1.md`: every SPEC §7 budget on the ZimaBoard, the Mac and lavapipe; all ZimaBoard budgets met (P6.5.1).
- User guides (install, first house, Home Assistant, hub and web, backups), `docs/architecture.md`, `docs/dev/extending.md` with four compiling examples (`DeviceKind`, `OverlayWidget`, `DataSource`, `Importer`) and `cargo xtask doc-links` with a test that every relative docs link resolves (P6.5.2).
- Covers (`cover`): blinds and garage doors whose slab follows `current_position` (300 ms tween), open/stop/close and a position slider; garage doors and gates ask before a tap acts, with a new confirmation prompt for every kind that asks (P7.1.1).
- Fans (`fan`): blades spin at `percentage` × 3 rev/s while on, paced at 30 FPS and only while visible; speed slider and preset modes. Thermostats (`climate`): tinted while heating or cooling, a tap opens the panel with current temperature, setpoint (−/+, slider) and HVAC modes. New presets `blind`, `garage_door`, `fan`, `lock`, `thermostat` (P7.1.2).
- Locks (`lock`): a pin shows locked (green), unlocked (amber) or jammed (red); every tap asks first; the panel has Lock and Unlock (P7.1.3).
- Scenes, scripts and buttons (`trigger` kind): a tap runs them (`turn_on` / `press`). The house's `triggers` list shows as a button bar at the top; the editor's Triggers window adds and removes them (P7.1.4).
- Presence radars (LD2450 via ESPHome): a `Sensor(Presence)` object maps its target x/y sensors through its pose and field of view to person markers on the floor, drawn over the 3D view without a mesh rebuild and refreshed at up to 10 Hz; the editor fills the three targets from the entity prefix (P7.3.1).
- Packaging: `cargo xtask dist` tarballs, `.deb` metadata for cargo-deb (maintainer `contact@hydronode.tech`), a hardened `floorlight-hub.service`, and `.github/workflows/release.yml` that builds Linux x86_64/aarch64 and macOS into a draft release on `v*` tags with the web client required (P7.7.1).
- macOS: `cargo xtask macos-app` builds an unsigned `floorlight.app` and zip; install notes in the guide (P7.7.2).
- Data sources: sans-io parsers for Prometheus (instant queries; range parsing ready for a later backfill), Glances v4 (cpu, memory, file systems, containers) and Uptime Kuma status pages, turning responses into entities under their own source (P7.5.1–P7.5.3, wiring follows with P7.8.2).
- Room occupancy (Aqara FP2 zones or any `binary_sensor`): a room's `occupancy` sensor tints the room's floor while it reports `on`; bound from the room form in the editor (P7.3.2).
- The object and device list opens in the full editor too (☰ in the editor bar); with an object selected, its Devices tab offers the entities the picker would and a click assigns one (P7.6.4).
- More sources (`hub.toml` `[[sources]]`): further Home Assistant instances (token in `credentials.toml` `[sources.<id>]`) and polled Prometheus, Glances and Uptime Kuma, each on its own task. Their entities are written `"<id>:<entity>"`; commands route to their instance; a source's snapshot never drops the others' entities; a failed poll shows its entities as unavailable; the banner follows the primary HA only (P7.8.2, P7.5.1–P7.5.3). Guide: `docs/guide/sources.md`.
- Roofs: flat (following the real outline, with overhang) or gable on the top floor, edited in the floors window; shown only with all walls high, never in the cutaway, low walls or exploded view; a per-device **Roof** toggle (P7.6.1).
- Wall view: select a wall or opening in the editor → **Wall view** shows the wall from the front; drag doors and windows along it and up or down, their right and top edges to resize; snapped to 5 cm, kept inside the wall, one undo step per drag (P7.6.2).
- Active house picker: admins switch the hub's house in Settings → Hub without a restart; every client shows the new house at once; unknown names are refused (`ClientMsg::SelectHouse`, `ServerMsg::HouseRefused`) (P7.6.3).

### Fixed

- The F3 HUD, the heatmap legend and the floor switcher no longer overlap: screen chrome
  is stacked in named slots (P5.F.1).
- Sensor objects show a value badge with a status dot and, in their panel, the value and
  a 24 h chart (P5.F.2).
- The heatmap and the room climate badges take sensor objects inside a room into
  account; without any source the legend says how to set one up (P5.F.3).
- Dragging a slider in the detail panel no longer orbits the camera (P5.F.4).
- Side lists are never silently empty: refused entity lists are explained, the device
  combo falls back to entity groups, the panel names a missing entity, and a searchable
  object list opens from the top left (P5.F.5).
- Phase 4 review (C1, I1, I2, I4, M2, M4, N1): a dashboard tile added at runtime is backfilled at once; the 24 h history no longer freezes after a gap
  or a quiet sensor at startup (samples are clamped against the wall clock, not the newest
  sample); artwork decoding refuses images over 4096 px per side and runs with a 64 MiB
  limit; artwork is served for media players only (no camera or person pictures for
  viewers); the dashboard sync no longer allocates or rewrites the scene bits on every
  frame and wake; `capture-ha` also redacts addresses with ports, host paths and the
  location; a non-ASCII UTC offset no longer panics the ISO 8601 parser.
- The render tests share one headless GPU context per test binary: parallel device
  creation and teardown crashed the `pipelines` binary with SIGSEGV on lavapipe CI.
- Phase 3 review (I1–I7): an admin can no longer redirect the stored HA token with a new
  URL; house revisions are unique across hub restarts; a lost save no longer blocks the
  editor; the save on window close survives a busy I/O loop; a stalled client gets the
  house and its save result after the resync; the hub pings sessions, closes silent ones and
  sends a `Heartbeat` so browsers notice a dead hub; `?stats=1` shows the time between
  frames.

- Phase 3 review minors (M1–M10, M12, N1–N5): a hanging Home Assistant no longer stalls
  pairing and sessions (the connect runs as a task, sends are bounded); both client links
  reconnect instead of dropping messages when the UI falls behind; a revoked browser goes
  back to `/pair` (new `GET /auth`) and a protocol mismatch stops retrying; the `web`
  setting is honoured; `floorlight hub pair` prints the certificate the hub really serves;
  a changed hub certificate tells native clients to pair again
  (`ConnectionState::CertificateChanged`); device ids are never reused and a session
  revoked before it opens is refused; `devices.toml` is written at most every 10 minutes
  per device on connect; native pairing requires the fingerprint proof (ADR 0037 rationale
  corrected); pairing forms from other origins are refused; the service worker keeps one
  cache per build and the page for offline starts; `standalone` holds `hub/lock` so
  `floorlight import` cannot race it; `%XX` form escapes need two hex digits; the
  remote-access guide explains the refused socket behind a remote proxy and the port-wide
  cookie.

- The client role noticed a lost hub only when the TCP connection closed; behind a pulled
  cable it stayed "connected". The hub link now pings every 5 s and reconnects after 15 s
  without any frame (found in the ZimaBoard test, P3.2.1). `xtask bench --remote --connect`
  uses this machine's pairing instead of the mock credentials.

- Phase 2 review (`docs/reviews/phase-2.md`): object ids are unique across the whole house
  (two floors reusing an id bound both lamps to one object) (C1); the Sweet Home 3D import
  refuses oversized files and inflation bombs (I1) and snaps rooms drawn on inner wall faces
  to the wall nodes (I5); an import saves unsaved edits first (I2); `E` cannot open the full
  editor past the touch PIN (I3); the editor keeps the wall graph planar (I4).
- Phase 2 review minors (M1–M14): LED strips move with their object; `config.toml` is written
  `0600`, a save error no longer writes an empty file and the PIN pad waits 60 s after five
  wrong PINs; the cutaway takes the outside from rooms and door leaves follow their wall;
  room focus works on every floor; imports are framed; the kiosk file list is cached; the
  SH3D report ignores settings elements and group children keep their level; the registry
  listing times out after 10 s and hides disabled entities; the viewer offers "Import …" and a
  kiosk import saves directly; the allocation test counts the upload staging as ours.
- The editor's plan view shows doors and windows again: seen from above at full wall height
  the lintel hid them, so the plan overlay now draws floor-plan symbols (a gap in the wall,
  the door leaf with its swing arc, the window's glazing lines).
- The ceiling outline was built from a random hash-map start, so the same house produced
  different (equivalent) mesh bytes; geometry is deterministic now.

- Phase 1 review (`docs/reviews/phase-1.md`): a timed-out command no longer spins the event
  loop while minimised; surface recovery retries after resize, focus or input; a removed
  entity's lamp stops glowing; `--ca-file` / `FLOORLIGHT_CA_FILE` for self-signed `wss://`;
  10 s auth-handshake timeout; RSS sampled only while the HUD is visible;
  `FLOORLIGHT_HA_URL` is validated like `--ha-url`.
- Phase 1 review minors: the I/O thread resyncs the UI with a snapshot after a full queue
  (M1); TLS with a custom CA is tested end to end against the mock HA (M4); the allocation
  test covers entity deltas and a running door swing (M6); `budget-check` fails when a
  budgeted scenario has no report (M7); workflow actions are pinned to commit SHAs (M10).
- The lavapipe benchmark in CI is report-only (owner decision, ADR 0024 addendum 1); the
  ZimaBoard absolute budgets stay the gate.
- The lavapipe orbit gate in CI reports the median of 3 runs (`xtask bench --repeat 3`):
  single runs on shared runners varied by up to 80 % with no code change (same commit,
  2-CPU Docker: 5.6–6.1 ms on main and on the branch). The budget is unchanged.
- Phase 6 review fixes (`docs/reviews/phase-6.md`): the kiosk sees touches on panels and
  the on-screen keyboard, and a wake touch reaches no widget (C1); bundles up to 16 MiB
  keep the session, larger ones are refused with a message (I1); an abandoned MFA step no
  longer blocks later sign-ins, a wrong code can be retried, the prompt has Cancel (I2); an
  applied bundle's hub settings and credentials take effect at once (I3); an export with
  credentials carries keyring secrets (I4); bundle, theme and restore messages are
  translated (`Notice`, `ServerMsg::RestoreFailed`) (I5); a revoked login shows the
  sign-in banner on every client (I6); bundle themes are validated (M6); a restart keeps
  the command line's role when none is stored (M5).
- A fresh install starts: without `houses/home.ron` the core host serves a house with one
  empty floor and writes it (and the houses folder) on the first save. An explicit
  `--house` that does not exist is still an error.
- The native app can paste into and copy from text fields (HA login, token, hub address):
  `egui-winit` now has its `clipboard` feature (ADR 0031 addendum 18).
- Symbols (▶, ⚙, ☰, ⚠, …) render instead of empty boxes: egui's symbol fonts are enabled
  (`monochrome_emoji_fonts`), symbols no shipped font has are replaced, and a test checks
  every character the UI draws.
- The "3D | Dashboard" tabs are placed through the chrome's top centre slot, so elements below them (the trigger bar) are no longer covered by an invisible tab area (P7.1.4).
- Phase 7 review fixes: extra sources' entities in every picker; a lost extra HA shows its entities unavailable; spinning fans no longer re-render the shadow map and spin only while the scene shows them; presence asks for no frames in the editor; poll sources refuse credentials in URLs and odd Kuma slugs, skip unreadable Glances container lists and restart after a bundle import; host-level tests for oversized and stalling endpoints; the allocation test covers fans, blinds and radars.

### Changed

- `AppState` and the OS-free shell moved from `floorlight-app` into `floorlight-ui::app`
  behind a `Host` trait with an injected clock; `floorlight-app` and `floorlight-web` are thin
  hosts (P3.3.1, plan D7).

- The ZimaBoard bench skips changes that touch only documentation (`docs/**`, `*.md`).
- `idle-live` CPU budget on the ZimaBoard raised from 2 % to 5 % (live traffic, not idle;
  pure idle stays 2 %; ADR 0024 addendum 2). The macOS nightly runs only on its schedule,
  the ZimaBoard bench only on `main` and by hand, and CI skips documentation-only changes.

- Device texture limit: content textures stay ≤ 2048, window-sized render targets may use
  up to 4096 so 2560 × 1440 and Retina windows work; oversized windows are scaled with
  `fit_surface` (ADR 0035, supersedes the texture clause of ADR 0003).

### Decisions

- ADR 0037: certificate pinning at pairing — the user compares the fingerprint, the code binds
  the pairing to it (owner Q1 = A; supersedes the pinning sentence of ADR 0009 and 0033).
- ADR 0031 addenda 9 and 10: `axum` without its `ws` feature (it would pull a second
  tungstenite), `hyper`, `hyper-util`, `tower-service`, `rcgen`, `tokio-rustls`; `zip` in
  `floorlight-app` for bundles.

- ADR 0031 addendum 2: `futures-util` and `unic-langid` become direct dependencies (both already transitive).
- ADR 0031 addendum 3: rustls with `ring`, tokio-tungstenite `__rustls-tls` (P1.4.4).
- ADR 0031 addendum 4: `tracing-subscriber`; egui feature set and font licence exception (P1.6.1, P1.6.7).
- ADR 0013 addendum 1: optional `Object.device`, `Object.points`, `View.home`.
- ADR 0031 addendum 5: `rustls` in `floorlight-testkit` for the mock's `wss://` mode.
- ADR 0031 addendum 6: `ring` directly in `floorlight-app` for the touch-editor PIN hash.
- ADR 0031 addendum 7: `zip` 9.9 and `roxmltree` 0.21 for the Sweet Home 3D import.
- ADR 0031 addendum 8: `rfd` 0.18 (XDG portal, no GTK) for the desktop file dialog.
- ADR 0035: texture limit 2048 for content, 4096 for window-sized targets.
- ADR 0036: the zero-allocation rule covers floorlight's code; wgpu internals are measured and bounded by the soak.
