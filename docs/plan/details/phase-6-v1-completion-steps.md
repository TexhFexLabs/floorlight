# Phase 6 – V1 completion (with WP5.F): implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. In this project the owner chose native execution (CLAUDE.md): one session implements every task itself; a fresh agent reviews the finished phase.

**Status:** approved by the owner on 2026-11-29, in advance ("plan phase 6 perfectly, I approve it now; answer every question yourself with what makes most sense and gives the best experience"). The questions below were therefore decided by Claude (recommended option); each decision is recorded here and, where it touches an ADR, in an addendum in the PR that implements it.

**Goal:** fix the owner's phase 5 findings (WP5.F), then finish V1: settings in the app, bundle and backups, the HA login flow and keyring, kiosk with on-screen keyboard and power behaviour, complete DE/EN, a token-based design system with object/device lists and QR pairing, the V1 budget report, the docs and the `1.0.0` release.

**Architecture:**
- **Testable UI pass.** `Shell::redraw` needs a GPU; the egui part of it (`draw_egui`) is split into `build_ui(ctx, ui, frame, info) -> (egui::FullOutput, Option<PanelOutput>)`, which needs no GPU, and the tessellate/paint half. `Shell::ui_pass_for_test(now_ms, host) -> egui::FullOutput` (`#[doc(hidden)]`) runs `build_ui` headless. Every layout test of this phase (HUD vs legend, panel input, lists, settings at 800×480 and 1920×1080) uses it with the existing `FakeHost` pattern from `crates/ui/tests/dashboard.rs`.
- **Screen chrome has named slots.** `ui::chrome` owns the fixed screen furniture (HUD, heat legend, floor switcher, import button, views menu, wall toggle, touch-edit button, page tabs). Each element is placed through `Chrome::place(slot, id, size)`, which stacks elements of the same corner in a fixed order and reports the rects; nothing anchors at a hard-coded offset any more.
- **Effective room climate.** A room's climate is its explicit `RoomClimate` plus the sensor objects standing inside its outline (`rooms::room_at`), classified by the entity's `device_class` (temperature, humidity, carbon_dioxide) and unit. Explicit bindings win. One pure function `ui::climate::effective_climate(house, replica) -> Vec<RoomClimateView>` feeds the climate badges, the heatmap and the history host's series list (via the same rule in `floorlight-house`, which has no replica: there the rule uses only explicit bindings plus every sensor object's entity, and the UI decides the class).
- **Settings are one window.** `ui::panels::settings::SettingsPanel` with tabs *This device*, *Home Assistant*, *Hub*, *Devices*, *Backups*, *Bundle*. Per-device values go through `Host` (`DeviceSettings`), hub-wide ones through the existing admin messages. The existing `HubSettingsPanel`, `DevicesPanel` and PIN setup become tabs of it. A gear button opens it from the viewer too (not only from the editor bar); hub-wide tabs are shown only to admins.
- **Bundle, backups and login run on the core host.** New admin `ClientMsg`/`ServerMsg` variants (appended at the end of the enums; postcard is positional, the hub and every client update together, M6 from phase 5 accepted while unreleased) carry bundle bytes, backup lists, restore requests and the login flow steps. The web client gets the same features through the hub; the native standalone app runs the same code in its own core host.
- **Kiosk is a state machine in `ui`.** `ui::kiosk::IdleMachine` (sans-io, wall clock passed in) turns input timestamps into `Active → Home → Dim → Off` and deadlines for `Shell::next_wake_ms`; the host applies the brightness (sysfs on native, a software overlay otherwise). The on-screen keyboard is a pure egui widget in `ui::osk` that injects `egui::Event::Text`/`Key` into the next frame's input.

**Tech stack:** as phase 5. New dependencies (each with an ADR 0031 addendum in the PR that adds it, pinned, minimal features):
- `keyring` 4 (`=4.2.0`, SPEC §14, feature `keyring` of `floorlight-app` only; Keychain on macOS, Secret Service on Linux) — addendum 16 (P6.2.2).
- `qrcodegen` 1 (`=1.8.0`, MIT, no dependencies, `no_std`-friendly, builds for wasm) in `floorlight-ui` — addendum 17 (P6.6.3). A hand-written QR encoder (Reed–Solomon, masking, version selection) is rejected: hundreds of lines with no test oracle.
- No crate for zip (already `zip =9.9.0`), HTTP (`ureq` already in `app`), TOML, time (dates from Unix seconds by hand, as the sun tracker does).

**Spec:** [`docs/SPEC.md`](../../SPEC.md) (§3 roles, §4 phase 6, §7 budgets, §8.6 hub, §9 HA, §10.2 config, §10.3 bundle and backups, §11 UI, §12 security, §14 dependencies). To-dos and acceptance: [`../phase-6-v1-completion.md`](../phase-6-v1-completion.md) and WP5.F in [`../phase-5-light-sun.md`](../phase-5-light-sun.md). ADRs 0008, 0014, 0017, 0026, 0028, 0029, 0030, 0031, 0032, 0033, 0036. Executors read all of them. Each task maps to one to-do ID.

## Decisions (owner delegated all of them, 2026-11-29)

