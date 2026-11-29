# Phase 4 – Overlays and dashboards: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. In this project the owner chose native execution (CLAUDE.md): one session implements every task itself; a fresh agent reviews the finished phase.

**Status:** approved by the owner on 2026-11-29 (Q1: option A, Q2: option A; the owner delegated both to Claude's recommendation).

**Goal:** floating information and controls live in the 3D scene (room labels and climate badges, a heatmap, media cards, station widgets, server mini overlays), and a dashboard page shows server health with 24 h history. The redraw policy keeps idle near zero frames under live HA traffic.

**Architecture:**
- **Overlays are a UI layer over the shared shell.** `floorlight-ui::overlay` holds the `OverlayWidget` trait, the built-in widgets and a pure, allocation-free layout solver (projection, distance fade, priority collision with hysteresis). `Shell` (P3.3.1) builds the overlay set from the house, solves the layout each drawn frame and paints the widgets with egui. The browser client gets them for free: no code in `floorlight-web` beyond the `Host` preference storage.
- **Visibility drives redraws.** A `RedrawPolicy` in `ui::app` replaces `AppState::bound`. Every binding (scene object, overlay, open panel, dashboard tile) sets a bit per entity. Changes to bound entities are always applied at the next frame; only changes to *visible* bindings request one. Numeric bindings are refreshed at most once per second (5 s on the dashboard); discrete changes and numeric↔non-numeric flips are never throttled.
- **Everything still flows through the protocol.** New `ServerMsg`/`ClientMsg` variants carry HA events (`hydronode_*`), artwork, history and the dashboard configuration. The core host (I/O thread) owns the HA-facing parts: event subscription, artwork fetch (ureq, HA token), the 24 h `HistoryStore` with recorder backfill, and `hub.toml` dashboards. Clients never see the HA token or HA URLs; they ask for artwork and history by entity.
- **History lives on the core host and is mirrored on demand.** `floorlight-core::history::HistoryStore` (sans-io, wasm-clean) is filled by `floorlight-sources::HaEntitySource` through the `DataSource` trait. A client asks for the series it shows (`GetHistory`), gets the buckets once, and keeps them current from its own replica deltas with the same bucketing code.

**Tech stack:** as phase 3. Candidates for new dependencies, each needing an ADR 0031 addendum in the PR that adds it (**owner question Q2**):
- `ureq` 3 (SPEC §14 lists it; not in the workspace yet) for artwork on the core host;
- `image` 0.25 as a runtime dependency of `floorlight-app` with features `png` and `jpeg` (today a dev/offscreen dependency with `png`; `zune-jpeg` is already in `Cargo.lock`).

No chart crate (ADR 0023: the egui painter), no time crate (ISO 8601 for HA is formatted by hand), no `bitflags` (a `u8` with consts).

**Spec:** [`docs/SPEC.md`](../../SPEC.md) (§4 phase 4, §6, §7, §8.3, §8.4, §8.7, §9, §11, §16). To-dos and acceptance criteria: [`../phase-4-overlays-dashboards.md`](../phase-4-overlays-dashboards.md). ADRs 0006, 0012, 0018, 0021, 0022, 0023, 0024, 0027, 0031, 0033, 0034, 0036. Executors read all of them. Each task maps to one to-do ID.

## Global constraints

- Everything from the phase 1–3 constraints still holds:
  - the wasm rule: `core`, `ha`, `protocol`, `house`, `render`, `ui`, `sources` build for `wasm32-unknown-unknown`; no tokio, no `std::fs`, no OS clock in their non-feature-gated code;
  - zero allocations per frame in floorlight's render path, the core and the replica (ADR 0036). This phase adds the overlay layout solver and history recording to the checked scope;
  - Pi limits, u16 indices, content textures ≤ 2048, window-sized targets ≤ 4096 (ADR 0035);
  - render on demand, idle = 0 frames; the pre-commit trio and Conventional Commits.
- The UI reads only the replica (plus `AppState`'s per-session data such as devices, hub settings and artwork textures). It never talks to HA.
- The HA token and HA URLs never leave the core host. A client names an entity; the core host decides which URL to fetch.
- Overlays must work in the web client: every task that touches `ui` runs `cargo check -p floorlight-web --target wasm32-unknown-unknown`.
- House schema stays 1. New house fields are optional with `#[serde(default, skip_serializing_if = …)]`, so every existing file loads unchanged (D3).
- `PROTOCOL_VERSION` stays 1 (phase 3 D4; no released peer). `Hello` stays frozen.
- Fixed values:

  | Constant | Value | Where |
  |---|---|---|
  | `HYSTERESIS_PX` | 4.0 logical px | `ui::overlay::layout` |
  | fade | alpha 1 up to 0.6 × `max_dist`, linear to 0 at 1.0 × `max_dist`, hidden beyond | `ui::overlay::layout` |
  | `OVERLAY_MAX_DIST_M` | 30.0 m (D5) | `ui::overlay` |
  | `ROOM_LABEL_DIST_M` | 12.0 m default, per-device preference 4–40 m | `ui::overlay::room` |
  | `NUMERIC_REFRESH_MS` / `DASHBOARD_REFRESH_MS` | 1 000 / 5 000 | `ui::app::redraw` |
  | heat field | ≤ 512 × 512 texels per floor, `Rg8Unorm` array; scales 16–28 °C, 30–70 %, 400–1600 ppm | `render::heat` |
  | artwork | 256 × 256 RGBA8, LRU 16 (host and client), fetch timeout 5 s, body ≤ 4 MiB, negative cache 60 s | `app::artwork`, `ui::overlay::artwork` |
  | history | 1-minute buckets × 1 440, ≤ 256 series, min/avg/max; cap per Q1 | `core::history` |
  | backfill | 20 entities per request, one batch in flight, 30 s per batch, 120 s total | `sources::backfill` |
  | `idle-live` bench | noise 50 changes/s on 200 unbound sensors + 1 change/s on one visible badge sensor; ≤ 1 frame/s and CPU < 2 % on the ZimaBoard | P4.1.2 |
  | HA events | only `hydronode_incident`, `hydronode_analysis` are subscribed and forwarded | `ha::client` |

## Review focus

1. **A bound entity changes while it is not visible** (another floor, an overlay hidden by collision, a closed panel). Expected: no frame now, but the next frame that is drawn for any reason (floor switch, orbit) shows its current state, never a stale one. → test `hidden_changes_apply_at_the_next_frame` in Task 4.1.2.
2. **A "when active" overlay is hidden because its device is idle, and the device becomes active** (media starts playing). Expected: the flip requests a frame at once and the card appears in it; the inverse flip hides it in the next frame. → test `when_active_overlay_appears_on_the_flip` in Task 4.1.2.
3. **An `entity_picture` points somewhere other than HA**, or the image is huge, truncated or not an image. Expected: the HA token is sent only to the configured HA origin; absolute URLs are fetched without credentials (https only); a bad body gives an empty artwork reply and a 60 s negative cache entry; nothing panics and the I/O loop never waits on the fetch. → tests in Task 4.2.1.
4. **History meets awkward time and capacity:** a 257th series, a sample older than 24 h, a sample from the future (clock skew between HA and the host), backfill overlapping live samples, a reconnect during backfill. Expected: bounded memory, no panic, refused series are reported once, live buckets win over backfill. → tests in Tasks 4.4.1 and 4.4.2.
5. **Values that are not numbers:** `unavailable`, `unknown`, `""`, `"NaN"`, a numeric sensor without a unit. Expected: badges and tiles show "–", the heatmap leaves that room untinted, history skips the sample (no NaN in min/avg/max), thresholds never fire on it. → tests in Tasks 4.1.3, 4.1.4, 4.4.1 and 4.4.3.

## Carry-over from the phase 3 review

- **M11 (approved by the owner):** Task 4.1.2 adds a **report-only** bench metric `tap_to_confirmed_p95_ms` for the round trip tap → HA-confirmed state (local `toggle` and `toggle --remote`). The existing `input_to_present_p95_ms` (tap → next frame, optimistic) stays the budget. `budgets.toml` gets a comment that says what each metric covers.
- **M1–M10, M12, N1–N5** are fixed in a separate PR on `wp/3.R2-review-minor` **before phase 4 starts**. Phase 4 depends on two of them:
  - **M1** (HA connect and sends off the I/O loop's critical path): Tasks 4.2.1 (artwork results return through the I/O loop's `select!`) and 4.4.2 (backfill requests while HA reconnects) rely on a loop that never blocks on HA. Task 4.1.2's CPU number on the ZimaBoard is only meaningful with it.
  - **M2** (a full UI queue on a bridge closes the socket and resyncs instead of dropping): Task 4.1.2's noise traffic (50 changes/s) reaches every client; with M2 a slow client recovers instead of showing stale values.
- **CI flake (found while merging #28 and #31):** the `test` job sometimes aborts in `floorlight-render --test pipelines` under lavapipe without a panic message (a rerun passes; the PRs did not touch `render`). Task 4.1.1 starts by reproducing it (`cargo xtask docker-test` in a loop, `RUST_BACKTRACE=1`, `--test-threads=1`) and fixes the cause or serialises the GPU tests; a rerun is not a fix.
  If `wp/3.R2-review-minor` is not merged when WP4.1 starts, branch WP4.1 from it and stack the PR (MASTER-PROMPT mode D).

---

## File map (new and changed)

| Path | What |
|---|---|
| `crates/ui/src/overlay/{mod.rs, layout.rs, room.rs, climate.rs, media.rs, station.rs, server.rs, artwork.rs, format.rs}` | `OverlayWidget`, layout solver, built-in widgets, value formatting, artwork textures |
| `crates/ui/src/app/redraw.rs` | `RedrawPolicy` (visibility bits, numeric cadence) |
| `crates/ui/src/app/{state.rs, shell.rs, host.rs}` | policy instead of `bound`; overlay pass; dashboard page; `Host` device preferences |
| `crates/ui/src/devices/media.rs` | `Media` device kind: glow, tap play/pause, full media panel, Sonos groups, Apple TV remote |
| `crates/ui/src/profiles/{mod.rs, hydronode.rs}` | `WidgetProfile` trait and the HydroNode profile |
| `crates/ui/src/dashboard/{mod.rs, tiles.rs, chart.rs, metrics.rs, setup.rs}` | dashboard page, tiles, sparklines and charts, metric auto-mapping, admin setup panel |
| `crates/ui/src/heat.rs` | heatmap toggle, value choice, legend |
| `crates/render/src/heat.rs`, `crates/render/src/shaders/*.wgsl` | per-floor scalar field and floor tint |
| `crates/core/src/{history.rs, replica.rs, core.rs, metrics.rs, bench.rs}` | `HistoryStore`; replica mirror, events, dashboards; `Core::entity`; `LatencyProbe` confirm; report fields |
| `crates/sources/src/{lib.rs, ha.rs, backfill.rs}` | `DataSource`, `HaEntitySource`, `Backfill` |
| `crates/ha/src/{client.rs, wire.rs, time.rs}` | `subscribe_events`, `history/history_during_period`, ISO 8601 |
| `crates/protocol/src/{msg.rs, dash.rs}` | new variants, `Dashboards`, `HaEvent`, `SeriesHistory`, `EntityInfo.device_id` |
| `crates/house/src/{model.rs, rooms.rs}` | optional fields (climate CO₂ and values, `remote`, `station`, `server`), `label_point` |
| `crates/hub/src/{fanout.rs, roles.rs}` | dashboards on hello, routing of the new requests |
| `crates/app/src/{io_thread.rs, artwork.rs, history_host.rs, config.rs, shell.rs, bench.rs}` | core-host services, `hub.toml` dashboards, native preferences, benches |
| `crates/web/src/host.rs`, `crates/web/Cargo.toml` | preferences in `localStorage` (web-sys feature `Storage`) |
| `crates/testkit/src/{mock_ha.rs, scenario.rs}`, `crates/testkit/fixtures/hydronode/` | events, history, artwork route, live sensor noise; HydroNode fixtures |
| `xtask/src/{bench.rs, budget.rs, gen_house.rs, capture.rs}`, `budgets.toml` | `idle-live`, M11 metric, bench house badge, `capture-ha` |
| `docs/decisions/0031-…md` | addenda 13 (`ureq`), 14 (`image` runtime) — after Q2 |
| `docs/SPEC.md` §16 | only if the fixtures deviate (P4.3.2) |

---

## WP4.1 Overlay system · branch `wp/4.1-overlays`

### Task 4.1.1: Overlay framework (P4.1.1)

**Files:**
- Create: `crates/ui/src/overlay/{mod.rs, layout.rs}`, `crates/ui/tests/overlay_layout.rs`, `crates/ui/tests/snapshots/` (insta)
- Modify: `crates/ui/src/lib.rs`, `crates/ui/src/app/{shell.rs, host.rs}`, `crates/app/src/{shell.rs, config.rs}`, `crates/web/src/host.rs`, `crates/web/Cargo.toml` (web-sys `Storage`), `crates/ui/Cargo.toml` (dev: `insta`), `crates/ui/i18n/{en,de}/main.ftl`, `crates/app/tests/alloc_orbit.rs`

**Interfaces:**
- Consumes: `project(view_proj, target, viewport)` and `AppState::{camera, active_floor, exploded}` (`ui::app::state`), `floorlight_house::{OverlayPrefs, OverlayVisibility}`, `Replica`.
- Produces:
  ```rust
  // ui::overlay
  #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
  pub struct OverlayId(pub u32);                        // stable per house: index in OverlaySet
  #[derive(Clone, Copy, PartialEq, Eq, Debug)]
  pub enum Importance { Normal, Important }
  #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
  pub enum MarkerDensity { None, Important, #[default] All }
  pub struct OverlayCtx<'a> {
      pub replica: &'a Replica, pub i18n: &'a I18n, pub now_ms: u64,
      pub enabled: bool,               // false while disconnected
      pub alpha: f32,                  // from the fade
      pub memory: &'a mut OverlayMemory, // slider throttles per overlay (PanelMemory pattern)
      pub commands: &'a mut Vec<Command>,
      pub open_panel: &'a mut Option<ObjectId>,
  }
  pub trait OverlayWidget: Send + Sync {
      fn anchor(&self) -> glam::Vec3;                       // world space
      fn priority(&self) -> u8;                             // higher wins collisions
      fn importance(&self, replica: &Replica) -> Importance;
      fn size_hint(&self) -> egui::Vec2;                    // logical px, constant on screen
      fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>);
      fn floor(&self) -> usize;
      fn entities(&self) -> &[EntityRef];                   // for the redraw policy (Task 4.1.2)
      fn visibility(&self) -> OverlayVisibility { OverlayVisibility::Always }
      fn active(&self, _replica: &Replica) -> bool { true }
      fn needs_zoom(&self) -> bool { false }                // room labels: shown only closer than `label_dist` (Task 4.1.3)
  }
  pub struct OverlaySet { /* Vec<Box<dyn OverlayWidget>> + per-frame buffers */ }
  impl OverlaySet {
      pub fn from_house(house: &House, registry: &DeviceRegistry) -> Self; // widgets register here
      pub fn update(&mut self, camera: &OrbitCamera, viewport: Vec2, view: OverlayView<'_>) -> &[Placement];
      pub fn shown(&self) -> &[Placement];
      pub fn widget(&self, id: OverlayId) -> &dyn OverlayWidget;
  }
  pub struct OverlayView<'a> { pub replica: &'a Replica, pub density: MarkerDensity,
                               pub active_floor: Option<usize>, pub exploded: bool, pub max_dist: f32,
                               pub label_dist: f32 }      // from `DevicePrefs::room_label_dist_m`
  // ui::overlay::layout (pure)
  pub struct Candidate { pub id: OverlayId, pub centre: Vec2, pub size: Vec2, pub priority: u8, pub dist: f32 }
  #[derive(Clone, Copy, PartialEq, Debug)]
  pub struct Placement { pub id: OverlayId, pub min: Vec2, pub max: Vec2, pub alpha: f32 }
  pub struct OverlayLayout { /* previous shown set, scratch buffers */ }
  impl OverlayLayout { pub fn new() -> Self; pub fn solve(&mut self, cands: &[Candidate], max_dist: f32) -> &[Placement]; }
  ```
  - `Host` gains `fn prefs(&mut self) -> DevicePrefs` and `fn set_prefs(&mut self, p: &DevicePrefs)` with defaults that keep `DevicePrefs::default()` in memory. `ui::app::DevicePrefs { marker_density: MarkerDensity, room_label_dist_m: f32, heatmap: Option<HeatValue> }` (`HeatValue` lands in Task 4.1.4; the field is added there). Native: keys `marker_density`, `room_label_distance_m` in `config.toml` through `DeviceConfig`. Web: one `localStorage` item `floorlight.prefs` with `k=v;k=v`.
  - Selection rules in `OverlaySet::update`, in order: visibility `Never` → out; `WhenActive` and not `active` → out; density `None` → out; density `Important` or `exploded` → only `Importance::Important`; another floor than `active_floor` (when `Some`) → out; behind the camera or past `max_dist` → out; `needs_zoom` and the camera farther than `label_dist` from the anchor → out. The rest goes to `OverlayLayout::solve`.
  - Collision: candidates sorted by (`priority` desc, `id` asc), placed greedily. A candidate shown last frame is blocked only if its rect **shrunk** by `HYSTERESIS_PX` overlaps a placed rect; one hidden last frame needs its rect **grown** by `HYSTERESIS_PX` to be free. Equal input gives equal output (deterministic).
  - The viewer toolbar gets a "Markers" menu: None / Important / All (stored through `Host::set_prefs`).
  - Overlays are drawn in `draw_egui` with `egui::Area` at `Order::Background` (panels and dialogs stay on top), after the 3D pass, only in the viewer (not in the editor).
- [ ] **Step 1: Failing tests** (`ui/tests/overlay_layout.rs`, pure, no GPU):
  - `fade_is_full_until_sixty_percent`: `dist = 0.6 × max` → alpha 1.0; `0.8 × max` → 0.5 (±1e-4); `1.0 × max` → not placed.
  - `lower_priority_is_hidden_on_overlap`: two 100 × 40 rects 50 px apart, priorities 20 and 10 → only 20 is placed.
  - `snapshot_overlap_resolution`: 12 candidates in a fixed scene (rows, a cluster, equal priorities) → `insta::assert_debug_snapshot!` of the placements.
  - `hysteresis_keeps_the_shown_one`: frame 1 places A; frame 2 moves B (higher priority) to overlap A by 3 px → A stays; 5 px → A hidden; moving B back by 3 px does not show A again until the gap is ≥ 4 px.
  - `orbit_sweep_has_no_flicker`: project 8 overlays of `examples/houses/devices.ron` through a 360° orbit in 0.25° steps; each overlay's visibility changes at most twice per crossing (count ≤ 2 × number of overlaps).
  - `density_and_visibility_filter`: `Never` never shows; `WhenActive` shows only when `active`; `None` shows nothing; `Important` and the exploded view show only `Important`.
  - `alloc_orbit.rs::steady_orbit_overlay_layout_zero_alloc`: 300 orbit frames of the bench house with its overlays → 0 allocations inside `OverlaySet::update`.
  - `ui::app::shell::tests::overlays_draw_without_a_window`: `FakeHost`, one overlay; a frame paints one `Area` with the widget's id; `next_wake_ms` stays `None` (no repaint loop).
- [ ] **Step 2: Run** `cargo test -p floorlight-ui --test overlay_layout` and `cargo test -p floorlight-app --test alloc_orbit`. Expected: FAIL (missing items).
- [ ] **Step 3: Implement** as in Interfaces. `solve` reuses its buffers (`clear` + `extend`, `sort_unstable_by`); no `HashSet` in the hot path (the previous shown set is a sorted `Vec<OverlayId>` searched with `binary_search`). `OverlaySet::from_house` registers no widgets yet except a test-only `#[cfg(test)]` one; real widgets come in 4.1.3 and later.
- [ ] **Step 4: Run** the trio, `cargo check -p floorlight-ui -p floorlight-web --target wasm32-unknown-unknown`, then `cargo insta review` for the new snapshot. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ui): add the overlay framework with fade and stable collision layout`

### Task 4.1.2: Redraw policy under live traffic (P4.1.2) · 🧪

**Files:**
- Create: `crates/ui/src/app/redraw.rs`, `crates/ui/tests/redraw.rs`
- Modify: `crates/ui/src/app/{state.rs, shell.rs, mod.rs}`, `crates/core/src/{metrics.rs, bench.rs}`, `crates/app/src/{bench.rs, args.rs}`, `crates/testkit/src/{scenario.rs, mock_ha.rs}`, `xtask/src/{bench.rs, budget.rs, gen_house.rs}`, `examples/houses/bench.ron` (regenerated), `budgets.toml`, `.github/workflows/ci.yml` (bench job runs `idle-live`)

**Interfaces:**
- Consumes: `OverlaySet::{update, shown, widget}` (Task 4.1.1), `Replica::{drain_dirty, view_by_key, id_of, is_pending}`, `LatencyProbe`, `BenchReport`, `NoiseTraffic`.
- Produces:
  ```rust
  // ui::app::redraw
  pub const NUMERIC_REFRESH_MS: u64 = 1_000;
  pub const DASHBOARD_REFRESH_MS: u64 = 5_000;
  pub struct Vis;  impl Vis { pub const SCENE: u8 = 1; pub const OVERLAY: u8 = 2; pub const PANEL: u8 = 4; pub const DASHBOARD: u8 = 8; }
  #[derive(Clone, Copy, PartialEq, Eq, Debug)]
  pub enum Class { Discrete, Numeric }          // per binding; Discrete wins when both
  #[derive(Clone, Copy, PartialEq, Eq, Debug)]
  pub enum Redraw { Now, At(u64), No }
  pub struct RedrawPolicy { /* HashMap<EntityRef, Binding { bound: u8, visible: u8, class, last_state: Option<Arc<str>> }> */ }
  impl RedrawPolicy {
      pub fn bind(&mut self, id: &EntityRef, bit: u8, class: Class);   // at scene/overlay/dashboard build
      pub fn clear_bound(&mut self, bit: u8);
      pub fn set_visible(&mut self, id: &EntityRef, bit: u8, on: bool); // no allocation
      pub fn clear_visible(&mut self, bit: u8);
      pub fn is_bound(&self, id: &EntityRef) -> bool;
      pub fn on_change(&mut self, id: &EntityRef, view: Option<&EntityState>, now_ms: u64) -> Redraw;
      pub fn next_due_ms(&self) -> Option<u64>;
      pub fn take_due(&mut self, now_ms: u64) -> bool;
      pub fn frame_drawn(&mut self, now_ms: u64);   // starts the numeric cadence window
  }
  ```
  - `AppState::bound` and `bind_entities` are replaced by `AppState::policy: RedrawPolicy`. `bind_house` binds every object entity with `Vis::SCENE` (`Class::Discrete`) and keeps the scene's visible bits in step with `set_active_floor` (all floors when `None`; hidden floors are not visible; the exploded view shows all).
  - `collect_dirty` keeps **every bound** changed key in `self.dirty` (applied by the next `frame`), but returns `true` only for `Redraw::Now`; `Redraw::At(t)` is kept as the policy's due time. `AppState::next_wake_ms()` returns `policy.next_due_ms()`; `Shell::next_wake_ms` includes it; `Shell::timer` calls `policy.take_due` and requests a frame.
  - Classification in `on_change`: `Numeric` binding and both the old and new state parse as finite `f64` → `At(max(now, last_numeric_frame + cadence))` with cadence 5 000 ms when only `Vis::DASHBOARD` is visible, else 1 000 ms; anything else (state flip, attribute change on a discrete binding, numeric ↔ `unavailable`) → `Now`. All changes before a frame are coalesced: the shell requests one frame per wake (existing `flush`).
  - The shell sets visible bits after each `OverlaySet::update` (`Vis::OVERLAY` for the entities of shown overlays, plus every `WhenActive` overlay's entities as discrete-visible so the flip of review focus 2 redraws), `Vis::PANEL` for the open panel's entity, `Vis::DASHBOARD` for the shown dashboard page (Task 4.4.3).
  - `core::LatencyProbe` gains `input_to_confirmed: FrameStats`, `mark_confirm(now_us)`, `on_confirmed(now_us)`, `discard_confirm()`. `BenchReport` gains `frames_per_s: Option<f32>` and `tap_to_confirmed_p95_ms: Option<f32>`.
  - Bench scenario `idle-live` (`BenchScenario::IdleLive`, `--bench idle-live`): the `idle` loop with `OverlaySet::update` and the policy's due wake; it reports `idle_frames`, `frames_per_s = idle_frames / window_s` and `cpu_percent`. `toggle` (local and `--remote`) records `tap_to_confirmed`: from the tap to the first moment the lamp is not pending **and** shows the commanded state; a take-over by the outside flip thread is discarded.
  - `NoiseTraffic` gains `live: Option<(String, u32)>` (entity, changes per second, numeric random walk). `xtask bench` uses `NOISE_LIVE = (50, 200)` and `live = ("sensor.bench_live_temp", 1)` for `idle-live`; `gen_house` gives the ground floor's first room `climate.temperature = Entity("sensor.bench_live_temp")`.
  - `budgets.toml`: `idle_live_frames_per_s = 1.0` and `idle_live_cpu_percent = 2.0` for `zimaboard`, `pi5`, `pi4` (new budgets, nothing loosened). Comment above `tap_to_present_p95_ms`: "optimistic local redraw (tap → next frame). `tap_to_confirmed_p95_ms` is report-only: tap → HA-confirmed state, including the hub and HA round trip (review M11)."
- [ ] **Step 1: Failing tests** (`ui/tests/redraw.rs` plus `ui::app::state` tests):
  - `unbound_noise_never_redraws`: 500 changes on `sensor.noise_*` → `on_server_msgs` returns `false` every time; `next_wake_ms()` is `None`.
  - `numeric_badge_refreshes_once_per_second`: a visible numeric binding changes at t = 0, 100, 900, 1 500 ms → `Now` for the first (no frame drawn yet in the window), then one due wake at 1 000 and one at 2 000; never two frames less than 1 000 ms apart.
  - `flips_are_never_throttled`: the same entity goes `21.5` → `unavailable` 200 ms after a frame → `Now`; a light `on` → `off` → `Now`.
  - `coalesced_into_one_frame`: 30 discrete changes on bound visible entities between two frames → one `request_redraw` per wake, one frame applies all 30.
  - `hidden_changes_apply_at_the_next_frame` (review focus 1): a lamp on floor 1 changes while floor 0 is active → no redraw; switching to floor 1 draws a frame whose instance changes contain the lamp's new look.
  - `when_active_overlay_appears_on_the_flip` (review focus 2): a `WhenActive` test overlay on `media_player.x`, idle → hidden; `playing` → `Now` and the next `OverlaySet::update` places it.
  - `dashboard_cadence_is_five_seconds`: only `Vis::DASHBOARD` visible → due at `last_frame + 5_000`.
  - `core::metrics::tests::confirm_probe_records_round_trip`.
  - `app::bench` (shortened `BenchTiming`, lavapipe in CI): `idle_live_draws_at_most_one_frame_per_second` with `NoiseTraffic { changes_per_sec: 50, entity_count: 200, live: Some(("sensor.bench_live_temp", 1)) }` over 5 s → `idle_frames ≤ 5`.
  - `xtask::budget::tests::idle_live_rows_and_report_only_confirm`: an `idle-live` report produces the two rows; a `toggle` report with `tap_to_confirmed_p95_ms` produces a row with `limit: None` that never fails.
- [ ] **Step 2: Run** `cargo test -p floorlight-ui -p floorlight-core -p floorlight-app -p xtask`. Expected: FAIL.
- [ ] **Step 3: Implement** as in Interfaces. Keep `last_state` as `Arc<str>` clones (no allocation per change). Existing tests that relied on `bind_entities` move to `policy.bind`.
- [ ] **Step 4: Run** the trio, the wasm checks, `cargo xtask bench --scenario idle-live --venue mac` and `cargo xtask bench --scenario toggle --venue mac` (and `--remote`). Expected: PASS; note `frames_per_s`, CPU and `tap_to_confirmed_p95_ms` in the PR.
- [ ] **Step 5: Commit.** `feat(ui): redraw only for visible bindings and throttle numeric values`
- [ ] **Step 6: 🧪 ZimaBoard.** The `Bench (ZimaBoard)` job runs `idle-live` on the PR. Copy its `frames_per_s` and `cpu_percent` into the PR. If either budget is missed, report the numbers to the owner with a profile (`perf record` on the runner, if allowed) and do not loosen anything (CLAUDE.md).

### Task 4.1.3: Room labels and climate badges (P4.1.3)

**Files:**
- Create: `crates/ui/src/overlay/{room.rs, climate.rs, format.rs}`, `crates/ui/tests/climate.rs`
- Modify: `crates/house/src/{model.rs, rooms.rs}`, `crates/house/tests/model.rs`, `crates/ui/src/overlay/mod.rs`, `crates/ui/src/editor/mod.rs` (room form: climate entities), `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Consumes: `OverlayWidget`, `RedrawPolicy::bind` (`Class::Numeric`), the entity picker (`Editor::show_picker`).
- Produces:
  - `house::RoomClimate` gains `co2: Option<Entity>` and `values: Vec<Entity>` (generic numeric sensors), both optional in RON.
  - `house::rooms::label_point(floor: &Floor, room: &Room) -> Option<Vec2>`: the area centroid if it lies inside the room, otherwise the inside point of a 16 × 16 grid over the room bounds that is farthest from every edge (L-shaped rooms).
  - `ui::overlay::room::RoomLabel` (priority 10, `Normal`, `needs_zoom() == true`), anchored at `label_point` on the floor's elevation + 0.05 m.
  - `ui::overlay::climate::ClimateBadge` (priority 20, `Normal`; `Important` when CO₂ ≥ 1 400 ppm), one per room with a climate binding, anchored 0.25 m above the label point; shows temperature, humidity, CO₂ and each generic value on one line each.
  - `ui::overlay::format::{ValueKind { Temperature, Humidity, Co2, Generic }, format_value(out: &mut String, state: &EntityState, kind: ValueKind, lang: &str)}`: decimals 1 / 0 / 0 / up to 2 with trailing zeros trimmed; the unit from `unit_of_measurement` (fallback °C, %, ppm, none); decimal comma for `de`; `unavailable`, `unknown`, empty or non-finite → `–`. Writes into a reused `String`.
  - The editor's room prompt gains entity fields for temperature, humidity, CO₂ and a "+ value" list (picker with domain `sensor`).
- [ ] **Step 1: Failing tests.**
  - `house/tests/model.rs::schema1_files_without_phase4_fields_load`: every file in `examples/houses/` loads, and `to_ron_string` of a house without the new fields is byte-identical to before (no new keys written).
  - `house::rooms::tests::label_point_of_an_l_room_is_inside`.
  - `ui/tests/climate.rs`:
    - `formats_follow_locale_and_unit`: `21.456 °C` → en `21.5 °C`, de `21,5 °C`; humidity `48.6` → `49 %`; CO₂ `812.0` → `812 ppm`; generic `3.10 kW` → `3.1 kW`.
    - `unavailable_shows_a_dash` (review focus 5): `unavailable`, `unknown`, `""`, `"NaN"` → `–`.
    - `label_appears_only_when_close`: camera distance 15 m with the default 12 m → no label; 10 m → label.
    - `badge_binds_numeric`: building the set binds all climate entities with `Class::Numeric`.
- [ ] **Step 2: Run** `cargo test -p floorlight-house -p floorlight-ui`. Expected: FAIL.
- [ ] **Step 3: Implement.** Register both widgets in `OverlaySet::from_house`.
- [ ] **Step 4: Run** the trio and the wasm checks. Expected: PASS. Manual: `cargo run -- --house examples/houses/devices.ron` with `cargo xtask mock-ha`; zoom in and out, switch floors, check the badges in German and English; the same in Chrome via `cargo xtask web-build --dev` (Chrome DevTools tools). Record in the PR.
- [ ] **Step 5: Commit.** `feat(ui): show room labels and climate badges`

### Task 4.1.4: Heatmap (P4.1.4) · 👤

**Files:**
- Create: `crates/render/src/heat.rs`, `crates/ui/src/heat.rs`, `crates/render/tests/snapshots/heatmap_temperature.{lavapipe,metal}.png`
- Modify: `crates/render/src/{lib.rs, renderer.rs, shaders/*.wgsl}`, `crates/render/tests/snapshots.rs`, `crates/ui/src/app/{shell.rs, state.rs}`, `crates/ui/src/lib.rs`, `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Consumes: room climate bindings (Task 4.1.3), `Renderer::set_house`, `slot_layout`, `MAX_ASSET_TEXTURE`, `RedrawPolicy` (`Class::Numeric`, visible only while the heatmap is on).
- Produces:
  ```rust
  // render::heat (wasm-clean, CPU side)
  pub const HEAT_MAX_TEXELS: u32 = 512;
  #[derive(Clone, Copy, PartialEq, Eq, Debug)]
  pub enum HeatValue { Temperature, Humidity, Co2 }
  impl HeatValue { pub fn scale(self) -> (f32, f32) }   // (16, 28), (30, 70), (400, 1600)
  pub struct HeatField { /* origin, texel size, (w, h) ≤ 512, layers, Vec<[u8; 2]> per layer */ }
  impl HeatField {
      pub fn for_house(house: &House) -> Self;                      // texel = longest side / 512, layer per floor (≤ 8)
      pub fn set_room(&mut self, floor: usize, room: &Room, nodes: &BTreeMap<NodeId,(f32,f32)>, value: Option<f32>, scale: (f32, f32));
      pub fn take_dirty_layers(&mut self, out: &mut Vec<u32>);
  }
  impl Renderer {
      pub fn set_heat_field(&mut self, gpu: &GpuContext, field: Option<&HeatField>); // uploads dirty layers only
  }
  ```
  - Texel channels: R = value normalised to the scale (clamped), G = coverage (255 inside a room with a value, 0 otherwise). Rooms without a value or with a non-numeric state stay 0 coverage (review focus 5). Rasterising uses `house::rooms::contains` per texel centre over the room's bounds only.
  - Shader: the floor faces (the wall pipeline's floor slots) sample the `texture_2d_array<f32>` with linear filtering at `(world.xy − origin) / extent`, map R through a fixed 5-stop ramp (blue → cyan → green → yellow → red) and mix it into the floor colour by `0.55 × coverage`. One bind group, a 1 × 1 empty array when off. Check the inter-stage variable count stays ≤ 15 (`limits.rs`).
  - `ui::heat::{heat_menu(ctx, i18n, prefs) -> Option<Option<HeatValue>>, legend(ctx, i18n, value)}`: a toggle with the value choice in the viewer toolbar and a legend bar with min, mid and max in locale format. The choice is stored in `DevicePrefs::heatmap`.
  - The shell rebuilds the affected room texels when a bound climate value is applied in a frame (the numeric cadence from Task 4.1.2 applies), never per frame.
- [ ] **Step 1: Failing tests.**
  - `render::heat::tests::field_is_bounded`: a 60 m × 10 m house gives 512 × 86 texels; a 3 m house gives ≤ 512 and at least 1 texel per 0.1 m.
  - `render::heat::tests::unavailable_room_is_uncovered` (review focus 5).
  - `render::heat::tests::values_clamp_to_the_scale`: 10 °C → R = 0, 40 °C → R = 255.
  - `render/tests/snapshots.rs::heatmap_temperature`: `examples/houses/minimal.ron` with two rooms at 17 °C and 27 °C → compare with the stored snapshot (existing tolerance, `check()`).
  - `ui::heat::tests::legend_uses_the_locale`: de shows `16 °C`, `22 °C`, `28 °C`.
  - `alloc_orbit.rs` still 0 with the heatmap on.
- [ ] **Step 2: Run** `cargo test -p floorlight-render --features offscreen --test snapshots heatmap` and `cargo test -p floorlight-render -p floorlight-ui`. Expected: FAIL.
- [ ] **Step 3: Implement.** Store the new snapshot (`UPDATE_SNAPSHOTS=1`, as in phase 2) and look at it before committing.
- [ ] **Step 4: Run** the trio, the wasm checks (WebGL2 supports `Rg8Unorm` arrays with linear filtering) and a manual Chrome check with WebGPU and WebGL2. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(render): tint room floors with a per-floor heat field`
- [ ] **Step 6: 👤 Owner checkpoint** (PR section and "Pending owner checkpoints"):
  - on the Mac, against the real HA: `floorlight` with your house, turn on Heatmap → Temperature, then Humidity and CO₂; check that the colours read well on Blueprint dark, the legend is clear, and rooms without sensors stay neutral;
  - attach screenshots of all three values; say whether the tint strength (0.55) or the ramp should change.

## WP4.2 Media · branch `wp/4.2-media`

### Task 4.2.1: Media card (P4.2.1) · 👤

**Files:**
- Create: `crates/ui/src/devices/media.rs`, `crates/ui/src/overlay/{media.rs, artwork.rs}`, `crates/app/src/artwork.rs`, `crates/ui/tests/media.rs`, `crates/app/tests/artwork.rs`
- Modify: `crates/protocol/src/msg.rs`, `crates/core/src/core.rs` (`Core::entity`), `crates/hub/src/{fanout.rs, roles.rs}`, `crates/app/src/io_thread.rs`, `crates/ui/src/devices/mod.rs` (`builtin` registers `Media` before `OnOff`), `crates/ui/src/app/state.rs`, `crates/testkit/src/mock_ha.rs` (HTTP route for artwork), `Cargo.toml`, `crates/app/Cargo.toml`, `docs/decisions/0031-…md` (addenda 13, 14 — after Q2)

**Interfaces:**
- Consumes: `DeviceKind`, `PanelCtx`, `Throttle` + `SLIDER_MIN_INTERVAL_MS`, `OverlayWidget`, `Fanout::send_to`, the M1 pattern for work outside the loop (results through `select!`).
- Produces:
  - `ClientMsg::GetArtwork { entity: EntityRef }` (any role) and `ServerMsg::Artwork { entity: EntityRef, key: u64, size: (u16, u16), rgba: Vec<u8> }` (empty `rgba` = not available). `key` = FNV-1a 64 of the `entity_picture` string, computed on both sides with `protocol::artwork_key(url: &str) -> u64`.
  - `Core::entity(&self, id: &EntityRef) -> Option<&EntityState>`.
  - `app::artwork::Artwork` on the I/O thread:
    ```rust
    pub fn new(ha_http_base: Option<String>, token: Token) -> Self;   // from the ws URL: ws→http, wss→https, path dropped
    pub fn request(&mut self, session: SessionId, entity: &EntityRef, core: &Core) -> Option<ServerMsg>; // cache hit → reply now
    pub fn on_fetched(&mut self, key: u64, result: Result<Rgba256, String>) -> Vec<(SessionId, ServerMsg)>;
    ```
    - URL rule (review focus 3): a relative `entity_picture` starting with `/` is fetched from the HA base **with** `Authorization: Bearer`; an absolute `https://` URL is fetched **without** credentials; anything else is refused.
    - The fetch runs in `spawn_blocking` (ureq, timeout 5 s, body ≤ 4 MiB, the same trust roots as the HA WebSocket), decodes PNG or JPEG (`image`), fits into 256 × 256 keeping the aspect (Triangle filter, transparent letterbox) and returns through an `mpsc` into the I/O loop's `select!`. At most 2 fetches run at once; requests for the same key share one fetch; LRU 16 entries; failures are cached for 60 s.
  - `ui::devices::Media` (`id = "media"`, matches domain `media_player`): `visual` glows (emissive accent) while `playing`; `on_tap` → `media_player.media_play_pause` with the optimistic state `playing` ↔ `paused`; `panel`: artwork, title, artist, play/pause, previous, next, volume slider (throttled, final value always sent, optimistic `volume_level`), source combo box from `source_list` (`media_player.select_source`). Controls only for what `supported_features` allows (bits per HA: PAUSE 1, VOLUME_SET 4, PREVIOUS 16, NEXT 32, SELECT_SOURCE 2048, PLAY 16384).
  - `ui::overlay::media::MediaCard` (priority 50; `Important` while `playing`; `active` = `playing` or `paused`; visibility from the object's `OverlayPrefs`): 220 × 72 px card with 56 px artwork, title and artist (elided), play/pause and a volume slider **on the card**; a tap on the card body opens the panel (`open_panel`).
  - `ui::overlay::artwork::ArtworkCache`: LRU 16 of `egui::TextureHandle` by `key`; requests `GetArtwork` once per key while a card or panel with that key is shown; `AppState` stores incoming `Artwork` messages for it (like `Devices`).
- [ ] **Step 1: ADR addenda 13 and 14 (after Q2).** `ureq` (pin the current 3.x; `default-features = false`, features `rustls` without a bundled provider if available so that `ring` is reused, check with `cargo tree -d`), `image` runtime (`default-features = false`, `png`, `jpeg`). Record the `cargo tree -d -p floorlight-app` result.
- [ ] **Step 2: Failing tests.**
  - `ui/tests/media.rs`:
    - `tap_toggles_play_pause_optimistically`.
    - `controls_follow_supported_features`: `supported_features = 4 | 1` → volume and pause only.
    - `volume_is_rate_limited_and_final_value_sent`: drag over 300 ms with 30 values → ≤ 4 commands, the last carries the final value.
    - `card_is_important_while_playing_and_hidden_when_idle_if_when_active`.
  - `app/tests/artwork.rs` (MockHa with an HTTP route serving a 600 × 300 PNG and a JPEG):
    - `relative_picture_uses_the_token_and_is_scaled`: reply is 256 × 128 (letterboxed into 256²: `size == (256, 256)` with transparent rows), the mock saw `Authorization: Bearer mock-token`.
    - `absolute_picture_is_fetched_without_token` (an `https` mock with the test CA; the request has no `Authorization`).
    - `foreign_scheme_is_refused`: `http://192.0.2.1/x.png` absolute, `file:///etc/passwd`, `javascript:` → empty reply, no request sent.
    - `bad_body_is_empty_and_cached`: truncated PNG and a 5 MiB body → empty reply; a second request within 60 s does not fetch again.
    - `fetch_does_not_block_the_loop`: the mock delays the image by 3 s; a `Command` sent meanwhile gets its `CommandResult` within 200 ms.
    - `two_sessions_share_one_fetch`.
  - `hub/tests/fanout.rs::viewer_may_ask_for_artwork`.
- [ ] **Step 3: Run** `cargo test -p floorlight-ui --test media` and `cargo test -p floorlight-app --test artwork`. Expected: FAIL.
- [ ] **Step 4: Implement** as in Interfaces.
- [ ] **Step 5: Run** the trio and the wasm checks. Expected: PASS.
- [ ] **Step 6: Commit.** `feat(ui): add the media card with artwork from the core host`
- [ ] **Step 7: 👤 Owner checkpoint:**
  - on the Mac with your real HA (`floorlight`, standalone): assign an object to each of the Apple TV, the TV and a Sonos player (editor → object → entity), set its overlay to "when active";
  - play something on each: the card appears, title/artist/artwork are right, play/pause and volume on the card work, the panel's previous/next/source work;
  - the same on the iPhone or iPad through the ZimaBoard hub (web client) — artwork comes from the hub, never directly from HA;
  - report anything wrong and screenshots of the cards.

### Task 4.2.2: Sonos groups (P4.2.2) · 👤

**Files:**
- Modify: `crates/ui/src/devices/media.rs`, `crates/ui/src/overlay/media.rs`, `crates/ui/tests/media.rs`, `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Consumes: `Media::panel`, `Replica::view`, the replica's entity iteration (`AppState::entities` is admin-only, so the candidates come from the replica: every `media_player.*` whose state has a `group_members` attribute).
- Produces:
  - `ui::devices::media::{group_of(state: &EntityState) -> &[AttrValue], join_command(leader: &EntityRef, members: &[EntityRef]) -> Command, unjoin_command(member: &EntityRef) -> Command}`. Join: `media_player.join` on the leader with `group_members: [ids]`; unjoin: `media_player.unjoin` on the member. No optimistic patch (HA reports the new `group_members` on every member).
  - The panel's "Group" section lists the candidates with checkboxes; checking adds a member through `join`, unchecking sends `unjoin` for it.
  - Every member's card shows a group mark with the member count and the leader's name (`group_members[0]`, its `friendly_name`).
- [ ] **Step 1: Failing tests** (`ui/tests/media.rs`):
  - `join_builds_the_service_call`: leader `media_player.kitchen`, members `[living]` → `CallService { domain: "media_player", service: "join", target: kitchen, data: [("group_members", List([Str("media_player.living")]))] }`.
  - `unjoin_targets_the_member`.
  - `grouped_state_on_every_member`: three players with the same `group_members` → each card reports `Grouped { count: 3, leader: "Kitchen" }`.
  - `players_without_group_members_are_not_candidates`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the trio and the wasm checks. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ui): join and unjoin Sonos groups from the media panel`
- [ ] **Step 6: 👤 Owner checkpoint:** with two or more real Sonos players: group them from the panel, check the mark on every member's card, play on the group, ungroup one; report what HA did and what floorlight showed (timing too).

### Task 4.2.3: Apple TV remote (P4.2.3) · 👤

**Files:**
- Modify: `crates/house/src/model.rs` (`Object.remote`), `crates/ui/src/devices/media.rs`, `crates/ui/src/editor/mod.rs` (object form: "Remote" entity field, picker filtered to `remote`), `crates/ui/tests/media.rs`, `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Consumes: `Media::panel`, `PanelCtx` (gains `object_remote: Option<&'a EntityRef>`, filled by the shell from the object).
- Produces:
  - `house::Object.remote: Option<Entity>` (optional in RON).
  - `ui::devices::media::sibling_remote(replica: &Replica, media: &EntityRef, explicit: Option<&EntityRef>) -> Option<EntityRef>`: the explicit one if it exists in the replica, else `remote.<object_id of the media player>` if it exists (the HA Apple TV integration names both after the device), else `None`. Device-registry matching is not used at runtime because the registry is admin-only (D8).
  - Remote pad in the panel when a sibling exists: d-pad (`up`, `down`, `left`, `right`), `select`, `menu`, `home`, `play_pause`. Each button → `remote.send_command` on the remote entity with `command: "<name>"`; no optimistic patch; disabled while disconnected.
- [ ] **Step 1: Failing tests** (`ui/tests/media.rs`): `explicit_remote_wins`, `same_object_id_is_found`, `no_remote_no_pad`, `pad_sends_remote_commands` (each button's `CallService` with `domain: "remote"`, `service: "send_command"`, `command` as listed).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the trio and the wasm checks. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ui): add an Apple TV remote pad to the media panel`
- [ ] **Step 6: 👤 Owner checkpoint:** with the real Apple TV: open its panel (long press or right click), navigate the menu with the d-pad, select, menu, home and play/pause; if the remote is not found automatically, assign it in the editor and say which entity ids HA uses.

## WP4.3 Weather station and HydroNode · branch `wp/4.3-station`

### Task 4.3.1: Station widget (P4.3.1)

**Files:**
- Create: `crates/ui/src/overlay/station.rs`, `crates/ui/src/profiles/mod.rs`, `crates/ui/tests/station.rs`
- Modify: `crates/house/src/model.rs` (`SensorKind::Station`, `Object.station`), `crates/protocol/src/msg.rs` (`EntityInfo.device_id`), `crates/ha/src/client.rs` (`registry_infos`), `crates/core/src/core.rs` (`on_entity_list` for the states fallback), `crates/ui/src/editor/{mod.rs, picker.rs}`, `crates/ui/src/overlay/mod.rs`, `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Consumes: `OverlayWidget`, `format_value`, the entity picker and `ListSource { Registry, States }`.
- Produces:
  - `protocol::EntityInfo` gains `device_id: Option<Box<str>>` (filled from the registry's `device_id`; `None` on the states fallback).
  - `house::StationBinding { device: Option<Box<str>>, entities: Vec<Entity>, shown: Vec<Entity>, profile: Option<Box<str>> }` in `Object.station: Option<StationBinding>`. `entities` = every entity of the device (or the manual list), so profiles find their special entities; `shown` = the values the user picked, in display order. The object kind is `Sensor(SensorKind::Station)`; it may be placed anywhere, including outside the walls (outdoors).
  - `ui::editor::picker::station_entities(list: &[EntityInfo], device_id: &str) -> Vec<EntityRef>` (sorted by name) and a "Bind station" form: with `ListSource::Registry` a device list (grouped by `device_id`, named by `device`), then checkboxes and up/down buttons for `shown`; with `ListSource::States` a manual multi-select of entities.
  - `ui::profiles::WidgetProfile`:
    ```rust
    pub trait WidgetProfile: Send + Sync {
        fn id(&self) -> &'static str;
        fn matches(&self, entities: &[EntityRef]) -> bool;
        fn accent(&self, replica: &Replica, b: &StationBinding) -> Option<egui::Color32> { None }
        fn badge(&self, replica: &Replica, b: &StationBinding) -> Option<Badge> { None } // Badge { count: u32, severity: Severity }
        fn importance(&self, replica: &Replica, b: &StationBinding) -> Importance { Importance::Normal }
        fn panel(&self, ui: &mut egui::Ui, ctx: &mut ProfileCtx<'_>) {}
        fn events(&self) -> &'static [&'static str] { &[] }
    }
    pub struct ProfileRegistry; // builtin() is empty in this task; HydroNode registers in 4.3.2
    ```
  - `ui::overlay::station::StationWidget` (priority 40): the `shown` values, current state only (never forecast attributes), with `format_value` (`ValueKind` from `device_class`: temperature, humidity, carbon_dioxide, else generic); a profile badge and accent if a profile matches; a tap opens the station panel (all `entities` with values, then the profile's panel).
- [ ] **Step 1: Failing tests.**
  - `ha::client::tests::registry_carries_device_ids`.
  - `ui/tests/station.rs`:
    - `device_binding_lists_its_entities_sorted`.
    - `states_fallback_offers_the_manual_list`.
    - `shown_order_is_kept`: `shown = [wind, temp]` → the widget's lines are wind, then temperature.
    - `only_current_values`: a `weather.*` entity with a `forecast` attribute shows only its state and current attributes.
    - `outdoor_station_is_placed_outside_the_walls`: an object at a point outside every room is valid (`validate` passes) and gets an overlay.
  - `house/tests/model.rs::station_binding_roundtrips`.
- [ ] **Step 2: Run** `cargo test -p floorlight-ha -p floorlight-house -p floorlight-ui`. Expected: FAIL.
- [ ] **Step 3: Implement.** Station values bind with `Class::Numeric`; the profile's badge entities bind `Class::Discrete`.
- [ ] **Step 4: Run** the trio and the wasm checks. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ui): add the station widget bound to an HA device or an entity list`

### Task 4.3.2: HydroNode profile (P4.3.2) · 👤

**Files:**
- Create: `crates/ui/src/profiles/hydronode.rs`, `crates/ui/tests/hydronode.rs`, `xtask/src/capture.rs`, `crates/testkit/fixtures/hydronode/synthetic.json`, `crates/testkit/fixtures/hydronode/README.md`
- Modify: `crates/ha/src/{client.rs, wire.rs}`, `crates/protocol/src/msg.rs`, `crates/core/src/{core.rs, replica.rs}`, `crates/hub/src/fanout.rs`, `crates/app/src/io_thread.rs`, `crates/testkit/src/{mock_ha.rs, scenario.rs, lib.rs}`, `xtask/src/main.rs`, `crates/ui/i18n/{en,de}/main.ftl`, `docs/SPEC.md` §16 (only for deviations found in the real fixtures)

**Interfaces:**
- Consumes: `WidgetProfile`, `StationBinding`, `HaClient`, `Core::on_ha`.
- Produces:
  - `ha::wire::subscribe_events(id: u32, event_type: &str) -> String`; `HaClient` subscribes to each of `ha::client::SUBSCRIBED_EVENTS = ["hydronode_incident", "hydronode_analysis"]` after `subscribe_entities` (and again after every reconnect); `Outputs.events: Vec<HaEvent>`.
  - `protocol::HaEvent { event_type: Box<str>, time_s: f64, data: AttrValue }`; `ServerMsg::HaEvent(HaEvent)` (a broadcast; `HaEvents` gains `events: &[HaEvent]`, and `Core::on_ha` forwards only types in `SUBSCRIBED_EVENTS`).
  - `Replica::events(&self) -> impl Iterator<Item = &HaEvent>`: the last 32 events, newest first (a fixed ring).
  - `ui::profiles::hydronode::HydroNode` (`id = "hydronode"`, matches when `entities` contain one id ending in `_incidents_open`):
    - badge: count = state of `*_incidents_open`; severity = the highest `severity` in its `incidents` attribute, ordered `none < info < warning < high < critical`; colours grey, blue, amber, orange, red; `Important` from `warning` up;
    - accent: the `band` attribute of the first `*_air_quality_index` entity → colour table (`good` green, `moderate` yellow, `unhealthy_for_sensitive_groups` orange, `unhealthy` red, `very_unhealthy` purple, `hazardous` maroon, unknown → none), confirmed or corrected from the fixtures;
    - panel: per `*_analysis` entity the `summary`, `findings`, `recommendations` and `generated_at`; the open incidents with `sensor_name`, `category`, `severity`, `since`; the newest `hydronode_analysis` / `hydronode_incident` event for this station (`stationId`) on top, marked "live".
  - `cargo xtask capture-ha --entities <glob>[,<glob>…] [--events <type>,…] [--minutes <n>] --out <file>`: connects with `FLOORLIGHT_HA_URL` and the token from `credentials.toml` (or `FLOORLIGHT_CREDENTIALS`), writes the matching states and the events seen within `--minutes` (default 10) as JSON. Redaction: drops `entity_picture`, `access_token`, `token`; replaces IPv4/IPv6 addresses, e-mail addresses, URLs and MAC addresses with placeholders; keeps entity ids. It prints a reminder to read the file before committing. Default globs: `sensor.*hydronode*`, `binary_sensor.*hydronode*`; the owner adds the station's own prefix if the ids do not contain "hydronode" (SPEC §16: names follow "<Station> <Title>").
  - `testkit::fixtures::hydronode(name: &str) -> Scenario` (states + an event script); `MockHaHandle::fire_event(event_type: &str, data: serde_json::Value)`.
- [ ] **Step 1: Synthetic fixture first.** Write `synthetic.json` strictly from SPEC §16 (one station, two sensors, one open `high` incident, one analysis, AQI 42 band `good`).
- [ ] **Step 2: Failing tests.**
  - `ha::client::tests::subscribes_to_hydronode_events_after_reconnect`.
  - `core::core::tests::only_whitelisted_events_are_forwarded`: `state_changed` and `call_service` events are dropped.
  - `ui/tests/hydronode.rs` (synthetic fixture through `MockHa` → I/O thread → replica):
    - `badge_shows_count_and_highest_severity`: 1, `high`, orange.
    - `aqi_band_sets_the_accent`.
    - `panel_lists_summary_findings_and_recommendations`.
    - `live_event_reaches_the_panel_in_the_next_frame`: `fire_event("hydronode_analysis", …)` → `on_server_msgs` returns `true` while the station widget is visible.
    - `unknown_severity_and_band_are_neutral`.
  - `xtask::capture::tests::redacts_addresses_and_tokens`: a sample with `192.168.1.20`, `fd00::1`, `a@b.example`, `https://x.example/y`, `access_token` → none of them in the output.
- [ ] **Step 3: Run** `cargo test -p floorlight-ha -p floorlight-core -p floorlight-ui -p xtask`. Expected: FAIL.
- [ ] **Step 4: Implement.**
- [ ] **Step 5: Run** the trio and the wasm checks. Expected: PASS.
- [ ] **Step 6: Commit.** `feat(ui): add the HydroNode station profile with live events`
- [ ] **Step 7: 👤 Owner checkpoint** (needs the owner's HA with the HydroNode integration):
  - on the Mac: `FLOORLIGHT_HA_URL=wss://<your-ha>/api/websocket cargo xtask capture-ha --entities 'sensor.*hydronode*,binary_sensor.*hydronode*,sensor.<station>_*' --events hydronode_incident,hydronode_analysis --minutes 15 --out /tmp/hydronode.json`;
  - read the file and send it (PR comment or chat); the session adds it as `crates/testkit/fixtures/hydronode/owner-<date>.json`, adds a test that runs the profile against it, and updates SPEC §16 for every deviation in the same PR;
  - then bind your station in the editor (Bind station → your HydroNode device), check badge colour, AQI accent and the panel text against the HydroNode app.

## WP4.4 Server dashboards · branch `wp/4.4-dashboards`

### Task 4.4.1: DataSource trait, HA source and history buffers (P4.4.1)

**Files:**
- Create: `crates/core/src/history.rs`, `crates/core/tests/history.rs`, `crates/sources/src/ha.rs`, `crates/sources/tests/ha_source.rs`
- Modify: `crates/core/src/lib.rs`, `crates/core/tests/alloc.rs`, `crates/sources/src/lib.rs`, `crates/sources/Cargo.toml` (`floorlight-protocol`), `.github/workflows/ci.yml` (wasm check already lists `sources`; keep it)

**Interfaces:**
- Consumes: `EntityDiff`, `EntityState`, `EntityRef`.
- Produces:
  ```rust
  // core::history (sans-io, wasm-clean; time is Unix seconds from the entity's `last_updated`)
  pub const MINUTES: usize = 1_440;
  pub const MAX_SERIES: usize = 256;
  pub const HISTORY_CAP_BYTES: usize = /* per Q1: 3 * 1024 * 1024 (option B/C) or 4_718_592 (option A) */;
  #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] pub struct SeriesId(pub u16);
  #[derive(Clone, Copy, PartialEq, Debug)] pub struct Bucket { pub min: f32, pub avg: f32, pub max: f32 } // avg NaN = empty
  #[derive(Debug, PartialEq, Eq)] pub enum HistoryError { Full }
  pub struct HistoryStore { /* per series: Box<[Bucket; MINUTES]> ring, head minute, live accumulator (sum f64, n u32) */ }
  impl HistoryStore {
      pub fn new() -> Self;
      pub fn bind(&mut self, id: &EntityRef) -> Result<SeriesId, HistoryError>; // idempotent
      pub fn unbind(&mut self, id: &EntityRef);
      pub fn series(&self, id: &EntityRef) -> Option<SeriesId>;
      pub fn record(&mut self, s: SeriesId, t_unix_s: f64, v: f32);          // live; no allocation
      pub fn backfill(&mut self, s: SeriesId, points: &[(f64, f32)]);         // fills only empty buckets
      pub fn buckets(&self, s: SeriesId) -> (u32, impl Iterator<Item = Bucket> + '_); // (end minute, oldest → newest)
      pub fn revision(&self, s: SeriesId) -> u32;                             // bumps on every change (chart caches)
      pub fn heap_bytes(&self) -> usize;
      pub fn export(&self, s: SeriesId) -> SeriesHistory;                     // for the protocol (Task 4.4.2)
      pub fn import(&mut self, h: &SeriesHistory);
  }
  // sources (wasm-clean)
  #[derive(Clone, Copy, Debug, PartialEq)] pub struct Sample { pub series: SeriesId, pub t_s: f64, pub value: f32 }
  pub trait DataSource {
      fn source(&self) -> SourceId;
      fn series(&self) -> &[(SeriesId, EntityRef)];
      /// Push sources hand over what arrived; poll sources fetch when due. Returns when to call again.
      fn poll_or_push(&mut self, now_ms: u64, out: &mut Vec<Sample>) -> Option<u64>;
  }
  pub struct HaEntitySource { /* bound entities → SeriesId, pending samples */ }
  impl HaEntitySource {
      pub fn new(source: SourceId) -> Self;
      pub fn bind(&mut self, store: &mut HistoryStore, ids: &[EntityRef]) -> usize; // returns how many were refused (Full)
      pub fn on_diffs(&mut self, diffs: &[EntityDiff]);                    // the existing connection pushes
      pub fn on_snapshot(&mut self, entities: &[(EntityRef, EntityState)]);
  }
  impl DataSource for HaEntitySource { /* poll_or_push drains pending, returns None */ }
  pub fn feed(source: &mut dyn DataSource, store: &mut HistoryStore, now_ms: u64, scratch: &mut Vec<Sample>);
  ```
  - Bucketing: minute = `floor(t_s / 60)`. A sample older than `head − 1 439` is dropped; a sample more than 120 s in the future of the newest seen `last_updated` is clamped to that minute (review focus 4). Advancing the head clears the skipped buckets. Non-finite values are skipped (review focus 5). A state that does not parse as `f32` is skipped.
  - Memory: a series' ring is allocated once in `bind` (1 440 × 12 B) and reused after `unbind`; `HistoryStore::new` reserves the series table for `MAX_SERIES`.
- [ ] **Step 1: Failing tests** (`core/tests/history.rs`, `sources/tests/ha_source.rs`):
  - `buckets_hold_min_avg_max`: samples 1, 3, 2 in one minute → `{1, 2, 3}`.
  - `ring_wraps_after_24h`: 1 441 minutes of samples → 1 440 buckets, the oldest dropped.
  - `cap_is_asserted`: bind 256 series and fill them → `heap_bytes() ≤ HISTORY_CAP_BYTES`, and a dhat measurement of the same run stays under it; the 257th `bind` → `Err(Full)` (review focus 4).
  - `old_future_and_nan_samples` (review focus 4 and 5): a 25 h old sample is dropped, a +1 h sample is clamped, `NaN` and `unavailable` leave the bucket empty.
  - `backfill_never_overwrites_live`.
  - `alloc.rs::history_record_is_allocation_free`: 10 000 `record` calls on bound series → 0 allocations.
  - `ha_source_pushes_numeric_changes_only`: a diff stream with `on`/`off`, `21.5`, `unavailable` → one `Sample`.
  - `nothing_touches_the_disk`: the crate has no `std::fs` (static check in the test: `include_str!` of the sources and assert no `std::fs`).
- [ ] **Step 2: Run** `cargo test -p floorlight-core -p floorlight-sources`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the trio and `cargo check -p floorlight-core -p floorlight-sources --target wasm32-unknown-unknown`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(sources): add the DataSource trait, the HA entity source and 24 h history buffers`

### Task 4.4.2: Backfill from the HA recorder (P4.4.2)

**Files:**
- Create: `crates/ha/src/time.rs`, `crates/sources/src/backfill.rs`, `crates/app/src/history_host.rs`, `crates/app/tests/history.rs`
- Modify: `crates/ha/src/{client.rs, wire.rs, lib.rs}`, `crates/protocol/src/msg.rs`, `crates/core/src/replica.rs`, `crates/hub/src/{fanout.rs, roles.rs}`, `crates/app/src/io_thread.rs`, `crates/testkit/src/{scenario.rs, mock_ha.rs}`

**Interfaces:**
- Consumes: `HistoryStore`, `HaEntitySource`, `feed` (Task 4.4.1), `HaClient::handle`, `Fanout::send_to`.
- Produces:
  - `ha::time::iso8601_utc(unix_s: i64) -> String` (civil-from-days, `2026-11-29T12:00:00+00:00`).
  - `ha::client::Input::History { req: u32, entities: &'a [EntityRef], start_unix_s: i64, end_unix_s: i64, now_ms: u64 }` → one `history/history_during_period` frame with `minimal_response: true`, `no_attributes: true`, `significant_changes_only: false`. `Outputs.history: Option<(u32, Result<Vec<(EntityRef, Vec<(f64, f32)>)>, Box<str>>)>`, parsed from the compressed rows (`s`, `lu`; non-numeric `s` skipped). `HISTORY_TIMEOUT_MS = 30_000`; a timeout yields `Err("timeout")`.
  - `sources::backfill::Backfill`:
    ```rust
    pub const BATCH: usize = 20; pub const BATCH_TIMEOUT_MS: u64 = 30_000; pub const TOTAL_MS: u64 = 120_000;
    pub fn start(&mut self, series: &[EntityRef], now_ms: u64, now_unix_s: i64);   // on start and on every reconnect
    pub fn next_request(&mut self, now_ms: u64) -> Option<(u32, Vec<EntityRef>, i64, i64)>; // one in flight
    pub fn on_result(&mut self, req: u32, r: Result<Vec<(EntityRef, Vec<(f64, f32)>)>, Box<str>>, store: &mut HistoryStore);
    pub fn is_done(&self) -> bool;
    ```
    A failed or timed-out batch is skipped (its buffers stay empty), never retried in the same run; after `TOTAL_MS` the rest is dropped. A reconnect while running restarts from the first batch.
  - `app::history_host::HistoryHost` on the I/O thread: owns `HistoryStore`, `HaEntitySource`, `Backfill`; `series_for(house: &House, first: &[EntityRef]) -> Vec<EntityRef>` (`first` = the dashboard tile entities, empty until Task 4.4.3; then room climate and station values; deduplicated, at most `MAX_SERIES`). Re-binds on a house save.
  - `ClientMsg::GetHistory { entities: Vec<EntityRef> }` (any role) → `ServerMsg::History(Vec<SeriesHistory>)` to the sender. `protocol::SeriesHistory { id: EntityRef, end_minute: u32, buckets: Vec<[f32; 3]> }` (NaN avg = empty).
  - `Replica` keeps a mirror `HistoryStore`: `History` imports the series; its own entity deltas `record` into mirrored series (same code, same `last_updated` bucketing). `Replica::history(&self) -> &HistoryStore`. A `Welcome` clears the mirror (the UI asks again).
  - `MockHa`: `Scenario.history: Vec<(String, Vec<(f64, String)>)>`; `Faults.history_error: bool`, `Faults.history_delay_ms: u64`.
- [ ] **Step 1: Failing tests.**
  - `ha::time::tests::iso_dates` (epoch, a leap day, 2026-11-29).
  - `ha::client::tests::history_request_and_compressed_rows`.
  - `sources::backfill::tests`: `batches_of_twenty` (45 series → 20, 20, 5), `one_in_flight`, `failure_leaves_empty_and_continues`, `total_deadline_drops_the_rest`, `reconnect_restarts` (review focus 4).
  - `app/tests/history.rs` (MockHa with a canned 24 h history for 3 sensors):
    - `start_backfills_bound_series`: after connect, `GetHistory` returns 1 440 buckets with the canned values in the right minutes.
    - `reconnect_backfills_again`: `kick_clients` → a second `history_during_period` arrives at the mock.
    - `history_error_leaves_empty_buffers`: `Faults.history_error` → empty buckets, the app keeps running, entities still update.
    - `live_values_continue_on_the_client`: the client's mirror records a live change after the import.
  - `hub/tests/fanout.rs::viewer_may_ask_for_history`.
- [ ] **Step 2: Run** `cargo test -p floorlight-ha -p floorlight-sources -p floorlight-app --test history`. Expected: FAIL.
- [ ] **Step 3: Implement.** Unix time for `Backfill::start` comes from the I/O thread (`SystemTime`); the sans-io crates never read a clock.
- [ ] **Step 4: Run** the trio and the wasm checks. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): backfill 24 h history from the HA recorder`

### Task 4.4.3: Dashboard page (P4.4.3) · 👤

**Files:**
- Create: `crates/protocol/src/dash.rs`, `crates/ui/src/dashboard/{mod.rs, tiles.rs, chart.rs, metrics.rs, setup.rs}`, `crates/ui/tests/dashboard.rs`
- Modify: `crates/protocol/src/{lib.rs, msg.rs}`, `crates/core/src/replica.rs`, `crates/hub/src/{fanout.rs, roles.rs}`, `crates/app/src/{config.rs, io_thread.rs, history_host.rs}`, `crates/ui/src/app/{shell.rs, state.rs}`, `crates/ui/src/gesture.rs` (horizontal swipe on the page), `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Consumes: `Replica::history`, `HistoryStore::{buckets, revision}`, `RedrawPolicy` (`Vis::DASHBOARD`, `Class::Numeric`), `format_value`, `GetHistory`.
- Produces:
  ```rust
  // protocol::dash
  pub struct Dashboards { pub servers: Vec<ServerDash> }
  pub struct ServerDash { pub id: Box<str>, pub name: Box<str>, pub tiles: Vec<Tile> }
  pub struct Tile { pub metric: Metric, pub label: Option<Box<str>>, pub entities: Vec<EntityRef>,
                    pub warn: Option<f32>, pub crit: Option<f32> }
  pub enum Metric { CpuPercent, Load, Temperature, RamPercent, Disk, NetRx, NetTx, Uptime, Services, Generic }
  pub fn default_thresholds(m: Metric) -> (Option<f32>, Option<f32>);
  //   CpuPercent 80/95, Temperature 70/85 °C, RamPercent 85/95, Disk 80/90 %, Services: crit when any is down, others none
  ```
  - `ServerMsg::Dashboards(Dashboards)`: sent after `House` on hello (`Fanout::set_dashboards(&mut self, d: Dashboards)` stores and broadcasts it, like `set_house`); `ClientMsg::SetDashboards(Dashboards)` (admin) → written to `hub.toml` `[[dashboards.servers]]` on the core host, then broadcast. `Replica::dashboards(&self) -> Option<&Dashboards>`. The existing empty `thresholds` table in `hub.toml` stays reserved (thresholds live per tile, pre-filled from `default_thresholds`).
  - `ui::dashboard::metrics::auto_tiles(entities: &[EntityInfo]) -> Vec<Tile>`: maps a device's entities by id suffix and name: `processor_use` → CpuPercent, `load_1m`/`load_5m` → Load, `processor_temperature`/`cpu_temp` → Temperature, `memory_use_percent`/`memory_usage` → RamPercent, `disk_use_percent_<mount>`/`disk_usage_<mount>` → one Disk tile per mount, `network_in_*`/`throughput_network_in_*` → NetRx, `network_out_*` → NetTx, `last_boot`/`uptime` → Uptime, `binary_sensor.*` and `*_container_*` running/state → Services (one tile with all). Unknown numeric sensors are offered as Generic in the setup panel.
  - `ui::dashboard::setup::DashboardSetup` (admin, from the editor bar like Devices): add a server from a registry device (`EntityInfo.device_id`, Task 4.3.1) with `auto_tiles`, rename, remove tiles, edit thresholds, add a generic tile; save sends `SetDashboards`.
  - `ui::dashboard::DashboardPage`: a top tab bar "3D | Dashboard" in the viewer; on the page, one tab per server and a one-finger horizontal swipe (≥ 80 px, mostly horizontal) to the next or previous server (no orbit on this page). The tile grid flows by width (min tile 180 × 120 px; 2 columns at 800 px). Each tile: label, current value (`format_value`; Uptime as `3 d 4 h`; Services as `up/total`), colour by level (`normal`, `warn` amber, `crit` red; non-numeric never fires), a sparkline of 24 h avg. A tap on a tile opens a larger line chart with min/max band.
  - `ui::dashboard::chart::SparkCache`: per tile a `Vec<egui::Pos2>` rebuilt only when `HistoryStore::revision` or the tile rect changed, downsampled to ≤ 1 point per 2 px; drawn with `Painter::line_segment` calls, so unchanged buffers allocate nothing per frame (egui's own shape list may allocate; the soak covers it).
  - Opening the page sends one `GetHistory` for its tiles' entities; the page sets `Vis::DASHBOARD` for them, so live values refresh every 5 s (Task 4.1.2).
  - `GestureOutcome` gains `open_dashboard: Option<Box<str>>` (used in Task 4.4.4).
- [ ] **Step 1: Failing tests** (`ui/tests/dashboard.rs`, `hub/tests/fanout.rs`, `app/tests/hub_settings.rs`):
  - `auto_tiles_map_system_monitor`: a fixture list of System Monitor entity ids → CPU, load, temperature, RAM, disk `/` and `/data`, net rx/tx, uptime tiles.
  - `thresholds_colour_tiles`: CPU 50 → normal, 85 → warn, 97 → crit; `unavailable` → normal with "–" (review focus 5).
  - `services_tile_counts_up_and_down`.
  - `spark_cache_rebuilds_only_on_change`: two frames with the same revision → no rebuild (a rebuild counter), a new sample → one rebuild.
  - `swipe_switches_servers`, `tab_bar_switches_page`.
  - `page_requests_history_once`.
  - `dashboards_reach_every_role_but_only_admin_sets_them`: viewer receives `Dashboards` after hello; viewer `SetDashboards` is refused; admin's change is in `hub.toml` and broadcast.
  - `shell_runs_without_a_window` variant: on the dashboard page with no changes, `next_wake_ms` is `None`.
- [ ] **Step 2: Run** `cargo test -p floorlight-ui --test dashboard -p floorlight-hub -p floorlight-app`. Expected: FAIL.
- [ ] **Step 3: Implement.** The I/O thread passes the dashboard tile entities as `first` to `HistoryHost::series_for` and re-binds on `SetDashboards`.
- [ ] **Step 4: Run** the trio, the wasm checks and the 10-minute soak (`cargo test -p floorlight-app --test soak -- --ignored`) with the dashboard page open. Expected: PASS; heap growth < 1 MiB.
- [ ] **Step 5: Commit.** `feat(ui): add the server dashboard page with thresholds and charts`
- [ ] **Step 6: 👤 Owner checkpoint:**
  - make sure the ZimaBoard (and any other server) has the HA System Monitor integration (or Proxmox/Unraid) enabled;
  - on the Mac: editor → Dashboards → add the ZimaBoard device; check which tiles were found automatically and adjust thresholds;
  - open the Dashboard tab: layout at full window and at 800 × 480 (resize the window), swipe or tab between servers, open a chart; after restarting floorlight the last 24 h are back (backfill);
  - the same page on the iPhone or iPad through the hub;
  - feedback: tile order, sizes, colours, what is missing.

### Task 4.4.4: Server object mini overlay (P4.4.4)

**Files:**
- Create: `crates/ui/src/overlay/server.rs`, `crates/ui/tests/server_overlay.rs`
- Modify: `crates/house/src/model.rs` (`Object.server`), `crates/ui/src/app/{state.rs, shell.rs}`, `crates/ui/src/editor/mod.rs` (object form: server choice for `Server` objects and the `server` preset), `crates/ui/src/overlay/mod.rs`, `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Consumes: `Replica::dashboards`, `Tile`, `default_thresholds`, `DashboardPage` (Task 4.4.3), `OverlayWidget`.
- Produces:
  - `house::Object.server: Option<Box<str>>` (a `ServerDash::id`; optional in RON).
  - `ui::overlay::server::ServerMini` (priority 60; `Important` at warn or crit): 120 × 44 px with CPU and RAM bars (from the server's `CpuPercent` and `RamPercent` tiles) and a status dot: green, amber (warn), red (crit), grey when every tile entity is `unavailable` (offline). A warn or crit level adds a marker icon above the object even when the density is `Important`.
  - A tap on a server object (the 3D object or its mini overlay) → `GestureOutcome.open_dashboard = Some(id)`; the shell switches to the dashboard page with that server selected. ADR 0012: a tap on a server object opens its page (no toggle).
- [ ] **Step 1: Failing tests** (`ui/tests/server_overlay.rs`):
  - `bars_follow_cpu_and_ram`.
  - `status_is_the_worst_tile_level`; `offline_when_all_unavailable`.
  - `warning_shows_a_marker_at_important_density`.
  - `tap_opens_that_servers_page` (state test through `on_gesture`).
  - `unknown_server_id_shows_nothing`.
- [ ] **Step 2: Run** `cargo test -p floorlight-ui --test server_overlay`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the trio and the wasm checks. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ui): show a mini overlay on server objects that opens their dashboard`

---

## Dependencies and order

```
before:  wp/3.R2-review-minor (M1, M2 needed by 4.1.2, 4.2.1, 4.4.2)
WP4.1:   4.1.1 → 4.1.2 ; 4.1.1 → 4.1.3 → 4.1.4
WP4.2:   4.2.1 (needs 4.1.1, Q2) → 4.2.2 ; 4.2.1 → 4.2.3
WP4.3:   4.3.1 (needs 4.1.1, 4.1.3 for format_value) → 4.3.2
WP4.4:   4.4.1 (needs Q1 for the cap constant) → 4.4.2 → 4.4.3 (needs 4.3.1 for EntityInfo.device_id) → 4.4.4 (needs 4.1.1)
```

Recommended order: WP4.1 (4.1.1, 4.1.2, 4.1.3, 4.1.4) → WP4.4 (4.4.1 and 4.4.2 depend only on phase 1–3 code and can start right after 4.1.1) → WP4.3 → WP4.2. WP4.2 goes last because it is the only one that waits for Q2 (new dependencies). Each branch is stacked on the previous one while its PR is not merged. If Q1 is not answered when Task 4.4.1 starts, implement with the recommended option A and adjust the constant in the same PR once the owner answers.

## Decisions taken in this plan (owner delegation)

| # | Decision | Alternatives | Why |
|---|---|---|---|
| D1 | Overlays are egui `Area`s placed by a pure layout solver in `ui::overlay`, drawn by the shared `Shell` | GPU-drawn billboards in `render`; separate web overlays | text, sliders and buttons need egui anyway; one code path for native and web (P3.3.1) |
| D2 | `RedrawPolicy` with visibility bits per entity; bound-but-hidden changes are applied at the next frame without requesting one | keep `bound: HashSet` and recompute visibility per change | review focus 1: never stale; no allocation per change |
| D3 | House schema stays 1; new fields optional (`RoomClimate.co2/values`, `Object.remote/station/server`, `SensorKind::Station`) | schema 2 with a migration | additive fields load in every existing file; no migration code needed |
| D4 | History on the core host (one backfill, survives client reconnects); clients mirror the series they show via `GetHistory` and keep them current from their own deltas | history per client with backfill proxied through the hub | one HA history request per series instead of one per phone; the 24 h are there when a phone opens the page |
| D5 | `OVERLAY_MAX_DIST_M = 30 m`; the fade runs over 18–30 m | relative to the house size | constant and predictable; a per-device preference can come with P6.1.1 |
| D6 | Artwork is fetched only by the core host; the client names the entity, never a URL; relative URLs get the token, absolute https URLs none | browsers fetch through a hub proxy route | the HA token never leaves the core host; no open proxy on the hub |
| D7 | Artwork goes to clients as 256² RGBA8 in a protocol message (256 KiB) | re-encode as PNG (an encoder in the hub); an HTTP route | no encoder dependency; one transport for native and web |
| D8 | Apple TV remote found by `Object.remote` or the `remote.<same object_id>` rule; no device registry at runtime | registry lookup per client | the registry needs admin; viewers and controllers must see the remote too |
| D9 | `EntityInfo.device_id` added (struct field, `PROTOCOL_VERSION` stays 1) | a new message for devices | used by the station binding and the dashboard setup; no released peer exists (phase 3 D4) |
| D10 | Dashboards live in `hub.toml` `[[dashboards.servers]]`, thresholds per tile | thresholds in the separate `thresholds` table; dashboards in the house file | ADR 0033: dashboards and thresholds are hub-wide; per-tile values are simplest to edit |
| D11 | Dashboard setup is a minimal admin panel now, folded into the settings UI in P6.1.1 | wait for P6.1.1 | SPEC §10.2: config is edited in the app only, and P4.4.3 needs a way to create dashboards |
| D12 | Per-device preferences (density, label distance, heatmap) through `Host::prefs`/`set_prefs`; web stores them in `localStorage` | web has no preferences | ADR 0033: marker density is per device; web-sys `Storage` is a feature, not a crate |
| D13 | Heat field per room constant (rooms with a sensor), linear filtering at the edges, `Rg8Unorm` texture array | interpolated field between sensors | the to-do says "tints the room floors"; the WiFi map (phase 7+) can add interpolation on the same texture |
| D14 | HA events: only `hydronode_incident` and `hydronode_analysis` are subscribed and forwarded | forward every event type | less traffic and no leak of unrelated HA events to viewers |
| D15 | New bench scenario `idle-live` with new budgets; `idle` keeps 0 frames | change `idle` to include the live sensor | the existing budget stays untouched; the to-do's numbers get their own rows |
| D16 | Sparklines drawn with `line_segment` from a cached point buffer | `Shape::line` (needs an owned `Vec` per frame) | "no allocation per frame for buffers that did not change" (P4.4.3) |

## Owner questions

**Answered 2026-11-29:** the owner delegated both questions ("decide; keep it efficient and fast, but every feature should work cleanly"). Q1: **A** (cap 4.5 MiB, ADR 0038 in Task 4.4.1). Q2: **A** (`ureq` 3 + `image` 0.25 with `png` and `jpeg`, ADR 0031 addenda 13 and 14 in Task 4.2.1).

### Q1 – History memory cap: "~3 MB" does not fit "256 series × 24 h × 1 min × min/avg/max as f32" (SPEC §11, ADR 0023, P4.4.1)

256 × 1 440 buckets × 3 × 4 bytes = 4 423 680 bytes ≈ **4.2 MiB**, before any bookkeeping. The to-do asks for a test that asserts about 3 MB. One of the three values has to give.

| Option | What it means | Cost |
|---|---|---|
| **A (recommended)** | Keep 256 series, 1-minute buckets and f32 min/avg/max; the hard cap becomes **4.5 MiB** (4 718 592 bytes), asserted by the test | +1.5 MB against a 250 MB RAM budget; SPEC §11 and ADR 0023 get a superseding note ("~4.5 MB") |
| B | Keep ~3 MB and f32 min/avg/max; at most **170** series | Fewer series than the spec says; a homelab with 10 servers × 12 tiles plus room climate already needs ~150 |
| C | Keep ~3 MB and 256 series; store only **avg and max** (8 bytes per bucket, 2.95 MB) | No min band in the charts; changes the to-do's "min/avg/max" |

Recommendation: **A**. The cap protects the RAM budget, and 4.5 MiB is under 2 % of it, while B and C cut features the owner asked for. If A is chosen, the PR of Task 4.4.1 adds ADR 0038 "History cap" superseding the "~3 MB" sentence of ADR 0023 and updates SPEC §11.

### Q2 – New dependencies for album art (P4.2.1)

Album art needs an HTTP client on the core host and an image decoder.

| Option | What it means | Cost |
|---|---|---|
| **A (recommended)** | `ureq` 3 (already chosen in SPEC §14 / ADR 0031 for exactly this, not yet in the workspace) + `image` 0.25 as a runtime dependency of `floorlight-app`, features `png` and `jpeg` only | `ureq` and its few crates are new in `Cargo.lock`; `image`, `png` and `zune-jpeg` are already there (dev, offscreen). Addenda 13 and 14 with `cargo tree -d` output |
| B | No `ureq`: a small HTTP/1.1 GET on the existing tokio + rustls stack (as the HA WebSocket uses) | ~150 lines of own HTTP code (chunked encoding, redirects, limits) to maintain and test |
| C | No artwork in V1 (title and artist only) | drops a SPEC feature |

Recommendation: **A**. Everything else in phase 4 needs no new crate. Until the answer arrives, WP4.2 waits and the other work packages continue.