| # | Question | Decision | Why |
|---|---|---|---|
| D1 | Which sensors count for a room's climate (P5.F.3)? | Explicit `RoomClimate` first; otherwise every bound sensor object inside the room outline, classified by `device_class` (`temperature`, `humidity`, `carbon_dioxide`), falling back to the unit (`°C`/`°F`/`K`, `%`, `ppm`); several candidates: the first by object id | The owner placed sensor objects and expected them to work; no extra editor step. The room form keeps the explicit override |
| D2 | Where does the sensor card live (P5.F.2)? | A new `SensorBadge` overlay (value, unit, status colour) on every bound `Sensor(Climate | Generic)` object, plus a `sensor` panel section (big value, 24 h sparkline via `draw_detail_chart`) when its detail panel opens | Reuses the overlay layout and the dashboard chart; one tap opens the panel, like every other device |
| D3 | Process role and hub address in settings (P6.1.1) | Stored in `config.toml` `[device] role`, `hub`; CLI flags still override; a change shows "restart needed" and offers "restart now" on native (re-exec), never applies live | Switching role live would tear down the I/O thread and the hub server; a restart is honest and simple |
| D4 | Hub status for a client | New `ServerMsg::HubInfo { version: Box<str> }` after `Welcome`; the client role's hub link reports its own state as `ServerMsg::HubLink(ConnectionState)` instead of reusing `ConnectionState` (which stays HA's state) | The UI can tell "hub unreachable" from "HA down" and "hub runs another version" |
| D5 | Bundle transfer to the web client | `ClientMsg::ExportBundle { with_secrets }` → `ServerMsg::Bundle { name, bytes }` (admin; secrets only if `credentials_allowed`); import: `ClientMsg::ImportBundle { bytes, with_secrets, apply }` → `ServerMsg::BundlePreview(BundleDiff)` then, with `apply`, `ServerMsg::BundleApplied` | One path for all roles; a 1 MB bundle is a few frames of WS traffic |
| D6 | Backup naming | Rolling: unchanged (`<stem>.<unix_ms:016>-<n:03>.ron`, keep 20); daily: `<stem>.daily-<YYYYMMDD>.ron`, keep 14 days; migration: `<stem>.migrate-<unix_ms>.ron`; cap 50 MiB over the whole backups dir, oldest first, never the newest backup of a house | Names sort by date, kinds are visible without metadata |
| D7 | HA access token lifetime handling | Refresh at `expires_at − 120 s` on a blocking worker thread; the WS session stays up (HA does not close an authenticated socket when the access token expires); the new token is used for the next connect and for artwork; a revoked refresh token sets `ConnectionState::AuthFailed` and the UI opens the login form | Matches HA's documented behaviour; no reconnect every 30 min |
| D8 | Keyring scope | Only the HA secrets (`ha_token` or `refresh_token`) and the hub device token move into the keyring; `credentials.toml` keeps a marker `store = "keyring"`; any keyring error falls back to the 0600 file with one `warn!` | Smallest change; the file stays the source of truth for what exists |
| D9 | On-screen keyboard trigger | Opens when an egui text field has focus and the device is `--kiosk`, `--touch-editor`, or the last pointer event was a touch (web phones keep their own keyboard: the OSK only appears there if the user enables it in *This device*) | Native phones' keyboards are better on the web; kiosks have none |
| D10 | Night window | Per device `[kiosk] night = "22:00-06:00"` local time (offset from the host's local time; the web client never runs kiosk); empty = no night | SPEC: configurable, per device |
| D11 | Design pass scope (P6.6.1) | Token-based: `ui::style::Tokens` (spacing 4/8/12/16/24, type scale 12/14/16/20/28, radius 6/10, colours from the theme palette) applied to egui `Style` for both themes, and every panel built from shared widgets (`card`, `section`, `value_row`, `icon_button`). No hand-tuned pixel art: the owner's redesign (announced for 2026-11-30/12-01) replaces the token values and widget bodies, not the call sites | The redesign is coming; tokens make it a values change |
| D12 | i18n lint | `cargo xtask i18n-check` (CI job step in `clippy`): key parity DE/EN, every `i18n.t("…")` key exists, and no string literal passed to `label`, `button`, `heading`, `checkbox`, `selectable_label`, `on_hover_text`, `Window::new`, `RichText::new` in `crates/ui/src` except symbols (≤ 2 chars, digits, `"✕"`-style glyphs) or lines marked `// i18n-ok: <reason>` | A grep lint is cheap and catches regressions |

## Global constraints

- Everything from phases 1–5 still holds:
  - the wasm rule: `core`, `ha`, `protocol`, `house`, `render`, `ui`, `sources` build for `wasm32-unknown-unknown`; no tokio, no `std::fs`, no OS clock in their non-feature-gated code. The login flow state machine (`ha::login`) is sans-io; HTTP runs in `app` with `ureq`;
  - zero allocations per frame in the render path, the core and the replica (ADR 0036). egui may allocate but must not grow; the new overlays (sensor badge) and the kiosk machine are checked in `alloc_orbit` (lights on, one sensor badge visible, kiosk active);
  - render on demand, idle = 0 frames. The kiosk timers schedule exactly one frame at each transition (home, dim, off) through `next_wake_ms`; dimming is one frame, never an animation loop;
  - Pi limits, u16 indices, textures ≤ 2048 / window targets ≤ 4096;
  - the pre-commit trio exactly like CI (`cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-targets`) and Conventional Commits; every task that touches `ui`, `render`, `protocol` or `web` runs `cargo check -p floorlight-web --target wasm32-unknown-unknown`.
- `PROTOCOL_VERSION` stays 1 (no release yet); new messages are appended at the end of `ClientMsg`/`ServerMsg`. From `1.0.0` on, the protocol is frozen and changes need a version bump (written into `docs/architecture.md` in P6.5.2).
- House schema stays 1. `config.toml` keeps unknown keys (`DeviceConfig` is a table); new keys are added with defaults.
- Secrets: never in logs (`Secret`/`Token` Debug stay redacted), never in a bundle without the explicit tick and warning, never sent to a client. Credentials files 0600 (`write_private`).
- Every new user-facing string is a Fluent key in both `crates/ui/i18n/{de,en}/main.ftl` (231 keys each today; parity test `de_and_en_have_same_keys` exists).
- Fixed values:

  | Constant | Value | Where |
  |---|---|---|
  | kiosk idle → home | 120 s | `ui::kiosk` |
  | kiosk idle → dim | 300 s, level 0.20 | `ui::kiosk` |
  | cursor hide (kiosk) | 3 s without mouse movement | `app::shell` |
  | backlight | `/sys/class/backlight/*/brightness` (first writable, `max_brightness` scales) | `app::backlight` |
  | daily backups | 14 days | `house::io` |
  | backup cap | 50 MiB per backups dir | `house::io` |
  | rolling backups | 20 per house (unchanged) | `house::io::BACKUP_KEEP` |
  | bundle format | `format = 1` (integer major); refuse `> 1` | `app::bundle` |
  | bundle size cap | 64 MiB per entry, 256 MiB total (as `import.rs`) | `app::bundle` |
  | HA client id | `https://github.com/TexhFexLabs/floorlight` (redirect URI the same) | `ha::login` |
  | token refresh margin | 120 s before `expires_in` | `app::ha_auth` |
  | sensor badge priority | 25 (above climate badges 20, below media cards) | `ui::overlay::sensor` |
  | QR | ECC level M, quiet zone 4 modules, ≥ 4 px per module | `ui::qr` |

## Review focus

1. **A sensor object outside every room, or in a room that also has an explicit binding, or two temperature sensors in one room.** Expected: outside → its own badge only, no room climate; explicit binding wins; two candidates → the lower object id wins and the other still shows its own badge. → tests `explicit_room_climate_wins`, `sensor_outside_rooms_has_no_room` and `two_sensors_first_id_wins` in Task 5.F.3.
2. **A slider drag that starts on egui and ends over the 3D view, a touch that starts on a panel, and the panel opening in the same frame as the press.** Expected: the whole press belongs to egui, the camera never moves; a press in the free 3D area still orbits. → tests in Task 5.F.4 for mouse and touch.
3. **A bundle from a newer app, a bundle with `../` paths, a bundle with credentials imported over plain HTTP, a 300 MB file.** Expected: refused with a clear error (format), refused (zip slip), credentials dropped with a warning (`credentials_allowed` false), refused before reading (size). → tests in Task 6.1.2.
4. **The refresh token is revoked while the app runs, HA is unreachable at refresh time, the clock jumps.** Expected: revoked → `AuthFailed` and login form, never a refresh loop; unreachable → retry with the WS backoff, the old token stays; clock jump → refresh decided by monotonic time since the token was issued. → tests in Task 6.2.1.
5. **Kiosk: a touch while the screen is off, HA traffic while dimmed, the night window across midnight.** Expected: the first touch only wakes (it never toggles a lamp), live updates do not undim and do not draw while off, `22:00-06:00` covers 23:30 and 05:59 but not 06:00. → tests in Task 6.3.2.

---

## File map (new and changed)

| Path | What |
|---|---|
| `crates/ui/src/app/shell.rs` | `build_ui` split, `ui_pass_for_test`, free rect after the panel, chrome slots, settings button, kiosk machine wiring, OSK injection |
| `crates/ui/src/chrome.rs` | `Slot`, `Chrome` (screen furniture placement) |
| `crates/ui/src/climate.rs` | `effective_climate`, `RoomClimateView`, `classify` |
| `crates/ui/src/overlay/sensor.rs` | `SensorBadge` |
| `crates/ui/src/devices/generic.rs` | sensor panel section with sparkline |
| `crates/ui/src/lists.rs` | object list and entity list side panels (P5.F.5 minimal, P6.6.2 full) |
| `crates/ui/src/panels/settings.rs` (+ `settings/*.rs` tabs) | the settings window |
| `crates/ui/src/kiosk.rs`, `crates/ui/src/osk.rs` | idle machine, on-screen keyboard |
| `crates/ui/src/style.rs` | design tokens and shared widgets |
| `crates/ui/src/qr.rs` | QR painter |
| `crates/protocol/src/msg.rs` | `HubInfo`, `HubLink`, bundle, backup, login, theme import messages |
| `crates/ha/src/login.rs` | sans-io login flow and token types |
| `crates/house/src/io.rs` | daily backups, cap, `list_backups`, `restore_backup` |
| `crates/app/src/{config.rs, bundle.rs, ha_auth.rs, backlight.rs, secret_store.rs, io_thread.rs, shell.rs, main.rs, args.rs}` | device settings, export, login/refresh, kiosk power, keyring |
| `crates/hub/src/{fanout.rs, roles.rs}` | new admin requests, `HubInfo` |
| `crates/testkit/src/mock_ha.rs` | HTTP bodies, `/auth/login_flow`, `/auth/token`, users, MFA, revocation |
| `crates/web/src/host.rs` | file pick/save, device settings, OSK opt-in |
| `xtask/src/i18n.rs`, `.github/workflows/ci.yml` | i18n lint |
| `docs/guide/*.md`, `docs/architecture.md`, `README.md`, `packaging/systemd/floorlight-kiosk.service` | docs |
| `docs/perf/v1.md` | V1 budget report |
| `docs/decisions/0031-…md` | addenda 16 (`keyring`), 17 (`qrcodegen`) |

---

## WP5.F Owner feedback after phase 5 · branch `wp/5.F-feedback`

Each task starts by reproducing the report in a failing test; the root cause found while planning is stated, the executor confirms it first.

### Task 5.F.0: Headless UI pass (enabler, part of P5.F.1)

**Files:** Modify `crates/ui/src/app/shell.rs`; Test `crates/ui/tests/ui_layout.rs` (new, shares the `FakeHost`/`headless_shell` shape of `tests/dashboard.rs`; move both into `crates/ui/tests/common/mod.rs`).

**Interfaces:**
- Produces:
  ```rust
  // shell.rs
  struct UiInfo { rss: Option<u64>, gpu_bytes: u64, background: [f32; 4], unix_ms: u64 }
  fn build_ui(ctx: &egui::Context, raw: egui::RawInput, ui: &mut UiState, frame: EguiFrame<'_>, info: UiInfo, host: &mut dyn Host)
      -> (egui::FullOutput, Option<PanelOutput>);
  impl Shell {
      #[doc(hidden)] pub fn ui_pass_for_test(&mut self, now_ms: u64, host: &mut dyn Host) -> egui::FullOutput;
      #[doc(hidden)] pub fn egui_ctx(&self) -> &egui::Context;
  }
  ```
- [ ] **Step 1:** test `ui_pass_runs_without_gpu`: headless shell at 800×480, `ui_pass_for_test` returns non-empty `shapes`; `egui_ctx().memory(|m| m.area_rect(..))` finds `"views-menu"`.
- [ ] **Step 2:** run → FAIL (fn missing).
- [ ] **Step 3:** move the `ctx.run_ui` closure of `draw_egui` into `build_ui`; `draw_egui` calls it then tessellates. `ui_pass_for_test` builds `EguiFrame` exactly like `redraw` does (extract `fn egui_frame(&mut self, now_ms) -> EguiFrame<'_>` so both share it) and sets `screen_rect` in the raw input from `window_size`.
- [ ] **Step 4:** run `cargo test -p floorlight-ui` → PASS; all existing tests unchanged.

### Task 5.F.1: HUD and overlays keep separate screen areas (P5.F.1)

Root cause: `DebugHud::show` (`hud.rs:81`), `heat::legend` (`heat.rs:170`) and `floor_switcher` (`editor/floors.rs:23`) all anchor at `LEFT_BOTTOM (8, −8)`; `viewer-import` and `views-menu` share `LEFT_TOP`. The "room temperatures shown nowhere" half is Task 5.F.3's root cause (no room has a `climate`), fixed there.

**Files:** Create `crates/ui/src/chrome.rs`; Modify `hud.rs`, `heat.rs`, `editor/floors.rs`, `app/shell.rs` (`wall_toggle`, `views_menu`, viewer import, `touch_ui::edit_button`), `dashboard/mod.rs` (tab bar); Test `crates/ui/tests/ui_layout.rs`.

**Interfaces:**
- Produces:
  ```rust
  // chrome.rs
  #[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
  pub enum Slot { TopLeft, TopCenter, TopRight, BottomLeft, BottomRight }
  pub struct Chrome { /* per slot: next free offset, reset every frame */ }
  impl Chrome {
      pub fn begin(&mut self, screen: egui::Rect);
      /// Shows `add` in an `egui::Area` stacked into `slot` (in call order, 8 px gap, 8 px margin) and returns its rect.
      pub fn show<R>(&mut self, ctx: &egui::Context, slot: Slot, id: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> (R, egui::Rect);
  }
  ```
  Stacking: `BottomLeft` grows upward, top slots downward; the area's previous-frame size (from `ctx.memory`) decides the offset, so the first frame may overlap for one frame only (acceptable: the area size is known from frame 2 on; the test runs two passes).
  Order per slot: TopLeft = views menu, import; TopRight = wall toggle, view menus; BottomLeft = floor switcher, heat legend, debug HUD; BottomRight = touch-edit button; TopCenter = page tabs, notices.
- [ ] **Step 1:** tests in `ui_layout.rs`, each at 800×480 and 1920×1080, after two `ui_pass_for_test` calls:
  - `hud_legend_and_floor_switcher_do_not_overlap`: heatmap on (prefs), HUD visible (F3), two floors → the three area rects are pairwise disjoint and inside the screen.
  - `top_left_menus_do_not_overlap`: views menu and import button disjoint.
  - `chrome_stays_clear_of_the_detail_panel`: panel open (side layout at 1920, bottom sheet at 800) → no chrome rect intersects the panel rect.
- [ ] **Step 2:** run → FAIL (same anchors overlap).
- [ ] **Step 3:** implement `Chrome`; `UiState` gets `chrome: Chrome`; every listed element is shown through it. `Chrome::begin` takes the rect left free after the detail panel (panels are drawn first, see Task 5.F.4), so chrome never sits under the panel.
- [ ] **Step 4:** run → PASS. Also `climate_badges_appear_for_bound_rooms`: a house whose room has `climate.temperature` → an overlay area for that room's badge is drawn (guards the badge path).
- [ ] **Step 5:** pre-commit trio, wasm check, commit `fix(ui): stack screen chrome in named slots so the HUD never covers the legend` and push.

### Task 5.F.2: Sensor objects show their value (P5.F.2)

Root cause: overlays exist for rooms, stations, media and servers only (`OverlaySet::from_house_with_dashboards`, `overlay/mod.rs:190`); a `Sensor(Climate|Generic)` object falls back to the `generic` device kind, whose panel prints the state text.

**Files:** Create `crates/ui/src/overlay/sensor.rs`; Modify `overlay/mod.rs`, `overlay/format.rs` (status colour), `devices/generic.rs` (sensor section), `app/shell.rs` (one `GetHistory` when a sensor panel opens), `crates/app/src/history_host.rs` (`series_for` adds sensor objects); Test `crates/ui/tests/sensor.rs`, `crates/app/src/history_host.rs` tests.

**Interfaces:**
- Consumes: `OverlayWidget`, `format::{numeric, format_value, ValueKind}`, `Replica::history()`, `dashboard::chart::draw_detail_chart`.
- Produces:
  ```rust
  // overlay/sensor.rs
  pub const SENSOR_BADGE_PRIORITY: u8 = 25;
  pub struct SensorBadge { pub anchor: Vec3, pub floor: usize, pub object: ObjectId, entity: [EntityRef; 1], kind: ValueKind }
  impl SensorBadge { pub fn new(anchor: Vec3, floor: usize, object: ObjectId, entity: EntityRef, kind: ValueKind) -> Self; }
  // overlay/format.rs
  pub enum Status { Normal, Warn, Alert, Unknown }
  pub fn status(kind: ValueKind, value: Option<f64>) -> Status; // CO₂ ≥ 1000 warn, ≥ 1400 alert; humidity < 30 or > 65 warn; temperature < 16 or > 28 warn; unavailable → Unknown
  pub fn kind_of(state: &EntityState) -> ValueKind; // device_class, then unit
  ```
  The badge anchor is the object top + `MEDIA_CARD_LIFT_M`; the badge is one line: value + unit, a 6 px status dot; click sets `open_panel = Some(object)`. `kind` is decided at build time from the entity id's state if present, else `Generic`, and re-decided on `OverlaySet` rebuild.
- [ ] **Step 1:** tests (`tests/sensor.rs`): `sensor_object_gets_a_badge` (house with `Sensor(Climate)` bound to `sensor.office_temperature` with `unit_of_measurement: °C`, `device_class: temperature` → `OverlaySet` has one `SensorBadge`; `ui_pass_for_test` draws an area whose text contains `21.5 °C` for state `21.5`), `unbound_sensor_has_no_badge`, `status_thresholds` (pure: CO₂ 999 Normal, 1000 Warn, 1400 Alert; humidity 29 Warn; `unavailable` Unknown), `badge_click_opens_the_panel` (press+release on the badge rect → `ui.panel` is that object), `sensor_panel_requests_history_once` (opening the panel sends exactly one `ClientMsg::GetHistory { entities: [sensor] }`; reopening after close sends one more), `sensor_panel_shows_value_and_chart` (panel contains the big value text and a chart rect ≥ 200 px wide).
- [ ] **Step 2:** history host test `series_for_includes_sensor_objects`: a sensor object bound to `sensor.x` → `series_for` contains it; a `binary_sensor` contact object does not.
- [ ] **Step 3:** run → FAIL.
- [ ] **Step 4:** implement. The generic kind's panel, for domain `sensor` with a numeric state: value in `RichText::heading` size, unit, last-changed relative time, then `draw_detail_chart(ui, id, replica.history(), None, None, accent, lang, i18n.t("sensor-no-history"))`. New keys `sensor-no-history`, `sensor-updated` (DE/EN).
- [ ] **Step 5:** `alloc_orbit` gets one sensor object in view; run it (badge drawing must not grow allocations after warm-up).
- [ ] **Step 6:** run → PASS; pre-commit trio, wasm check; commit `feat(ui): value badge and 24 h chart for sensor objects`, push.

### Task 5.F.3: Heatmap and room badges from sensor objects (P5.F.3)

Root cause: `HeatState::configure` (`heat.rs:44`) and the climate badges read only `Room.climate`; the owner's rooms have none, so every heatmap value finds no room and nothing is drawn, with no hint.

**Files:** Create `crates/ui/src/climate.rs`; Modify `heat.rs`, `overlay/mod.rs`, `overlay/climate.rs`, `crates/app/src/history_host.rs`; Test `crates/ui/tests/climate.rs` (exists: extend), `heat.rs` tests.

**Interfaces:**
- Consumes: `floorlight_house::rooms::room_at`, `format::kind_of`.
- Produces:
  ```rust
  // climate.rs
  pub struct RoomClimateView { pub floor: usize, pub room: usize, pub temperature: Option<EntityRef>, pub humidity: Option<EntityRef>, pub co2: Option<EntityRef>, pub values: Vec<EntityRef> }
  pub fn effective_climate(house: &House, replica: &Replica) -> Vec<RoomClimateView>; // D1, sorted by (floor, room)
  pub fn heat_source_count(views: &[RoomClimateView], value: HeatValue) -> usize;
  // heat.rs
  pub fn legend(ctx, i18n, value, sources: usize) // sources == 0 → hint text instead of the scale
  ```
  `ClimateBadge::new` takes a `RoomClimateView` instead of `&RoomClimate`. `HeatState::configure` iterates `effective_climate`. Because `kind_of` needs the replica, `OverlaySet` and the heat field are rebuilt when the replica's snapshot first arrives (`AppState` already knows "snapshot applied"; hook the existing `heat_stale` and overlay rebuild flag to it) and when an entity's `device_class`/unit attribute changes (rare; checked in `apply_changes` on the bound set only).
- [ ] **Step 1:** tests: `explicit_room_climate_wins`, `sensor_inside_room_counts` (sensor object at a point inside room `office` → view for office with that temperature), `sensor_outside_rooms_has_no_room`, `two_sensors_first_id_wins`, `humidity_by_unit_without_device_class` (`%` + entity id containing `humidity` is not required: unit `%` alone with device_class `humidity` missing → humidity only if the entity's state is 0–100; otherwise Generic), `heatmap_fills_from_sensor_objects` (configure with Temperature → `HeatField` has a value for the office cell), `heat_menu_explains_missing_sources` (no sources → legend area contains `heat-no-sources` text in EN and DE: "No room has a temperature sensor. Place a sensor object in a room or bind one in the room's settings." / "Kein Raum hat einen Temperatursensor. Stelle ein Sensor-Objekt in einen Raum oder binde einen in den Raumeinstellungen.").
- [ ] **Step 2:** run → FAIL.
- [ ] **Step 3:** implement; `history_host::series_for` keeps explicit room climate first, then sensor objects (Task 5.F.2) — no replica there, so classification is not needed for history.
- [ ] **Step 4:** run → PASS; mock-HA test in `crates/app/tests/` (`heatmap_with_mock_ha`, existing harness): the example house with a sensor object inside a room and the mock serving `sensor.office_temperature` → the UI's heat field has that room set after the snapshot.
- [ ] **Step 5:** pre-commit trio, wasm check; commit `fix(ui): rooms take their climate from sensor objects inside them`, push.

### Task 5.F.4: Slider drags never reach the camera (P5.F.4)

Root cause: `ui.egui_free_rect` is set at `shell.rs:1995`, before the detail panel (`egui::Panel::right/bottom("detail-panel")`, `shell.rs:2175`) is added; a press on the panel is on a `Background` layer inside that stale free rect, so `over_egui` says "3D view" and the drag orbits.

**Files:** Modify `crates/ui/src/app/shell.rs`; Test `crates/ui/tests/ui_layout.rs`, `shell.rs` unit tests.
- [ ] **Step 1:** tests: `slider_drag_on_the_panel_does_not_orbit` (panel open for a dimmable light, two passes, then mouse press at the slider's rect centre, 10 moves of 30 px, release; camera yaw/pitch unchanged), the same with touch (`touch_drag_on_the_panel_does_not_orbit`, ids from `WindowEvent::Touch` path via `pointer_to_egui` + `pointer`), `drag_from_panel_into_scene_stays_with_egui` (move ends far outside the panel; camera unchanged), `drag_in_free_scene_still_orbits` (control).
- [ ] **Step 2:** run → FAIL (camera moved).
- [ ] **Step 3:** draw the detail panel and the station panel **first** in `build_ui` (right after overlays and the banner, before `Chrome::begin` and the editor/viewer chrome), then set `ui.egui_free_rect = Some(root.available_rect_before_wrap())` once after every panel (`Panel::*`) and before any `Area`/`Window`. Editor bar panels move before that point too. Keep `over_egui` unchanged.
- [ ] **Step 4:** run → PASS; the web host uses the same `input::window_event`, so no web change; add a `crates/web` test only if `host.rs` routes touch separately (it does not today).
- [ ] **Step 5:** pre-commit trio, wasm check; commit `fix(ui): panel input never reaches the camera`, push.

### Task 5.F.5: Side lists are never empty (P5.F.5)

Root causes found while planning (the executor reproduces each in a test first and names the one the owner hit in the commit message):
1. **Entity lists never arrive for non-admins.** Every entity list (picker, station form, dashboard setup) reads `AppState::entities()` (`state.rs:429`), `None` until an `EntityList` answers a `ListEntities`. The hub drops `ListEntities` from non-admin sessions without a reply (`hub/src/roles.rs:18`, `fanout.rs:495–503`), so the picker shows "loading" forever.
2. **The registry fallback has no devices.** When HA's entity/device registry fails, `Core::on_entity_list` falls back to `ListSource::States` with `device: None` (`core/src/core.rs:204–220`; the web demo always does). `group_devices` (`dashboard/setup.rs:268`) and `station_devices` (`picker.rs:182`) then return nothing: the device combos are empty with no hint.
3. **Nothing lists the house's objects.** The left editor window (`show_library`, `gizmo.rs:287`) lists object *kinds*; no list of placed objects exists.
4. The detail panel renders blank when its entity is unknown to the replica (`target = None`).

**Files:** Create `crates/ui/src/lists.rs`; Modify `crates/hub/src/{roles.rs, fanout.rs}` (refused admin-only requests get `ServerMsg::Refused { what: Box<str> }`, appended), `crates/core/src/replica.rs` + `ui/src/app/state.rs` (store the refusal), `ui/src/editor/picker.rs`, `ui/src/dashboard/setup.rs`, `ui/src/panel.rs`, `ui/src/app/shell.rs`; Test `crates/ui/tests/lists.rs`, hub fanout tests, `crates/ui/tests/picker.rs`.

**Interfaces:**
- Produces:
  ```rust
  // protocol (appended)
  ServerMsg::Refused { what: Box<str> }   // "list-entities", "hub-settings", … (the request's stable name)
  // ui::lists (P6.6.2 extends it)
  pub struct ObjectList { pub open: bool, filter: String }
  pub enum ListAction { Focus(ObjectId) }
  pub struct ObjectRow<'a> { pub id: &'a ObjectId, pub name: Cow<'a, str>, pub floor: usize, pub room: Option<&'a str>, pub state: Option<&'a str> }
  pub fn object_rows<'a>(house: &'a House, replica: &'a Replica, filter: &str) -> Vec<ObjectRow<'a>>; // name = entity friendly name, else kind label + id; case-insensitive over name, room, entity id
  impl ObjectList { pub fn show(&mut self, ui: &mut egui::Ui, i18n: &I18n, house: &House, replica: &Replica) -> Option<ListAction>; } // inside egui::Panel::left("object-list")
  // ui::app::state
  pub fn focus_object(&mut self, id: &ObjectId) -> bool; // camera.animate_to a pose framing the object's bounds (same distance rule as room focus, P2.3.3)
  ```
  A "☰" chrome button (TopLeft, first) toggles the object list in the viewer; selecting a row focuses the object and opens its detail panel. The picker and device combos show: `list-admin-only` when refused, `list-loading` with a "retry" button after 5 s, `list-no-devices` ("HA did not send its device registry; choose entities directly") and fall back to listing entities when no device exists. The blank detail panel shows `panel-entity-missing` with the entity id.
- [ ] **Step 1:** tests: `non_admin_list_entities_is_refused` (hub: a viewer session sends `ListEntities` → gets `Refused { what: "list-entities" }`), `picker_shows_admin_only_hint`, `device_combo_falls_back_to_entities`, `unknown_entity_panel_is_not_blank`, `object_list_shows_every_object` (example house → rows = object count), `object_list_filters_case_insensitively`, `selecting_a_row_focuses_and_opens` (camera target moves toward the object, `ui.panel` set), `empty_house_shows_hint`.
- [ ] **Step 2:** run → FAIL. **Step 3:** implement; keys `list-objects`, `list-filter`, `list-empty`, `list-admin-only`, `list-loading`, `list-retry`, `list-no-devices`, `panel-entity-missing` (DE/EN).
- [ ] **Step 4:** run → PASS; pre-commit trio, wasm check; commit `fix(ui): object list, refused entity lists and no blank side panels`, push.
- [ ] **Step 5:** WP end: README ☑ P5.F.1–5, CHANGELOG `### Fixed`, PR "WP5.F: owner feedback after phase 5" with root causes and before/after; the owner looks at it in the next test round (listed under "what to look at", no new checkpoint).

---

## WP6.1 Settings, bundle, backups · branch `wp/6.1-settings`

### Task 6.1.1: Settings UI (P6.1.1) · 👤

**Files:** Create `crates/ui/src/panels/settings/{mod.rs, device.rs, ha.rs, hub.rs, devices.rs, backups.rs, bundle.rs}` (backups/bundle tabs are filled by 6.1.2/6.1.3; here they are placeholders hidden until then); Modify `crates/ui/src/app/{host.rs, shell.rs, state.rs}`, `crates/ui/src/panels/{hub_settings.rs, devices.rs, pairing.rs, mod.rs}`, `crates/protocol/src/msg.rs`, `crates/core/src/replica.rs`, `crates/hub/src/fanout.rs`, `crates/app/src/{config.rs, main.rs, shell.rs, hub_client.rs, io_thread.rs, themes.rs}`, `crates/web/src/host.rs`; Test `crates/ui/tests/settings.rs`, `crates/app/src/config.rs` tests, `crates/hub` fanout tests.

**Interfaces:**
- Produces:
  ```rust
  // ui::app::host
  #[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum ProcessRole { Standalone, Hub, HubApp, Client, Web }
  #[derive(Clone, Debug, PartialEq)] pub struct ProcessInfo { pub role: ProcessRole, pub hub: Option<String>, pub version: &'static str, pub restart_supported: bool }
  #[derive(Clone, Debug, PartialEq)] pub struct DeviceSettings {
      pub prefs: DevicePrefs,                 // markers, label distance, heatmap, quality (unchanged)
      pub language: Option<Lang>,             // None = system locale
      pub kiosk: KioskSettings,               // P6.3.2 reads it
      pub default_view: Option<String>,       // a saved view name; None = the house's home view
      pub startup_role: ProcessRole, pub startup_hub: Option<String>, // D3, native only
      pub osk: OskMode,                       // P6.3.1: Auto | Always | Never
  }
  pub struct KioskSettings { pub idle_home_s: u32, pub dim_s: u32, pub dim_level: f32, pub night: Option<(u16, u16)> } // minutes after midnight
  impl DeviceSettings { pub fn validate(&self) -> Result<(), SettingsError>; } // dim_s > idle_home_s, level 0.05–1.0, hub "host:port" via the same rule as args::parse_target (moved to ui as pure fn), night start != end
  pub enum SettingsError { DimBeforeHome, DimLevel, HubAddress, NightWindow }
  trait Host { fn process_info(&self) -> ProcessInfo; fn device_settings(&mut self) -> DeviceSettings; fn set_device_settings(&mut self, s: &DeviceSettings) -> Result<(), String>; fn restart(&mut self) {} }
  // ui::panels::settings
  pub enum Tab { Device, HomeAssistant, Hub, Devices, Backups, Bundle }
  pub enum SettingsAction { Device(DeviceSettings), Hub(HubSettingsAction), Devices(DevicesAction), ImportTheme, Restart, /* 6.1.2/6.1.3/6.2.1 add variants */ }
  pub struct SettingsPanel { pub open: bool, tab: Tab, draft: Option<DeviceSettings>, error: Option<SettingsError>, hub: HubSettingsPanel, devices: DevicesPanel }
  impl SettingsPanel { pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n, v: SettingsView<'_>) -> Option<SettingsAction>; }
  pub struct SettingsView<'a> { pub info: &'a ProcessInfo, pub device: &'a DeviceSettings, pub admin: bool, pub hub_settings: Option<&'a HubSettings>, pub hub_status: HubStatus, pub themes: &'a [ThemeEntry], pub devices: Option<&'a [DeviceInfo]>, pub pair_code: Option<&'a PairCode>, pub unix_ms: u64 }
  pub enum HubStatus { NotAClient, Reachable { version: Box<str>, same_version: bool }, Unreachable(ConnectionState) }
  // protocol (appended)
  ServerMsg::HubInfo { version: Box<str> }; ServerMsg::HubLink(ConnectionState);
  ClientMsg::ImportTheme { file_name: Box<str>, text: Box<str> }; ServerMsg::ThemeImported { ok: bool, error: Option<Box<str>> };
  HubSettings { …, #[serde(default)] pub house: Option<Box<str>>, #[serde(default)] pub houses: Vec<Box<str>> /* read-only list of houses_dir/*.ron */ }
  // core::replica
  pub fn hub_info(&self) -> Option<&str>; pub fn hub_link(&self) -> Option<ConnectionState>;
  // app::config
  impl DeviceConfig { pub fn device_settings(&self) -> DeviceSettings; pub fn set_device_settings(&mut self, s: &DeviceSettings); }
  ```
- Rules: the settings window replaces the editor bar's "Settings" and "Devices" buttons (they now open it on the matching tab) and gets a ⚙ chrome button (TopRight, first) in the viewer. Non-admins see *This device* only (plus a read-only *Hub* status block). *This device* shows: role (`ProcessRole` text) and for clients the hub address, status dot (`HubStatus`) and "hub runs version X, this app Y" when they differ; language (System/Deutsch/English, applied live by rebuilding `I18n`); quality; markers; room-label distance; default view; startup role and hub (native, D3); kiosk values (enabled when `--kiosk`/`--touch-editor` or always editable, used only in kiosk); OSK mode; touch PIN (existing setup). *Home Assistant*: URL + token (existing) and, from 6.2.1, login. *Hub*: theme mode/dark/light pickers + "Import theme…" (file pick via `Host::pick_file(FilePurpose::Theme)`; core host validates with `themes::parse_theme`, writes `<config>/themes/<slug>.toml` with `write_private`-style atomic write, reloads the library, answers `ThemeImported`), active house picker, port, web, a "Dashboards and thresholds…" button opening the existing dashboard setup. *Devices*: existing list/revoke/issue-code.
- File pick/save for all of phase 6: `Host::pick_file(&mut self, purpose: FilePurpose)`, `Host::take_file(&mut self) -> Option<PickedFile { purpose, name: String, bytes: Vec<u8> }>`, `Host::save_file(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), String>`; `FilePurpose { Theme, Bundle, House }`. Native: `rfd` behind `file-dialog`, the kiosk `FileBrowser` otherwise (as `pick_import`); web: a hidden `<input type=file>` + `FileReader`, save via `Blob` + `a[download]` (`web-sys` features `HtmlInputElement`, `FileList`, `File`, `FileReader`, `Blob`, `Url`, `HtmlAnchorElement` — add only the missing ones to the existing `web-sys` dependency; no new crate). The existing SH3D `pick_import` stays and is routed through `FilePurpose::House` later only if trivial; otherwise untouched.
- [ ] **Step 1:** tests:
  - `config.rs`: `device_settings_round_trip` (all fields written to `[viewer]`, `[device]`, `[kiosk]`, `[language]` tables and read back; unknown keys kept), `invalid_settings_are_not_written` (`set_device_settings` path in the native host returns `Err` and the file is byte-identical), `write_atomic_fsyncs` (the temp file is gone and the target mode is 0600).
  - `DeviceSettings::validate` table test for every `SettingsError`.
  - `tests/settings.rs` (headless): `viewer_gear_opens_settings`, `non_admin_sees_only_this_device`, `client_shows_hub_status_and_version_mismatch` (replica gets `HubInfo { version: "0.9.0" }` → text contains both versions), `language_switch_applies_next_frame` (choose Deutsch → next pass labels are German), `invalid_dim_shows_error_and_does_not_call_host`.
  - hub `fanout` test: a new session receives `Welcome` then `HubInfo { version: CARGO_PKG_VERSION }`; `ImportTheme` from a non-admin is refused like other admin requests.
  - app test `import_theme_writes_and_reloads` (valid file → `themes/<slug>.toml` exists and `ServerMsg::Theme` lists it; bad hex → `ThemeImported { ok: false, error }` naming the key; > 64 KiB refused; a built-in name → refused).
  - hub client test: hub link states arrive as `ServerMsg::HubLink`, HA states as `ConnectionState`.
- [ ] **Step 2:** run → FAIL.
- [ ] **Step 3:** implement protocol + replica + hub (`HubInfo` after `Welcome`; `AdminRequest::ImportTheme`), app config + host methods (native `Shell` host and web host: web returns `ProcessRole::Web`, stores `DeviceSettings` in `localStorage` through the existing prefs key, startup role read-only), then the UI. The existing `HubSettingsPanel`/`DevicesPanel` keep their logic and lose their `Window` (they render into a `&mut egui::Ui` tab).
- [ ] **Step 4:** native restart (D3): `Host::restart` re-execs `std::env::current_exe()` with the original args minus `--role/--connect` (config now holds them) after saving; only when `restart_supported` (not in bench, not in tests).
- [ ] **Step 5:** run all → PASS; pre-commit trio, wasm check; screenshots of every tab at 800×480 and 1920×1080 in both themes via the snapshot harness (`crates/app/tests/` offscreen UI snapshot if present; otherwise taken manually on the Mac and attached to the PR).
- [ ] **Step 6:** commit `feat(ui): settings window for device and hub settings`, push; README checkpoint row "P6.1.1: settings usability on the Mac and the iPhone; role/hub status as a client; language switch; theme import".

### Task 6.1.2: `.floorlight` bundle export and import (P6.1.2)

**Files:** Create `crates/app/src/bundle.rs` (export + diff; the reader moves here from `import.rs`, which keeps `import_cli` calling it); Modify `import.rs`, `io_thread.rs`, `protocol/src/msg.rs`, `hub/src/{fanout.rs, roles.rs}`, `ui/src/panels/settings/bundle.rs`; Test `crates/app/src/bundle.rs` tests, `crates/app/tests/bundle_cli.rs`.

**Interfaces:**
- Produces:
  ```rust
  // app::bundle
  pub const BUNDLE_FORMAT: u32 = 1;
  pub struct Manifest { pub format: u32, pub app_version: String, pub created: String /* RFC 3339 UTC, by hand from unix s */ }
  pub fn export(to: &ImportTargets<'_>, with_secrets: bool, unix_s: u64) -> Result<Vec<u8>, String>; // manifest.toml, config.toml, hub.toml, houses/*.ron, themes/*.toml, credentials.toml (only with_secrets), deflate
  pub fn read(bytes: &[u8]) -> Result<Bundle, BundleError>;                 // validates manifest, sizes, paths
  pub fn diff(b: &Bundle, to: &ImportTargets<'_>) -> BundleDiff;
  pub fn apply(b: &Bundle, with_secrets: bool, to: &ImportTargets<'_>, unix_s: u64) -> Result<Vec<String>, String>; // backs up config.toml/hub.toml first (existing `.bak-<unix_s>`), houses as new files (existing rule), themes kept if present
  pub enum BundleError { NotZip, NoManifest, NewerFormat(u32), PathEscape(String), TooLarge(String), Invalid(String) }
  // protocol (appended)
  pub struct BundleDiff { pub houses_new: Vec<Box<str>>, pub themes_new: Vec<Box<str>>, pub themes_kept: Vec<Box<str>>, pub config_changes: Vec<Box<str>> /* "theme: a → b" per key */, pub has_credentials: bool, pub app_version: Box<str> }
  ClientMsg::ExportBundle { with_secrets: bool }; ClientMsg::ImportBundle { bytes: Vec<u8>, with_secrets: bool, apply: bool };
  ServerMsg::Bundle { name: Box<str>, bytes: Vec<u8> }; ServerMsg::BundlePreview(BundleDiff); ServerMsg::BundleApplied { ok: bool, notes: Vec<Box<str>> };
  ```
  `hub.toml` is part of the bundle (the hub's half of `config.toml` since P3.1.5; the plan's "`config.toml`" means both files). Secrets over the wire only when the session's `Transport::credentials_allowed()`; otherwise `with_secrets` is forced false and the UI shows `bundle-secrets-insecure`. The bundle tab: "Export…" with the "include credentials" tick and the warning text, "Import…" → preview (diff lists) → "Apply" / "Cancel".
- [ ] **Step 1:** tests: `round_trip_is_lossless` (export a temp setup with two houses, a user theme, config, hub.toml, credentials → read → apply into an empty root → every file byte-identical, credentials only with the tick), `export_without_secrets_has_no_credentials`, `newer_format_is_refused` (`format = 2` → `NewerFormat(2)`), `zip_slip_is_refused`, `oversized_entry_is_refused`, `diff_lists_new_houses_and_config_changes`, `cli_import_matches_in_app_apply` (`floorlight import <file>` via `crates/app/tests/bundle_cli.rs` spawning the binary with `FLOORLIGHT_ROOT`-style temp paths as the existing CLI tests do).
- [ ] **Step 2:** run → FAIL. **Step 3:** implement. **Step 4:** run → PASS.
- [ ] **Step 5:** pre-commit trio, wasm check; commit `feat(app): export and import .floorlight bundles in the app`, push.

### Task 6.1.3: Backup rotation and restore (P6.1.3)

**Files:** Modify `crates/house/src/io.rs`, `crates/app/src/{house_host.rs, io_thread.rs}`, `protocol/src/msg.rs`, `hub/src/fanout.rs`, `ui/src/panels/settings/backups.rs`; Test `crates/house/src/io.rs` tests, `crates/app/src/house_host.rs` tests.

**Interfaces:**
- Produces:
  ```rust
  // house::io
  pub const DAILY_KEEP_DAYS: u64 = 14; pub const BACKUP_CAP_BYTES: u64 = 50 << 20;
  pub fn save_with_backup(path: &Path, h: &House, backups: &Path, keep: usize, now_unix_s: u64) -> Result<Option<PathBuf>, HouseError>; // + daily copy if none for today (UTC), + prune dailies > 14 days, + cap
  pub fn enforce_cap(backups: &Path, cap: u64) -> Result<u64, HouseError>; // returns bytes removed; oldest first by the timestamp in the name; never the newest file of a stem
  pub fn list_backups(path: &Path, backups: &Path) -> Result<Vec<BackupEntry>, HouseError>; // newest first
  pub fn restore_backup(path: &Path, backups: &Path, name: &str, now_unix_s: u64) -> Result<House, HouseError>; // backs up the current file first; refuses names with '/' or not of this stem
  // protocol (appended)
  pub enum BackupKind { Rolling, Daily, Migration }
  pub struct BackupEntry { pub name: Box<str>, pub unix_s: u64, pub kind: BackupKind, pub bytes: u64 }
  ClientMsg::ListBackups; ClientMsg::RestoreBackup { name: Box<str> }; ServerMsg::Backups(Vec<BackupEntry>);
  ```
  Restore goes through `HouseHost` (new `pub fn restore(&mut self, name: &str) -> Result<u64 /* new rev */, String>`), which bumps the revision and broadcasts the house like a save; an open editor with unsaved edits gets the existing conflict path. The migration backup (`load_with_backup`) uses `.migrate-<unix_ms>`.
- [ ] **Step 1:** tests: `daily_backup_once_per_day` (two saves same UTC day → one daily; next day → second), `dailies_older_than_14_days_are_pruned`, `cap_removes_oldest_first_but_keeps_newest_per_house` (fill with 60 × 1 MiB files across two stems), `list_is_newest_first_with_kinds`, `restore_backs_up_current_first`, `restore_refuses_foreign_or_path_names`, `house_host_restore_bumps_rev`.
- [ ] **Step 2–4:** fail → implement → pass. The restore tab lists date (local time formatting by `i18n.lang()`), kind, size, a "Restore" button with a confirmation dialog.
- [ ] **Step 5:** pre-commit trio, wasm check; commit `feat(house): daily backups, size cap and restore from the app`, push.
- [ ] **Step 6:** WP end: README ☑, CHANGELOG, PR "WP6.1: settings, bundle, backups" with the 👤 checkpoint (P6.1.1 usability; how: `cargo run --release -p floorlight-app`, ⚙ top right; client: `--role client --connect server212:7420`; what feedback: missing settings, confusing labels, the status line) and the screenshots.

---

## WP6.2 Authentication · branch `wp/6.2-auth` (from `main` after WP6.1 merged, or stacked on it)

### Task 6.2.1: HA login flow (P6.2.1)

**Files:** Create `crates/ha/src/login.rs`, `crates/app/src/ha_auth.rs`; Modify `crates/ha/src/{lib.rs, client.rs}` (`HaClient::set_token`), `crates/app/src/{credentials.rs, io_thread.rs, main.rs}`, `crates/testkit/src/{mock_ha.rs, scenario.rs}`, `protocol/src/msg.rs`, `hub/src/{fanout.rs, roles.rs}`, `ui/src/panels/settings/ha.rs`; Test `crates/ha/src/login.rs` tests, `crates/app/tests/ha_login.rs`.

**Interfaces:**
- Produces:
  ```rust
  // ha::login (sans-io: builds requests, parses responses)
  pub const CLIENT_ID: &str = "https://github.com/TexhFexLabs/floorlight";
  pub struct HttpRequest { pub method: &'static str, pub path: String, pub content_type: &'static str, pub body: String }
  pub enum LoginStep { NeedMfa { module: Box<str> }, Code(Box<str>), Failed(LoginError) }
  pub enum LoginError { InvalidAuth, InvalidCode, Aborted, Unexpected(Box<str>), Http(u16) }
  pub struct Tokens { pub access: Token, pub refresh: Option<Token>, pub expires_in_s: u64 }
  pub fn start_flow() -> HttpRequest;                                     // POST /auth/login_flow {client_id, handler:["homeassistant",null], redirect_uri}
  pub fn parse_flow_id(status: u16, body: &str) -> Result<Box<str>, LoginError>;
  pub fn submit_credentials(flow_id: &str, user: &str, password: &str) -> HttpRequest; // POST /auth/login_flow/<id> {client_id, username, password}
  pub fn submit_mfa(flow_id: &str, code: &str) -> HttpRequest;            // {client_id, code}
  pub fn parse_step(status: u16, body: &str) -> LoginStep;                // create_entry → Code(result); form step_id "mfa" → NeedMfa; errors.base invalid_auth / invalid_code
  pub fn exchange_code(code: &str) -> HttpRequest;                        // POST /auth/token, x-www-form-urlencoded grant_type=authorization_code
  pub fn refresh(refresh_token: &Token) -> HttpRequest;                   // grant_type=refresh_token
  pub fn parse_tokens(status: u16, body: &str) -> Result<Tokens, LoginError>; // 400 {"error":"invalid_grant"} → Failed(InvalidAuth)
  pub fn refresh_due(issued_mono_ms: u64, expires_in_s: u64, now_mono_ms: u64) -> bool; // margin 120 s
  // app::ha_auth (blocking, ureq; runs on a worker thread, results to the I/O thread over a channel + IoWake)
  pub fn run_login(base: &str, user: &str, password: Secret, mfa: impl FnMut(&str) -> Option<Secret>) -> Result<Tokens, LoginError>;
  pub fn run_refresh(base: &str, refresh: &Token) -> Result<Tokens, LoginError>;
  // credentials.toml [home_assistant]: token (long-lived) | refresh_token + access_token + expires_unix_s; `load_credentials` returns
  pub enum HaSecret { LongLived(Token), Refreshable { refresh: Token, access: Option<Token> } }
  // protocol (appended)
  ClientMsg::HaLogin { url: Box<str>, username: Box<str>, password: Secret }; ClientMsg::HaLoginMfa { code: Secret }; ClientMsg::HaLoginCancel;
  ServerMsg::HaLoginState(HaLoginState); pub enum HaLoginState { NeedMfa, Done, Failed(Box<str> /* error code key */) }
  ```
  The MFA step is interactive across messages: `ha_auth::LoginSession` holds the flow id between `HaLogin` and `HaLoginMfa` on the worker (one login at a time per core host; a second is refused with `Failed("busy")`). Only admin sessions with `credentials_allowed` may log in (same rule as `SetHaCredentials`). On `Done` the I/O thread saves the tokens (0600), sets `ha_url`, and restarts the HA client with the access token. Refresh: the I/O thread checks `refresh_due` in its existing tick (no new timer thread), runs `run_refresh` on the worker, then `HaClient::set_token`; revoked → `ConnectionState::AuthFailed` (+ UI: banner text `conn-auth-expired` "Signed out of Home Assistant – sign in again in Settings") and stops refreshing; network error → retry at the WS backoff schedule.
  Mock HA (`testkit`): `serve_http` reads the body (`Content-Length`, ≤ 64 KiB), routes `POST /auth/login_flow`, `/auth/login_flow/<id>`, `/auth/token`; `Scenario.users: Vec<MockUser { username, password, mfa_code: Option<String> }>`, `Scenario.access_ttl_s` (default 1800); access tokens it issues are accepted by WS auth; `MockHaHandle::revoke_refresh_tokens()`, `token_requests() -> Vec<String /* grant_type */>`.
- [ ] **Step 1:** pure tests in `login.rs` with HA's real response bodies (copy the JSON shapes from the HA developer docs "Authentication API" into fixtures `crates/ha/tests/fixtures/login_*.json`): `flow_start_body`, `create_entry_gives_code`, `mfa_form_detected`, `invalid_auth_detected`, `token_response_parsed`, `invalid_grant_is_auth_error`, `refresh_due_uses_margin` (1680 s after issue with 1800 s life → due; 1679 s → not due).
- [ ] **Step 2:** mock tests `crates/app/tests/ha_login.rs`: `login_success_connects` (user/password → tokens saved 0600 → WS authenticates with the new access token), `login_with_mfa`, `wrong_password_reports_invalid_auth` (no file written), `expired_access_is_refreshed` (`access_ttl_s = 3`, margin scaled by a test constructor `refresh_margin_ms`, assert a `refresh_token` grant request and that the next WS connect uses the new token), `revoked_refresh_sets_auth_failed` (and no second refresh request within 10 s).
- [ ] **Step 3:** run → FAIL. **Step 4:** implement (testkit first, then `ha::login`, then `app`). **Step 5:** run → PASS.
- [ ] **Step 6:** UI: *Home Assistant* tab gets "Sign in with username and password" (URL, username, password fields; MFA code field when `NeedMfa`; errors via keys `ha-login-invalid-auth`, `ha-login-invalid-code`, `ha-login-busy`, `ha-login-insecure`), the token entry stays as "Use a long-lived token instead". Headless test `login_form_walks_through_mfa` with a fake replica feeding `HaLoginState`.
- [ ] **Step 7:** pre-commit trio, wasm check; ADR 0008 gets an addendum "implemented" note with the client id; commit `feat(ha): username/password login flow with MFA and token refresh`, push.

### Task 6.2.2: Optional keyring (P6.2.2)

**Files:** Create `crates/app/src/secret_store.rs`; Modify `crates/app/{Cargo.toml, src/credentials.rs, src/main.rs}`, root `Cargo.toml`, `deny.toml` if a licence needs listing, `docs/decisions/0031-…md` (addendum 16); Test `secret_store.rs` tests.

**Interfaces:**
- Produces:
  ```rust
  pub trait SecretStore { fn get(&self, key: &str) -> Result<Option<String>, String>; fn set(&self, key: &str, value: &str) -> Result<(), String>; fn delete(&self, key: &str) -> Result<(), String>; }
  pub struct FileStore { path: PathBuf }           // today's credentials.toml behaviour
  #[cfg(feature = "keyring")] pub struct KeyringStore { service: &'static str /* "floorlight" */ }
  pub fn open_store(credentials: &Path, prefer_keyring: bool) -> Box<dyn SecretStore>; // keyring probe (set+get+delete of a probe key) fails → FileStore + one warn!
  ```
  Keys: `ha_token`, `ha_refresh_token`, `hub:<address>:token`. `credentials.toml` gets `store = "keyring"` in `[home_assistant]` / `[hub]` when the secret lives there (D8); the 0600 check still applies to the file. `prefer_keyring` = `[device] keyring = true` in `config.toml` (a toggle in *This device*, shown only when built with the feature). Moving an existing secret: on toggle, read from the old store, write to the new, delete from the old.
- [ ] **Step 1:** tests with an in-memory `SecretStore` double: `credentials_round_trip_through_store`, `marker_points_to_keyring`, `keyring_failure_falls_back_to_file` (a store whose probe errors → `FileStore`, warning logged once), `toggle_moves_secrets`. A real-keyring test is `#[ignore]` (`keyring_smoke`, run manually on the Mac).
- [ ] **Step 2–4:** fail → implement → pass. Features: `keyring = { version = "=4.2.0", default-features = false, features = [<macOS keychain store>, <Linux Secret Service store with the smallest async runtime>] }` — pick the exact feature names from `cargo info keyring@4.2.0` and record the resulting `Cargo.lock` additions in addendum 16; CI builds `--all-features`, so Linux CI compiles it (D-Bus not needed at build time).
- [ ] **Step 5:** pre-commit trio (+ `cargo deny check`), commit `feat(app): optional system keyring for credentials`, push. WP end: README ☑, CHANGELOG, PR "WP6.2: HA login flow and keyring".

---

## WP6.3 Kiosk · branch `wp/6.3-kiosk`

### Task 6.3.1: On-screen keyboard (P6.3.1) · 👤

**Files:** Create `crates/ui/src/osk.rs`; Modify `crates/ui/src/app/{shell.rs, touch_ui.rs}` (the PIN pad reuses the number layout), `crates/web/src/host.rs` (OSK opt-in, D9); Test `crates/ui/tests/osk.rs`.

**Interfaces:**
- Produces:
  ```rust
  pub enum Layout { Qwertz, Qwerty, Numbers, Symbols }  // Symbols: . : / - _ @ ? = & % # + ~ and digits (URLs)
  pub enum OskMode { Auto, Always, Never }               // DeviceSettings.osk (Task 6.1.1)
  pub struct Osk { layout: Layout, shift: bool, pending: Vec<egui::Event>, open: bool }
  impl Osk {
      pub fn wanted(mode: OskMode, kiosk: bool, touch_editor: bool, last_touch: bool, text_focus: bool) -> bool; // D9
      /// Draws the keyboard as a bottom panel (drawn with the other panels, so the free rect excludes it); key presses queue events.
      pub fn show(&mut self, root: &mut egui::Ui, i18n: &I18n, lang: &str);
      /// Moves the queued events into the next frame's input (before `run_ui`).
      pub fn inject(&mut self, raw: &mut egui::RawInput);
  }
  pub fn default_layout(lang: &str) -> Layout; // "de" → Qwertz, else Qwerty
  ```
  Keys: letters (+ ä ö ü ß on QWERTZ), shift (one-shot; long press = caps), backspace (`Key::Backspace`), enter (`Key::Enter`, closes on single-line fields), space, `?123`/`ABC` switch, `.com`-free (no locale shortcuts), close. Key size ≥ 48 × 48 logical px at 800×480 (touch target), the panel ≤ 45 % of the height. `text_focus` = `ctx.memory(|m| m.focused()).is_some()` combined with `ctx.wants_keyboard_input()` from the previous pass. Each key press requests one redraw; nothing animates.
- [ ] **Step 1:** tests: `wanted_follows_d9` (table), `typing_reaches_the_focused_field` (headless: focus the views-save name field, press `h`,`i` on the OSK by clicking their rects, inject, next pass → field text `"hi"`), `shift_is_one_shot`, `umlauts_only_on_qwertz`, `symbols_layout_types_a_url` (`http://h:7420`), `backspace_and_enter_map_to_keys`, `keys_fit_at_800x480` (every key rect ≥ 48 px and inside the screen, panel height ≤ 216 px), `pin_pad_uses_the_number_layout`.
- [ ] **Step 2–4:** fail → implement → pass. The web host: OSK only when `OskMode::Always` (the browser keyboard is better on phones; *This device* has the switch).
- [ ] **Step 5:** pre-commit trio, wasm check; commit `feat(ui): on-screen keyboard for kiosk and touch`, push; README checkpoint row "P6.3.1: OSK with the mouse now (`--kiosk`), touch later".

### Task 6.3.2: Kiosk mode and power behaviour (P6.3.2) · 👤 🧪

**Files:** Create `crates/ui/src/kiosk.rs`, `crates/app/src/backlight.rs`, `docs/guide/kiosk.md`, `packaging/systemd/floorlight-kiosk.service`, `packaging/udev/90-floorlight-backlight.rules`; Modify `crates/ui/src/app/{shell.rs, host.rs, state.rs}`, `crates/app/src/{shell.rs, main.rs}`; Test `crates/ui/src/kiosk.rs` tests, `crates/ui/tests/kiosk.rs`, `crates/app/src/backlight.rs` tests.

**Interfaces:**
- Consumes: `KioskSettings` (Task 6.1.1), `home_pose` (`state.rs:1261`), `next_wake_ms`/`timer`.
- Produces:
  ```rust
  // ui::kiosk (sans-io)
  #[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Power { Active, Dim, Off }
  pub struct IdleMachine { settings: KioskSettings, last_input_ms: u64, homed: bool, power: Power }
  pub enum KioskEffect { GoHome, SetPower(Power) }
  impl IdleMachine {
      pub fn new(settings: KioskSettings, now_ms: u64) -> Self;
      /// Any pointer/key input. Returns `true` when this input only woke the screen (the caller drops it).
      pub fn on_input(&mut self, now_ms: u64, effects: &mut Vec<KioskEffect>) -> bool;
      /// `local_minute`: minutes after local midnight (host-provided).
      pub fn tick(&mut self, now_ms: u64, local_minute: u16, effects: &mut Vec<KioskEffect>);
      pub fn next_deadline_ms(&self, now_ms: u64, local_minute: u16) -> Option<u64>;
  }
  pub fn in_night(night: Option<(u16, u16)>, minute: u16) -> bool; // start inclusive, end exclusive, wraps midnight
  // ui::app::host
  trait Host { fn set_power(&mut self, p: Power, dim_level: f32) {} fn local_minute(&self) -> u16 { 0 } }
  // app::backlight
  pub struct Backlight { brightness: PathBuf, max: u32, saved: u32 }
  pub fn find(root: &Path /* "/sys/class/backlight" */) -> Option<Backlight>; // first entry whose brightness is writable
  impl Backlight { pub fn set(&mut self, p: Power, level: f32) -> std::io::Result<()>; } // Active → saved, Dim → saved·level (≥ 1), Off → 0
  ```
  Shell: in kiosk mode (`UiState.kiosk`), `pointer`/`key` call `on_input` first and return early when it only woke the screen (Review focus 5); `next_wake_ms` includes `next_deadline_ms`; `timer` calls `tick`. `GoHome` closes panels and the OSK and animates to `home_pose` of the device's `default_view` (or the house home). `SetPower`: the host writes the backlight if found; otherwise the shell draws a black `Order::Foreground` overlay with alpha `1 − level` (Dim) or 1.0 (Off) — one frame per change. While `Off`, `redraw` presents nothing new for live updates (the shell skips drawing and keeps the replica current: next wake draws the current state in its first frame). Native `--kiosk`: `Fullscreen::Borderless(None)`, `with_decorations(false)`, cursor hidden after 3 s without `CursorMoved` (winit `set_cursor_visible`, deadline through `next_wake_ms`), shown again on movement.
- [ ] **Step 1:** pure tests: `home_after_two_minutes`, `dim_after_five_minutes_and_input_restores`, `night_window_wraps_midnight` (22:00–06:00 covers 23:30 and 05:59, not 06:00; start == end refused by `validate`), `off_in_night_and_touch_wakes_without_action` (`on_input` returns true, Power Active, the touch is dropped), `deadlines_are_exact` (next deadline = last input + 120 000 ms, then + 300 000 ms, then the night start), `no_deadline_when_disabled`.
- [ ] **Step 2:** shell tests (`tests/kiosk.rs`, headless): `idle_kiosk_draws_one_frame_per_transition` (FakeHost counts redraws: exactly one at home, one at dim; zero while idle in between), `live_updates_while_off_draw_nothing` (entity diffs while `Off` → no redraw request; wake → first frame shows the new state), `wake_touch_does_not_toggle_a_lamp`.
- [ ] **Step 3:** backlight tests with a temp dir faking `/sys/class/backlight/x/{brightness,max_brightness}`: `finds_writable_backlight`, `dim_scales_and_off_is_zero`, `restore_brings_saved_value`, `read_only_backlight_is_skipped`.
- [ ] **Step 4:** run → FAIL; implement; run → PASS. Also extend the `idle` bench in kiosk mode (`--kiosk`) and confirm 0 frames and CPU unchanged over 60 s (report the Mac number, the ZimaBoard number from the bench job).
- [ ] **Step 5:** docs: `docs/guide/kiosk.md` (cage + systemd, autologin user, `--kiosk`, the udev rule for backlight write access: `ACTION=="add", SUBSYSTEM=="backlight", RUN+="/bin/chgrp video /sys/class/backlight/%k/brightness", RUN+="/bin/chmod g+w /sys/class/backlight/%k/brightness"`, settings in *This device*), `packaging/systemd/floorlight-kiosk.service` (`ExecStart=/usr/bin/cage -s -- /usr/local/bin/floorlight --kiosk`, `Restart=always`, `User=floorlight`, `PAMName=login`, `TTYPath=/dev/tty1`).
- [ ] **Step 6:** pre-commit trio, wasm check; commit `feat(app): kiosk fullscreen, idle home, dimming and night window`, push. WP end: README ☑, checkpoint row "P6.3.2: ZimaBoard + monitor under cage: home after 2 min, dim after 5 min, night off, touch/mouse wakes; numbers from `--bench idle --kiosk`", CHANGELOG, PR "WP6.3: kiosk".

---

## WP6.4 Localisation completion · branch `wp/6.4-i18n`

### Task 6.4.1: Complete German and English (P6.4.1) · 👤

**Files:** Create `xtask/src/i18n.rs`; Modify `xtask/src/main.rs`, `.github/workflows/ci.yml` (step `cargo xtask i18n-check` in the `clippy` job), `crates/ui/i18n/{de,en}/main.ftl`, the ~10 hard-coded sites found while planning (`touch_ui.rs:69` "OK", `dashboard/mod.rs:371/374` warn/crit, `editor/mod.rs:369` hint, `editor_bar` raw errors `shell.rs:1903–1910`, `editor/mod.rs:527`, `shell.rs:1149`, `host.rs:172`, the web mock's save text), `crates/hub/web/pair.html` + `hub/src/server/http.rs:276–282` (served in the browser's `Accept-Language`, DE or EN, not both at once), `crates/app/src/main.rs:609` (`ui_language` takes `DeviceSettings.language` first); Test `xtask` unit tests, `crates/ui/src/i18n.rs` tests.

**Interfaces:**
- Produces:
  ```rust
  // xtask::i18n
  pub struct Finding { pub file: PathBuf, pub line: usize, pub what: String }
  pub fn check(root: &Path) -> Vec<Finding>; // D12: parity, unknown keys in i18n.t/t_args calls, literals in UI calls
  // ui::i18n
  pub fn plural_keys_use_selectors(ftl: &str) -> Vec<String>; // test helper: messages with `$n`/`$count` must use a selector
  ```
  Error texts: every `Result<_, String>` that reaches the UI carries a stable key (`"err-<name>"`) and optional args, rendered through `t_args`; internal detail goes to `tracing` only. Plurals: every message with a count (`devices-min-ago`, `backup-count`, …) uses `{ $n -> [one] … *[other] … }` in both languages.
- [ ] **Step 1:** tests: xtask `finds_a_literal_label`, `allows_symbols_and_marked_lines`, `finds_unknown_key`, `finds_missing_translation`; ui `every_count_message_uses_a_selector` (both files), `language_override_beats_locale`, `de_and_en_have_same_keys` (exists).
- [ ] **Step 2:** run `cargo xtask i18n-check` → lists the current findings (FAIL).
- [ ] **Step 3:** fix every finding; write the German texts in the owner's style (du-form, short; existing ftl tone).
- [ ] **Step 4:** run → clean; pre-commit trio, wasm check; commit `feat(ui): complete German and English, i18n lint in CI`, push. WP end: README ☑, checkpoint row "P6.4.1: proofread German (`FLOORLIGHT_LANG=de`, every window; list of keys in `de/main.ftl`)", CHANGELOG, PR.

---

## WP6.6 UI and design pass · branch `wp/6.6-design`

### Task 6.6.1: Design system and panels (P6.6.1) · 👤

**Files:** Create `crates/ui/src/style.rs`; Modify `crates/ui/src/app/theme.rs`, every panel/window/overlay file that sets colours or sizes by hand (`dashboard/mod.rs:220` fill, the error red, gizmo accent, `Frame::popup` call sites in `overlay/*`), `crates/protocol/src/theme.rs` only if a token needs a palette colour that does not exist (then the theme files get the key with a default — `parse_theme` already falls back per key); Test `crates/ui/tests/style.rs`, a UI screenshot test.

**Interfaces:**
- Produces:
  ```rust
  pub struct Tokens { pub space: [f32; 5] /* 4 8 12 16 24 */, pub text: [f32; 5] /* 12 14 16 20 28 */, pub radius_small: f32 /* 6 */, pub radius: f32 /* 10 */, pub touch_min: f32 /* 44 */,
                      pub bg: Color32, pub panel: Color32, pub card: Color32, pub text_main: Color32, pub text_dim: Color32, pub accent: Color32, pub warn: Color32, pub alert: Color32, pub ok: Color32, pub stroke: Color32 }
  impl Tokens { pub fn from_palette(p: &ThemePalette) -> Self; } // card/stroke/text_dim derived (mix with bg), alert/ok fixed per dark/light unless the palette names them
  pub fn apply(ctx: &egui::Context, t: &Tokens);                 // egui Style: spacing, text styles, rounding, visuals (replaces theme::visuals)
  pub fn tokens(ctx: &egui::Context) -> Tokens;                  // stored in ctx data, set by apply
  // shared widgets
  pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R;
  pub fn section(ui: &mut egui::Ui, title: &str);
  pub fn value_row(ui: &mut egui::Ui, label: &str, value: &str, status: Option<Status>);
  pub fn icon_button(ui: &mut egui::Ui, icon: &str, hint: &str) -> egui::Response; // ≥ touch_min square
  pub fn status_dot(ui: &mut egui::Ui, s: Status);
  ```
  Redesigned on these (layout unchanged in spirit; D11): detail panel header/sections, overlay cards (climate, sensor, media, station, server), hub/settings windows (tabs as a left column ≥ 1000 px, a top segmented row below), editor windows. No colour literal remains outside `style.rs` (lint in the test below).
- [ ] **Step 1:** tests: `tokens_from_both_builtin_themes` (dark/light: text/bg contrast ≥ 4.5:1 and text_dim/bg ≥ 3:1 computed by WCAG relative luminance), `apply_sets_spacing_and_text_sizes`, `no_colour_literals_outside_style` (grep `Color32::from_rgb` in `crates/ui/src` excluding `style.rs` and tests → none), `buttons_meet_touch_size` (headless settings and panel passes: every interactive rect ≥ 44 × 44 at 800×480 except text fields' height ≥ 36).
- [ ] **Step 2–4:** fail → implement → pass.
- [ ] **Step 5:** screenshots: `crates/app/tests/ui_screens.rs` (`#[ignore]`, run on the Mac with Metal: offscreen GPU + `ui_pass` + egui-wgpu paint into a texture, PNGs into `target/ui-screens/`) for detail panel (light, media), every settings tab, the overlay cards, dashboard page, at 800×480 and 1920×1080, both themes; attach to the PR.
- [ ] **Step 6:** pre-commit trio, wasm check; commit `feat(ui): design tokens and shared panel widgets for both themes`, push; checkpoint row "P6.6.1: design review with the screenshots (the owner's redesign replaces token values and widget bodies)".

### Task 6.6.2: Object and device lists (P6.6.2) · 👤

**Files:** Modify `crates/ui/src/lists.rs` (from Task 5.F.5), `crates/ui/src/app/shell.rs`, `crates/ui/src/editor/picker.rs`; Test `crates/ui/tests/lists.rs`.

**Interfaces:**
- Produces:
  ```rust
  pub enum ListTab { Objects, Devices }
  pub struct DeviceRow<'a> { pub device: Option<&'a str>, pub entities: Vec<&'a EntityInfo>, pub placed: bool } // placed = some object binds one of them
  pub fn device_rows<'a>(list: &'a [EntityInfo], house: &House, filter: &str) -> Vec<DeviceRow<'a>>; // grouped by device, unplaced first, then by name; device None → one row per entity
  pub enum ListAction { Focus(ObjectId), Assign(EntityRef) /* editor only: assign to the selected object */ }
  ```
  Left panel: tabs *Objects* and *Devices* (the devices tab asks `ListEntities` once when opened, admin only; others see the refusal hint from 5.F.5). Right side stays the detail panel. In the editor with an object selected, clicking an entity row assigns it (`EditCommand::SetEntity`, same as the picker) — the picker window becomes the same list widget (one code path).
- [ ] **Step 1:** tests: `devices_group_and_mark_placed`, `unplaced_devices_first`, `filter_matches_device_entity_and_id`, `assign_from_list_in_editor` (edit command emitted for the selected object), `viewer_device_row_with_placed_entity_focuses_its_object`, `list_entities_requested_once_per_open`.
- [ ] **Step 2–4:** fail → implement → pass; pre-commit trio, wasm check; commit `feat(ui): searchable object and device lists`, push; checkpoint row.

### Task 6.6.3: Pairing by QR code (P6.6.3) · 👤

**Files:** Create `crates/ui/src/qr.rs`; Modify `crates/ui/Cargo.toml`, root `Cargo.toml` (`qrcodegen = { version = "=1.8.0", default-features = false }`), `docs/decisions/0031-…md` (addendum 17), `crates/ui/src/panels/devices.rs`, `crates/ui/src/app/host.rs` (`fn pair_base_url(&self) -> Option<String>`), `crates/app/src/shell.rs` (native: `https://<hub>` for clients from `startup_hub`; hub roles `http(s)://<lan ip>:<port>`, LAN IP via a UDP socket `connect` to 192.0.2.1 without sending — no packet leaves), `crates/web/src/host.rs` (`location.origin`), `crates/hub/src/server/http.rs` + `crates/hub/web/pair.html` (`?code=` prefills the field: exactly 6 digits, else ignored; the value is inserted as an escaped attribute); Test `crates/ui/src/qr.rs` tests, hub http tests.

**Interfaces:**
- Produces:
  ```rust
  pub struct QrImage { pub size: usize, modules: Vec<bool> }
  pub fn encode(text: &str) -> Option<QrImage>;                 // ECC M
  pub fn paint(ui: &mut egui::Ui, qr: &QrImage, max_px: f32);  // quiet zone 4, ≥ 4 px/module, dark on light whatever the theme
  pub fn pair_url(base: &str, code: &str) -> String;           // "<base>/pair?code=<code>"; never a token
  ```
  The devices tab shows the QR next to the big code whenever `pair_base_url` is known; the QR is encoded once per code (cached by code), not per frame.
- [ ] **Step 1:** tests: `pair_url_has_code_only`, `encode_round_trips_through_a_decoder_free_check` (size for a 40-char URL is version 3 or 4 = 29/33 modules; finder patterns at three corners), `qr_is_cached_per_code` (two passes encode once), hub `pair_page_prefills_six_digit_code` and `pair_page_ignores_bad_code` (`?code=<script>` → empty value, no injection).
- [ ] **Step 2–4:** fail → implement → pass; pre-commit trio (+ `cargo deny check`), wasm check (measure the web bundle size delta and write it into addendum 17); commit `feat(ui): QR code for pairing`, push. WP end: README ☑, checkpoint row "P6.6.3: scan the QR with the iPhone from the Mac's devices tab; pairs and lands in the web client", CHANGELOG, PR "WP6.6: design system, lists, QR pairing".

---

## WP6.5 Release · branch `wp/6.5-release`

### Task 6.5.1: V1 budget verification (P6.5.1) · 👤 🧪

**Files:** Create `docs/perf/v1.md`; Modify `xtask/src/bench.rs` only if a SPEC §7 budget has no scenario yet (check: tap→visible, HA→visible, orbit p95, idle CPU, RAM, start→first frame, binary size, web first load — add `start` and `web-size` if missing); Test the new scenarios' parse/budget unit tests.
- [ ] **Step 1:** list every SPEC §7 row and the scenario that measures it; failing test for each missing scenario's parsing/budget check.
- [ ] **Step 2:** implement missing scenarios; run on Docker (`cargo xtask docker-test` + benches, relative), the Mac (`--venue mac`), and take the ZimaBoard numbers from the `Bench (ZimaBoard)` job on the release branch (manual dispatch). Web: the release web build's compressed size (`cargo xtask web-build` + gzip/brotli size) and the phone numbers from the P3.3.4 checkpoint if the owner delivered them, else "pending owner".
- [ ] **Step 3:** write `docs/perf/v1.md`: one table per venue, Pi columns "unverified (no hardware)". Any miss → stop loosening, write it into the PR and the session summary with the measurements (CLAUDE.md gate). Commit `docs(perf): V1 budget report`, push; checkpoint row "P6.5.1: phone web numbers and a look at the report".

### Task 6.5.2: Documentation (P6.5.2)

**Files:** Modify `README.md`; Create `docs/guide/{install.md, first-house.md, home-assistant.md, hub-and-web.md, backups.md}` (kiosk.md from 6.3.2, remote-access.md exists), `docs/architecture.md`, `docs/dev/extending.md` (`DeviceKind`, `OverlayWidget`, `DataSource`, `Importer`, each with a minimal compiling example kept as a doc test or a `crates/*/examples/*.rs` file built in CI).
- [ ] **Step 1:** the examples first: `crates/ui/examples/custom_device_kind.rs`, `crates/ui/examples/custom_overlay.rs`, `crates/sources/examples/custom_source.rs`, `crates/house/examples/custom_importer.rs` — `cargo build --examples --workspace` must pass (CI already builds all targets).
- [ ] **Step 2:** write the guides (quick start per role: standalone, hub, hub+app, client, web; screenshots from 6.6.1), architecture (crates, data flow core → replica → UI, threads, protocol freeze from 1.0), README status table updated ("V1"), the "early stage" warning removed only in 6.5.3.
- [ ] **Step 3:** link check: `cargo xtask doc-links` if it exists, else a test in xtask `docs_links_resolve` that checks relative links in `docs/**/*.md` and `README.md`. Commit `docs: user guides, architecture and extension docs`, push.

### Task 6.5.3: Release 1.0.0 and going public (P6.5.3) · 👤

**Files:** Modify `CHANGELOG.md` (`[1.0.0] – <date>` section from `[Unreleased]`), `Cargo.toml` workspace version `1.0.0`, `README.md` (status, no "early stage"), `.github/workflows/release.yml` (create if missing: on tag `v*`, builds Linux x86_64/aarch64 + macOS binaries after `cargo xtask web-build` with `FLOORLIGHT_REQUIRE_WEB=1`, uploads to a draft GitHub Release).
- [ ] **Step 1:** secret scan of the full history: `gitleaks detect --log-opts="--all"` via Docker (`zricethezav/gitleaks`; no new repo dependency) or `trufflehog git file://. --only-verified`; zero findings, or each finding resolved before tagging (report to the owner if history rewriting would be needed — never rewrite on our own).
- [ ] **Step 2:** release workflow test: run it on a `v1.0.0-rc.1` tag on the branch; the job fails without `dist/` (prove `FLOORLIGHT_REQUIRE_WEB=1` bites) and passes with it.
- [ ] **Step 3:** after green CI on `main`: tag `v1.0.0` (signed), push the tag, release notes from the CHANGELOG. 👤 The owner switches the repository to public (Claude never does). Checkpoint row "P6.5.3: switch the repo to public; check the draft release and publish it".

---

## Order and branches

1. WP5.F (`wp/5.F-feedback`, from `main`).
2. WP6.1 (`wp/6.1-settings`, from `main` once WP5.F is merged, or stacked on it: 6.1.1 uses `Chrome` and the panel order from 5.F).
3. WP6.2 (stacked on WP6.1: the HA tab), WP6.3 (stacked on WP6.1: `KioskSettings`, `OskMode`), WP6.4 (after 6.1–6.3 so their strings are linted), WP6.6 (after 6.4: tokens touch every panel; 6.6.2 needs 5.F.5; 6.6.3 needs only 6.1.1's devices tab).
4. Phase 6 review (mode B) before WP6.5; WP6.5 last.

## Rulings after the phase 6 review (2026-11-30, owner delegation)

The review (`docs/reviews/phase-6.md`, I7) found plan items marked ☑ without the work or a recorded ruling:
- **Active house picker (P6.1.1):** moved to P7.6.3. Switching houses at run time touches the house host, the history binding and every client's scene; V1 ships with the house set in `hub.toml` (already an open owner question).
- **`ListAction::Assign` and one list widget (P6.6.2):** moved to P7.6.4. The editor's entity picker stays separate until the redesign the owner announced, which replaces both widgets anyway.
- **`--bench idle --kiosk` numbers (P6.3.2):** not measured. The kiosk adds one timer wake-up per transition (home, dim, night start and end); `idle_kiosk_draws_one_frame_per_transition` proves one frame each and none while dimmed. The CPU number comes with the Pi validation (WP7.9).
- **Allocation test with the kiosk on:** done in the fix round: `alloc_orbit` runs the `IdleMachine` on every frame's input inside the zero-allocation part.
- **Touch size (P6.6.1):** the plan's "every interactive rect ≥ 44 × 44 at 800×480" was replaced by a 32 px check on the screen-edge buttons. This is a looser acceptance check; it was reported to the owner as a question. **Owner (2026-11-30): keep 32 px until the redesign**, which sets the touch sizes.
- **Linux keyring (review M7):** owner accepted macOS-only keyring and the Linux 0600 file (ADR 0039).

## Self-review notes

- Spec coverage: SPEC §4 phase 6 bullets → 6.1.1 (settings), 6.1.2 (bundle), 6.1.3 (backups), 6.2.1 (login), 6.2.2 (keyring), 6.3.1 (OSK), 6.3.2 (kiosk: cage guide, home 2 min, dim 5 min, night, sysfs + software dim), 6.4.1 (i18n), 6.5.x (report, docs, release). SPEC §10.3 "last 20 plus one daily for 14 days, with a hard size cap" → 6.1.3. SPEC §8.6 per-device split → `DeviceSettings` holds exactly the per-device list (role/hub address, language, quality, markers, kiosk, default view). Owner feedback items → WP5.F, P6.1.1 additions (role/hub status, theme import), WP6.6.
- Types used across tasks: `Chrome`/`Slot` (5.F.1 → 5.F.5, 6.3.1), `KioskSettings`/`OskMode`/`DeviceSettings` (6.1.1 → 6.3.x), `Status` (5.F.2 → 6.6.1), `FilePurpose`/`pick_file`/`save_file` (6.1.1 → 6.1.2), `ServerMsg::Refused` (5.F.5 → 6.6.2), `lists::ListAction` (5.F.5 extended in 6.6.2).
