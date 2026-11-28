# Phase 2 – Switching and editor: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. In this project the owner chose native execution (CLAUDE.md): one session implements every task itself; a fresh agent reviews the finished phase.

**Goal:** every V1 device kind can be placed and operated (lights with real colour, switches, generic on/off, door and window contacts that swing), and a house can be drawn from scratch in the app or imported from Sweet Home 3D.

**Architecture:** The phase builds on the phase 1 slice (`AppState` + `Renderer` + `Replica`) without a new render pipeline:
- `floorlight-core::visual` turns an `EntityState` into a `VisualState` (colour, emissive, open fraction). It is sans-io and pure, so the web client reuses it.
- `floorlight-ui::devices` holds the `DeviceKind` trait (it needs `egui::Ui` for `panel`) and the `DeviceRegistry`.
- Objects become **parts**: one object owns a contiguous range of block instances (lamp head + stand, preset boxes, LED strip segments, door leaves). Animations rewrite instance models; nothing rebuilds a mesh.
- Wall cutaway, floor dimming, hiding and the exploded view run in the vertex shaders: every wall/floor vertex and edge carries a **slot**, and a small `Rgba32Float` slot-state texture (read with `textureLoad`) holds the per-slot height cap, z offset and dim factor. One texture write per animated frame, no mesh rebuild.
- The editor edits a `House` value through an undoable `EditCommand` stack in `floorlight-house::edit`; geometry is rebuilt per changed floor through `GeometryCache`.
- The SH3D importer lives in `floorlight-house` behind feature `import-sh3d` and implements the `Importer` trait (ADR 0027).

**Tech stack:** as phase 1 (Rust 2024, MSRV 1.95, wgpu 30, winit 0.30, egui 0.37, glam 0.34, ron 0.12). New in this phase: `zip` 9 and `roxmltree` 0.21 (both in SPEC §14), `rfd` (needs an ADR 0031 addendum), `ring` as a direct dependency of `app` (already in the tree through rustls, ADR 0031 addendum 3).

**Spec:** [`docs/SPEC.md`](../../SPEC.md) (§4 phase 2, §6, §8.4, §8.5, §8.7, §10.1, §11). To-dos and acceptance criteria: [`../phase-2-switching-editor.md`](../phase-2-switching-editor.md). ADRs 0011, 0012, 0013, 0015, 0016, 0018, 0020, 0027. Executors read all of them. Each task maps to one to-do ID.

## Global constraints

- Everything from the phase 1 plan's global constraints still holds (wasm rule, zero allocations per frame in render path, core and replica, Pi limits, u16 indices, content textures ≤ 2048, window-sized targets ≤ 4096, pre-commit trio, Conventional Commits).
- `floorlight-house`, `-core`, `-render`, `-ui` stay wasm32-clean. `std::fs`, `rfd`, `ring` and the SH3D importer live in `app` or behind the native-only features `fs` / `import-sh3d`.
- Animation frames are allowed only while an animation runs. Idle returns to **0 frames** (bench `idle`).
- Fixed values from the to-dos:

  | Constant | Value | Where |
  |---|---|---|
  | `TAP_SLOP_PX` / `LONG_PRESS_MS` | 8.0 / 400 (exist) | `ui::gesture` |
  | `DOOR_OPEN_DEG` | 90.0 | `core::visual` |
  | `WINDOW_TILT_DEG` | 30.0 | `core::visual` |
  | `SWING_MS` | 300, ease-out cubic | `render::anim` |
  | `CUTAWAY_MS` | 250 | `render::anim` users |
  | `CUTAWAY_DOT` | 0.2 | `render::views` |
  | `PLINTH_M` | 0.30 | `render::views` |
  | `FLOOR_SWITCH_MS` | 300 | `render::views` |
  | `BELOW_DIM` | 0.25 | `render::views` |
  | `EXPLODED_GAP` | 1.5 × floor height | `render::views` |
  | `SLIDER_MIN_INTERVAL_MS` | 100 | `core::throttle` |
  | `UNDO_DEPTH` | 200 | `house::edit` |
  | `GRID_M` | 0.10 default | `ui::editor` |
  | `ANGLE_STEP_DEG` | 15.0 | `house::snap` |
  | `EXTERIOR_THICKNESS` / `INTERIOR_THICKNESS` | 0.24 / 0.115 | `house::edit` |
  | `BACKUP_KEEP` | 20 | `house::io` |
  | `TOUCH_LOCK_MS` | 120 000 | `app::touch_lock` |
  | PIN length | 4–8 digits | `app::touch_lock` |

- Schema stays `1`. The new house fields in this phase are **additive with serde defaults** (old files load unchanged): `Object.device`, `Object.points`, `View.home`. Recorded in an ADR 0013 addendum in the WP2.1 PR (Task 2.1.1 step 1).
- No new crate without an ADR 0031 addendum in the same PR (Tasks 2.2.9 and 2.4.2 add them).

## Review focus

1. **A light reports `state: "unavailable"`, has no `supported_color_modes`, or only `["onoff"]`.** Expected: the visual is the neutral "off" palette colour, a tap does nothing (no command, no optimistic flicker), and the panel shows the state text with no sliders. → tests in Task 2.1.1 and 2.1.5.
2. **A new wall ends in the middle of an existing wall, or crosses it without a shared node.** Expected: the existing wall is split at a new node (its openings stay on the part that contains them), crossings split both walls, and the result validates. If an opening spans the split point, the snap is refused with a message. → test in Task 2.2.2.
3. **An edit makes the geometry invalid** (a wall shortened so its opening no longer fits, a node moved onto another). Expected: `EditStack::apply` returns the `GeometryError`, the house is unchanged, undo history is unchanged, nothing panics. → test in Task 2.2.1 and 2.2.4.
4. **The connection drops while a slider is being dragged.** Expected: no further commands go out, the panel turns disabled at once, and the pending final value is dropped (never sent after reconnect, SPEC §9: no command queue). → test in Task 2.1.6.
5. **A `.sh3` file without `Home.xml`, with NaN/huge coordinates, or with a zero-length wall.** Expected: `ImportError` with a readable message or the item counted as skipped; never a panic, never an invalid `House`. → test in Task 2.4.1.

## Carry-over from the phase 1 review

The open minor findings of [`docs/reviews/phase-1.md`](../../reviews/phase-1.md) are folded into this phase (decided under owner delegation):

| Finding | Folded into | Resolution |
|---|---|---|
| M1 dropped `ServerMsg` on a full UI queue | Task 2.1.6 | the I/O thread marks the lane desynced and sends a fresh `Snapshot` once the queue has room |
| M4 no TLS end-to-end test | Task 2.1.6 | `MockHa::start_tls` with a test CA; `--ca-file` test |
| M6 `alloc_orbit` has no entity work | Task 2.1.3 | the allocation test also applies deltas and runs a swing animation |
| M7 `budget-check` passes on a missing report | Task 2.1.3 | a missing scenario report fails in absolute mode |
| M10 actions pinned to tags | Task 2.1.6 | pin every `uses:` to a commit SHA with the tag as a comment |

---

## File map (new and changed)

```
crates/protocol/src/msg.rs            + ClientMsg::ListEntities, ServerMsg::EntityList, EntityInfo
crates/core/src/{visual.rs, throttle.rs}                       new
crates/core/src/replica.rs            toggle_light → toggle (generic on/off)
crates/ha/src/client.rs               + entity/device registry listing
crates/house/src/model.rs             + Object.device, Object.points, View.home
crates/house/src/{parts.rs, presets.rs, cache.rs, edit.rs, snap.rs, rooms.rs, import/mod.rs, import/sh3d.rs}   new
crates/house/src/io.rs                + save_with_backup, load_with_backup
crates/render/src/{anim.rs, plan_camera.rs, views.rs, slots.rs}  new
crates/render/src/{scene.rs, renderer.rs, shaders/*.wgsl}       slot attribute, slot texture, cylinder shape, globals.params
crates/ui/src/devices/{mod.rs, switch.rs, light.rs, contact.rs, generic.rs}   new
crates/ui/src/{panel.rs, editor/{mod.rs, tools.rs, gizmo.rs, picker.rs, floors.rs}, file_browser.rs}           new
crates/ui/src/gesture.rs              secondary click → LongPress
crates/ui/i18n/{en,de}/main.ftl       new strings
crates/app/src/{state.rs, shell.rs}   parts, animations, panels, editor mode, views
crates/app/src/{touch_lock.rs, config.rs, import.rs}            new
crates/testkit/src/mock_ha.rs         + registry listing, TLS
examples/houses/devices.ron           every device kind (snapshots, manual test)
```

---

## WP2.1 Device kinds and interaction · branch `wp/2.1-devices`

### Task 2.1.1: DeviceKind trait, registry, switch and generic (P2.1.1)

**Files:**
- Create: `crates/core/src/visual.rs`, `crates/ui/src/devices/{mod.rs, switch.rs, generic.rs}`, `crates/house/src/parts.rs`, `examples/houses/devices.ron`
- Modify: `crates/house/src/model.rs`, `crates/core/src/replica.rs`, `crates/ui/Cargo.toml` (+ `floorlight-house`), `crates/app/src/state.rs`, `docs/decisions/0013-…md` (addendum)
- Test: `crates/core/src/visual.rs` (unit), `crates/ui/tests/devices.rs`, `crates/app/src/state.rs` (unit)

**Interfaces:**
- Consumes: `Replica::view`, `EntityState`, `attr`, `Command::CallService`, `OptimisticPatch`, `floorlight_house::{Object, ObjectKind}`.
- Produces:
  - `floorlight_core::visual::VisualState { color: [f32; 4], emissive: [f32; 4], open: f32 }` (`open` 0.0 closed … 1.0 open; `Default` = neutral off).
  - `floorlight_core::toggle(replica: &Replica, id: &EntityRef) -> Option<Command>` (renamed from `toggle_light`, domain-agnostic: `{domain}.turn_on/turn_off`).
  - `floorlight_house::model::Object { device: Option<Box<str>>, points: Vec<(f32, f32)>, .. }` (`#[serde(default, skip_serializing_if)]`).
  - `floorlight_house::parts::{Part { local: glam::Mat4, shape: Shape, role: PartRole }, Shape::{Cube, Cylinder}, PartRole::{Body, Emitter, Leaf}, object_parts(o: &Object, out: &mut Vec<Part>)}`. Phase-2 tasks add kinds to `object_parts`; this task covers `Box`, `Cylinder` (as one `Shape::Cylinder` part), `Server`, `Sensor` and `Lamp(Generic)` (one `Body` + one `Emitter`).
  - `floorlight_ui::devices::DeviceKind` (object-safe, `Send + Sync`):
    ```rust
    fn id(&self) -> &'static str;
    fn matches(&self, domain: &str, attrs: &Attributes, object: &ObjectKind) -> bool;
    fn visual(&self, state: &EntityState) -> VisualState;
    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command>;
    fn requires_confirmation(&self, _state: &EntityState) -> bool { false }
    fn panel(&self, ui: &mut egui::Ui, ctx: &PanelCtx<'_>) -> Vec<Command>;
    ```
    `PanelCtx { id: &EntityRef, state: &EntityState, i18n: &I18n, now_ms: u64, enabled: bool }`. The to-do's `on_tap() -> Option<Command>` needs the entity and the current view to build a relative toggle, hence the two parameters; `matches` gets the object kind so a lamp object only resolves to light kinds.
  - `DeviceRegistry::builtin() -> Self`, `register(&mut self, Box<dyn DeviceKind>)`, `resolve(&self, explicit: Option<&str>, domain: &str, attrs: &Attributes, object: &ObjectKind) -> &dyn DeviceKind` (explicit id first, else first match in registration order, else the display-only `generic` kind), `by_id(&str) -> Option<&dyn DeviceKind>`.
  - Built-in order: `light` (Task 2.1.2), `switch` (domains `switch`, `input_boolean`), `onoff` (any entity whose state is `on`/`off`), `contact` (Task 2.1.3), `generic` (display-only: `on_tap` → `None`).

- [ ] **Step 1: ADR addendum.** Append "Addendum 1 (phase 2 plan)" to ADR 0013: additive fields `Object.device` (explicit device kind id), `Object.points` (LED strip polyline in floor coordinates, z from `pos.2`), `View.home` (home view of its floor); schema stays 1 because old files load unchanged.
- [ ] **Step 2: Failing tests.**
  - `core::visual::tests::on_off_visual`: `onoff_visual(&st("on"), ACCENT)` has `emissive[3] > 0`; `"off"`, `"unavailable"`, `"unknown"` give `VisualState::default()`.
  - `ui/tests/devices.rs`:
    - `explicit_kind_wins`: `resolve(Some("onoff"), "light", &[], &ObjectKind::Box).id() == "onoff"`.
    - `first_match_wins`: `("switch", Box) → "switch"`, `("input_boolean", Box) → "switch"`, `("fan", Box)` with state `on` → `"onoff"`, `("sensor", Box) → "generic"`.
    - `unknown_explicit_falls_back`: `resolve(Some("nope"), "switch", ..) → "switch"` and logs a warning.
    - `generic_is_display_only`: `on_tap` → `None` for `sensor.x`.
    - `switch_tap_toggles_relative_to_view`: view `on` → `switch.turn_off` with optimistic `off`; `unavailable` → `None` (review focus 1).
  - `app::state::tests::object_owns_a_part_range`: a `Lamp(Generic)` object gets 2 consecutive slots; `entity_at` on either part returns the lamp's entity.
- [ ] **Step 3: Run** `cargo test -p floorlight-core -p floorlight-ui -p floorlight-app`. Expected: FAIL (missing items).
- [ ] **Step 4: Implement.**
  - `core::visual`: `VisualState`, `onoff_visual(state, accent: [f32; 3]) -> VisualState`. `toggle` in `replica.rs`; keep `toggle_light` as a deprecated alias only if a test still needs it, otherwise rename callers.
  - `house::parts`: `Part.local` maps the unit cube (−0.5…0.5) into the object's unit space (0…1 of `size`, base at z 0). `object_parts` appends, never allocates when `out` has capacity.
  - `render::scene::object_instances(house, palette) -> SceneObjects` walks `object_parts`; `SceneObjects { instances: Vec<BlockInstance>, ranges: Vec<(ObjectId, Range<u32>, Vec<PartRole>)> }`. `Renderer::set_house` takes `&SceneObjects` instead of `&[(ObjectId, BlockInstance)]`.
  - `AppState`: `objects: HashMap<ObjectId, ObjectBinding { range: Range<u32>, entity: Option<EntityRef>, kind: &'static str }>`; `frame()` asks the registry for the kind's `visual` and writes `color`/`emissive` to `Emitter` parts (and `Body` parts for `switch`/`onoff` accent). Picking: `PickSet` gets one entry per part, mapped back to the object.
  - `examples/houses/devices.ron`: one room with one object per kind used in this WP (extended in later tasks).
- [ ] **Step 5: Run** `cargo test --workspace` and the wasm check. Expected: PASS.
- [ ] **Step 6: Commit.** `feat(ui): add DeviceKind trait, registry, switch and generic on/off kinds`

### Task 2.1.2: Light kinds (P2.1.2) · 👤

**Files:**
- Create: `crates/ui/src/devices/light.rs`
- Modify: `crates/core/src/visual.rs`, `crates/house/src/parts.rs`, `crates/render/tests/snapshots.rs`, `examples/houses/devices.ron`
- Test: `crates/core/src/visual.rs`, `crates/render/tests/snapshots.rs`

**Interfaces:**
- Consumes: Task 2.1.1.
- Produces:
  - `core::visual::light_visual(state: &EntityState, off: [f32; 4]) -> VisualState`; `kelvin_to_linear_rgb(k: f64) -> [f32; 3]`; `hs_to_linear_rgb(h: f64, s: f64) -> [f32; 3]`. `app::state::light_emissive` moves here and is deleted from `app`.
  - `ui::devices::light::Light` (id `"light"`, matches domain `light` on any object; on a `Lamp(_)` object it is the only match besides an explicit choice).
  - `house::parts` shapes per `LampKind`:

    | Kind | Parts (in object unit space) |
    |---|---|
    | `Ceiling` | flat `Cylinder` emitter at the top (h 0.15) |
    | `Pendant` | thin cord `Cube` body (top 70 %), `Cylinder` emitter shade (bottom 30 %) |
    | `FloorLamp`, `TableLamp` | thin stand `Cube` body (bottom 75 %), `Cylinder` emitter head (top 25 %) |
    | `Spot` | small `Cube` body + small `Cube` emitter face |
    | `LedStrip` | one `Cube` emitter per segment of `Object.points` (width `size.0`, height `size.2`) |
    | `Generic` | `Cube` body + `Cube` emitter top (exists) |

  - Rendering `Shape::Cylinder`: the blocks pipeline draws a second instanced mesh (16-segment unit cylinder, u16 indices) from a second instance range; `SceneObjects` keeps cube and cylinder instances in separate contiguous ranges (`ObjectBinding.range` becomes two ranges: `cubes`, `cylinders`).
- [ ] **Step 1: Failing tests.**
  - `light_colour_sources`: `rgb_color [255,0,0]` → emissive ≈ `[1,0,0,a]`; only `hs_color [120,100]` → ≈ green; only `color_temp_kelvin 2700` → r > g > b; no colour → `WARM_WHITE`. Priority rgb > hs > kelvin.
  - `brightness_is_intensity`: `brightness 128` → `emissive[3] ≈ 0.502`; missing brightness while on → 1.0.
  - `off_is_neutral`: state `off`/`unavailable` → `color == off`, `emissive == [0;4]` (review focus 1).
  - `kelvin_curve`: `kelvin_to_linear_rgb(6500)` within 0.05 of white per channel; 1000 K has b < 0.05.
  - `led_strip_parts`: a strip with 3 points yields 2 emitter parts whose centres are the segment midpoints.
  - Snapshot `lamps_on` and `lamps_off` (devices house, iso camera, 800×600): one of each `LampKind`, lights on with distinct colours / all off.
- [ ] **Step 2: Run** the tests. Expected: FAIL.
- [ ] **Step 3: Implement** the functions above. Kelvin → RGB uses the Tanner Helland fit (clamp 1000–40000 K), then sRGB → linear. HS → RGB is HSV with V = 1. LED strip segment model: translate to the midpoint, rotate by `atan2`, scale `(len, size.0, size.2)`.
- [ ] **Step 4: Run** `cargo test --workspace`; generate snapshot references with `FLOORLIGHT_UPDATE_SNAPSHOTS=1` for the local adapter key and lavapipe (`cargo xtask docker-test`). Expected: PASS.
- [ ] **Step 5: 👤 checkpoint.** Render `lamps_on.png` / `lamps_off.png` into the PR description under "👤 Owner checkpoint": "Do the lamp types read as ceiling / pendant / floor / table / spot / strip? Is the colour faithful? Answer per type: ok / change (what)." Add the row to "Pending owner checkpoints".
- [ ] **Step 6: Commit.** `feat(ui): add light kinds with rgb, hs and colour-temperature emissive`

### Task 2.1.3: Door and window swing animation (P2.1.3) · 👤

**Files:**
- Create: `crates/render/src/anim.rs`, `crates/ui/src/devices/contact.rs`
- Modify: `crates/house/src/parts.rs` (leaf parts), `crates/render/src/scene.rs`, `crates/app/src/state.rs`, `crates/app/tests/alloc_orbit.rs` (M6), `xtask/src/budget.rs` (M7), `examples/houses/devices.ron`
- Test: `crates/render/src/anim.rs`, `crates/app/src/state.rs`, `crates/render/tests/snapshots.rs`, `crates/app/tests/alloc_orbit.rs`, `xtask` unit test

**Interfaces:**
- Consumes: `OpeningPivot` (`hinge_pos`, `axis`, `closed_dir`, `inward`, `width`, `height`, `sill`, `kind`, `swing`), `HouseGeometry.pivots`, Task 2.1.1.
- Produces:
  - `render::anim::Tween { from: f32, to: f32, start_ms: u64, dur_ms: u32 }` with `fn value(&self, now_ms: u64) -> f32` (ease-out cubic), `fn done(&self, now_ms: u64) -> bool`, `fn retarget(&mut self, to: f32, now_ms: u64)` (starts from the current value, so a flip mid-swing reverses smoothly). `pub fn ease_out_cubic(t: f32) -> f32`.
  - `house::parts::leaf_model(p: &OpeningPivot, open: f32) -> glam::Mat4`: door leaf (thickness 0.04 m) rotated around `axis` through `hinge_pos` by `open × DOOR_OPEN_DEG` toward `inward` (or `−inward` for `Swing::Outward`); window sash tilted around the horizontal axis `closed_dir` at sill height by `open × WINDOW_TILT_DEG`, the top moving to the swing side.
  - `ui::devices::contact::Contact` (id `"contact"`, matches `binary_sensor` with `device_class` ∈ {`door`, `window`, `opening`, `garage_door`} or any `binary_sensor` bound as an opening contact). `visual().open = 1.0` when state `on`, else `0.0`. `on_tap` → `None`.
  - `AppState`: leaves are instances after all objects (`SceneObjects.leaves: Vec<(OpeningId, u32)>`), bound to `Opening.contact`. `AppState::frame` returns `FrameNeeds { keep_animating: camera || any tween running }`.
- [ ] **Step 1: Failing tests.**
  - `anim::tests::ease_out_and_retarget`: value at 0 / 150 / 300 ms of a 300 ms tween = `from`, `from + 0.875·Δ`, `to`; `retarget` at 150 ms toward `from` starts at the current value.
  - `parts::tests::leaf_pivots`: a door with `Hinge::Left, Swing::Inward` at `open = 1` has its free edge at `hinge_pos + inward × width` (±1 mm); `Outward` mirrors it; a window at `open = 1` has its top edge moved by `height × sin 30°` toward the swing side and its sill edge unmoved.
  - `state::tests::contact_flip_animates_then_stops`: snapshot with `binary_sensor.front_door: off`, then a delta to `on`; frames at t = 0, 100, 200, 300 ms report `keep_animating = true, true, true, false`; the leaf model at 300 ms equals `leaf_model(p, 1.0)`; a frame after that pushes no changes.
  - `state::tests::contact_known_at_startup_does_not_animate`: the first frame after `set_scene` puts the leaf straight to the known state (no swing on startup).
  - Snapshots `openings_closed` and `openings_open` (devices house: 1 door left/inward, 1 door right/outward, 1 window).
  - M6: `alloc_orbit` additionally sends one `EntityDelta` per frame for a bound light and flips a door contact every 60 frames; still 0 allocations in floorlight code.
  - M7: `budget::tests::missing_report_fails_absolute` → `check(.., Mode::Absolute)` with a missing `idle.json` returns `Err`.
- [ ] **Step 2: Run** the tests. Expected: FAIL.
- [ ] **Step 3: Implement.** Tweens live in a `Vec<(u32 slot, Tween)>` in `AppState`, reused; finished tweens are removed with `retain` (no allocation). The shell already requests the next frame while `keep_animating` is set.
- [ ] **Step 4: Verify idle.** Run `cargo run -p floorlight-app --release -- --bench idle --house examples/houses/devices.ron` after a scripted contact flip (extend the idle scenario: flip once at t = 1 s). Expected: frames drawn ≤ 20 during the swing, then 0 for the rest of the 60 s.
- [ ] **Step 5: 👤 checkpoint.** Put the two snapshots and a short screen recording command (`floorlight --house examples/houses/devices.ron --ha-url … `, flip `binary_sensor.front_door` in the HA dev tools) into the PR: "Is the swing direction right for both hinge sides and both swing directions? Is 300 ms right?" Add the row.
- [ ] **Step 6: Commit.** `feat(render): animate door and window leaves from contact sensors`

### Task 2.1.4: Tap, long press and confirmation (P2.1.4)

**Files:**
- Modify: `crates/ui/src/gesture.rs`, `crates/app/src/state.rs`
- Test: `crates/ui/src/gesture.rs`, `crates/app/tests/interaction.rs` (new)

**Interfaces:**
- Consumes: `GestureRecognizer`, `DeviceKind::{on_tap, requires_confirmation}`.
- Produces:
  - `Gesture::LongPress(pos)` is also emitted for a secondary-button press + release within `TAP_SLOP_PX` (right click). The doc comment of `Gesture::LongPress` says "open the detail panel".
  - `AppState::on_gesture(..) -> GestureOutcome { redraw: bool, open_panel: Option<ObjectId>, confirm: Option<ObjectId> }` (replaces the `bool`).
  - `AppState::confirm_tap(&mut self, object: &ObjectId, end: &ClientEnd, now_ms: u64) -> bool` runs the deferred `on_tap` after the user confirmed.
- [ ] **Step 1: Failing tests** (input replay with synthetic `PointerEvent`s, through `GestureRecognizer` and `AppState`):
  - `right_click_opens_panel` (replaces the assertion "right click is not a tap"): secondary down/up at the same spot → `[LongPress(p)]`.
  - `long_press_opens_panel_and_does_not_toggle`: primary down, 450 ms poll, up → exactly one `open_panel`, zero commands sent.
  - `drag_never_toggles`: down, move 9 px, back to the start, up → no command (slop is sticky).
  - `tap_on_lamp_toggles_once`: one `ClientMsg::Command`.
  - `confirmation_hook_defers_the_command`: a test-only kind with `requires_confirmation = true` → `confirm = Some(id)`, no command until `confirm_tap`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** In `gesture.rs`, the `Pressed` state with `button == Secondary` ends in `LongPress` on `Up` inside the slop; `Middle` stays pan-only.
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ui): open the detail panel on long press or right click; add confirmation hook`

### Task 2.1.5: Detail panel (P2.1.5) · 👤

**Files:**
- Create: `crates/ui/src/panel.rs`, `crates/core/src/throttle.rs`
- Modify: `crates/ui/src/devices/{light.rs, switch.rs, generic.rs, contact.rs}`, `crates/ui/i18n/{en,de}/main.ftl`, `crates/app/src/shell.rs` (egui pass), `crates/app/src/state.rs`
- Test: `crates/core/src/throttle.rs`, `crates/ui/tests/panel.rs`

**Interfaces:**
- Consumes: `DeviceKind::panel`, `PanelCtx`, Task 2.1.4 `open_panel`.
- Produces:
  - `ui::panel::PanelLayout::{Side, BottomSheet}`, `PanelLayout::for_size(w: f32, h: f32) -> Self` (`Side` iff `w >= h`); `DetailPanel { object: ObjectId, entity: EntityRef, kind: &'static str }` with `fn show(&mut self, ctx: &egui::Context, layout: PanelLayout, ..) -> PanelOutput { commands: Vec<Command>, close: bool }`. Side panel width `clamp(w × 0.32, 280, 420)` px; bottom sheet height `clamp(h × 0.45, 240, 520)` px.
  - `core::throttle::Throttle { min_interval_ms: u64 }` with `fn offer(&mut self, value: f64, now_ms: u64) -> Option<f64>` (emits at most once per interval; remembers the latest), `fn finish(&mut self) -> Option<f64>` (the final value if it was not emitted yet), `fn flush_due(&mut self, now_ms: u64) -> Option<f64>`, `fn next_due_ms(&self) -> Option<u64>` (so the shell wakes for the trailing value).
  - `light` panel controls, from `supported_color_modes`:

    | Control | Shown if the modes contain | Command (`light.turn_on` data) |
    |---|---|---|
    | on/off toggle | always | `turn_on` / `turn_off` |
    | brightness slider 1–100 % | anything except only `onoff` | `brightness_pct` |
    | colour temperature slider | `color_temp` | `color_temp_kelvin`, range `min_color_temp_kelvin`…`max_color_temp_kelvin` (fallback 2000–6500) |
    | colour wheel (`egui::widgets::color_picker` HSV, V fixed) | any of `hs`, `xy`, `rgb`, `rgbw`, `rgbww` | `hs_color` |

    Every slider command carries an optimistic patch (`brightness` = pct × 2.55, `color_temp_kelvin`, `hs_color`). `switch`/`onoff`: state + toggle + last changed. `contact`/`generic`: state + last changed.
- [ ] **Step 1: Failing tests.**
  - `throttle::tests`: offers at 0, 30, 60, 90, 130 ms → emits at 0 and 130; `finish()` after an offer at 150 returns 150; `finish()` right after an emit returns `None`.
  - `panel::tests::layout`: `for_size(800, 480) == Side`, `for_size(1080, 1920) == BottomSheet`, `for_size(500, 500) == Side`.
  - `panel::tests::controls_follow_modes` (egui `Context::run` headless, inspect the widget ids the light panel registers): `["onoff"]` → toggle only; `["brightness"]` → + brightness; `["color_temp","hs"]` → + temperature + wheel; missing attribute → toggle only (review focus 1).
  - `panel::tests::fits_small_and_portrait`: the panel's rect lies fully inside 800×480 and 1080×1920 (logical px at scale 1).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** The shell owns `Option<DetailPanel>`; while it is open, its entity is added to the bound set (the redraw policy covers "an open panel"). Tap outside the panel or `Esc` closes it.
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: 👤 checkpoint.** PR section with screenshots at 800×480 and 1080×1920 (`--size 800x480`, `--size 1080x1920`): "Is the panel usable by finger at 800×480? Do the sliders feel responsive against your real lamp?" Add the row.
- [ ] **Step 6: Commit.** `feat(ui): add the detail panel with mode-aware light controls`

### Task 2.1.6: Disconnect user experience (P2.1.6) + M1, M4, M10

**Files:**
- Modify: `crates/ui/src/hud.rs`, `crates/render/src/renderer.rs` + `shaders/common.wgsl` (`globals.params.x` = desaturation), `crates/app/src/{state.rs, shell.rs, io_thread.rs}`, `crates/testkit/src/mock_ha.rs`, `.github/workflows/*.yml`
- Test: `crates/app/tests/disconnect.rs` (new), `crates/app/tests/ha_integration.rs` (TLS)

**Interfaces:**
- Consumes: `ConnectionState`, `Faults.drop_after_frames`, `DetailPanel`, `Throttle`.
- Produces:
  - `AppState::controls_enabled(&self) -> bool` (= `connection() == Connected`); `on_gesture` ignores taps and panel opens while disabled and returns `GestureOutcome { blocked: true, .. }` so the shell shows a tooltip (`ha-disconnected-tooltip`).
  - `Renderer::set_desaturation(&mut self, gpu: &GpuContext, amount: f32)` (0 = normal, 1 = grey; the block and wall shaders mix toward luma × 0.6). Changing it requests one frame.
  - `PanelCtx.enabled = false` greys every control; `Throttle::reset()` drops the pending trailing value (review focus 4).
  - M1: `io_thread` keeps `desynced: bool`; when `ServerEnd::send` fails with `Full`, it sets it and, on the next tick with room, sends `ServerMsg::Snapshot` built from the core cache, then clears it.
  - M4: `MockHa::start_tls(scenario) -> MockHaHandle` (a rustls server through `tokio-rustls`, which is already in the tree via tokio-tungstenite; a direct dev-dependency of `testkit` gets an ADR 0031 addendum line). The **test-only** CA and `localhost` leaf (100-year validity, generated once with `openssl`) live in `crates/testkit/fixtures/tls/` with a README saying they protect nothing and must never be trusted outside tests.
- [ ] **Step 1: Failing tests.**
  - `disconnect::banner_and_blocked_taps`: MockHa with `drop_after_frames: Some(N)` (N = frames until the snapshot is out) → after the drop, `replica.connection() != Connected`, `banner_text` is `Some`, a tap on the lamp sends nothing and returns `blocked`.
  - `disconnect::reconnect_restores`: after the automatic reconnect, `controls_enabled()` is true, a tap sends a command, and the replica holds the resynced state.
  - `disconnect::slider_drag_drop_sends_nothing`: offer a value, drop the socket, `finish()` after `reset()` → `None`, and no `ClientMsg::Command` reaches the core after reconnect.
  - `io_thread::tests::full_queue_resyncs` (M1): capacity 2, push 5 deltas → the client eventually receives a `Snapshot` and its cache equals the core's.
  - `ha_integration::tls_with_custom_ca` (M4): connects with `ca_file` = the test CA; without it, the connection fails with a certificate error (`ConnectionState::Reconnecting`, never `Connected`).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement** the items above. The banner already exists (`connection_banner`); add the tooltip string to both `.ftl` files.
- [ ] **Step 4: M10.** Replace every `uses: owner/action@vN` in `.github/workflows/` with `@<40-char sha> # vN` (resolve with `gh api repos/<owner>/<action>/git/ref/tags/vN`).
- [ ] **Step 5: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 6: Commit** (two commits): `feat(app): grey out and lock controls while disconnected; resync after a full queue` and `ci: pin workflow actions to commit SHAs`.
- [ ] **Step 7: End of WP2.1.** CHANGELOG entry, set P2.1.1–P2.1.6 to ☑, open the PR `WP2.1: device kinds and interaction` with the 👤 sections of Tasks 2.1.2, 2.1.3, 2.1.5.

---

## WP2.2 Editor · branch `wp/2.2-editor`

### Task 2.2.1: Editor mode, plan view and undo (P2.2.1)

**Files:**
- Create: `crates/house/src/{edit.rs, cache.rs}`, `crates/render/src/plan_camera.rs`, `crates/ui/src/editor/mod.rs`
- Modify: `crates/app/src/{state.rs, shell.rs}`, `crates/house/src/lib.rs`
- Test: `crates/house/tests/edit.rs`, `crates/house/src/cache.rs`, `crates/render/src/plan_camera.rs`

**Interfaces:**
- Consumes: `House`, `validate`, `build_floor_meshes`, `build_wall_mesh`, `opening_pivots`, `OrbitCamera`.
- Produces:
  - `house::edit::EditCommand` (enum; this task: `MoveNode { floor: FloorId, node: NodeId, to: (f32, f32) }`, `SetWall { floor, wall: WallId, thickness: Option<f32>, height: Option<Option<f32>> }`, `Batch(Vec<EditCommand>)`; later tasks add variants). `fn floors(&self) -> SmallFloorSet` (affected floor ids; a `Vec<FloorId>` is fine, edits are rare).
  - `house::edit::EditStack::new(depth: usize)`, `fn apply(&mut self, house: &mut House, cmd: EditCommand) -> Result<Vec<FloorId>, EditError>`, `fn undo(&mut self, house: &mut House) -> Option<Vec<FloorId>>`, `fn redo(..)`, `fn can_undo/can_redo(&self) -> bool`, `UNDO_DEPTH = 200`. `apply` stores the inverse; it validates the result (`validate` + `build_geometry` of the affected floors) and rolls back on error: `EditError::{Invalid(HouseError), Geometry(GeometryError), NotFound(Box<str>)}`.
  - `house::cache::GeometryCache::new()`, `fn invalidate(&mut self, floor: &FloorId)`, `fn invalidate_all(&mut self)`, `fn get(&mut self, house: &House) -> Result<&HouseGeometry, GeometryError>` (rebuilds only invalidated floors), `fn rebuilt_last(&self) -> usize`.
  - `render::plan_camera::PlanCamera { center: Vec2, m_per_px: f32 }` with `uniform(&self, size, floor_elevation, top: f32) -> CameraUniform` (orthographic top-down, +Y up on screen), `screen_to_floor(&self, px: Vec2, viewport: Vec2) -> Vec2`, `floor_to_screen(..)`, `pan`, `zoom(factor, focus_px, viewport)`, `fit(bounds: Aabb, viewport)`.
  - `ui::editor::Editor { mode: EditorView::{Plan, Preview3d}, grid_m: f32, selection: Selection, stack: EditStack, tool: Tool }`; `Selection::{None, Node(FloorId, NodeId), Wall(FloorId, WallId), Opening(..), Object(..), Room(..)}`. `Tab` (or the toolbar button) switches between the plan view and the live 3D preview of the edited house (one viewport; decided to keep a single render target on Pi).
  - Keys: `Ctrl/Cmd+Z` undo, `Ctrl/Cmd+Shift+Z` redo, `E` toggles the editor (desktop only; touch mode in Task 2.2.9).
- [ ] **Step 1: Failing tests.**
  - `edit::undo_redo_roundtrip`: apply `MoveNode`, undo → house equals the original (`==`), redo → equals the edited one.
  - `edit::depth_is_200`: 205 applies → `undo` succeeds exactly 200 times.
  - `edit::invalid_edit_is_rolled_back` (review focus 3): moving `n2` onto `n1` → `Err(EditError::Invalid(..))`, house unchanged, `can_undo()` unchanged.
  - `edit::new_apply_clears_redo`.
  - `cache::rebuilds_only_changed_floor`: two-floor house, `get` → `rebuilt_last() == 2`; invalidate `eg`, `get` → `1`; `get` again → `0`.
  - `plan_camera::roundtrip`: `screen_to_floor(floor_to_screen(p)) ≈ p`; `fit` puts the bounds inside the viewport with 5 % margin.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** The editor draws the grid with the egui painter on top of the plan view (lines every `grid_m`, a stronger line every 1 m, hidden below 4 px spacing). After every edit the app takes `GeometryCache::get`, re-uploads with `Renderer::set_house`, and rebuilds `SceneObjects` (an edit is not a frame-path operation; allocation is fine there).
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): add undoable edit commands and per-floor geometry cache; editor plan view`

### Task 2.2.2: Wall drawing tool (P2.2.2) · 👤

**Files:**
- Create: `crates/house/src/snap.rs`, `crates/ui/src/editor/tools.rs`
- Modify: `crates/house/src/edit.rs`
- Test: `crates/house/tests/snap.rs`, `crates/house/tests/edit_walls.rs` (incl. proptest)

**Interfaces:**
- Consumes: Task 2.2.1.
- Produces:
  - `house::snap::snap(floor: &Floor, cursor: Vec2, prev: Option<SnapPrev>, opts: SnapOpts) -> Snap`, where `SnapPrev { from: Vec2, dir: Option<Vec2> }`, `SnapOpts { radius_m: f32, grid_m: f32, enabled: bool }` and `Snap { pos: Vec2, kind: SnapKind::{Endpoint(NodeId), OnWall(WallId, f32 /*t*/), RightAngle, Angle(f32), Grid, Free} }`. Priority 1 endpoint, 2 point on wall, 3 right angle to `prev.dir`, 4 15° steps from `prev.from`, 5 grid. `enabled = false` (Alt held) → `Free`. `radius_m` = 12 px converted by the plan camera.
  - `EditCommand::AddWallChain { floor, points: Vec<WallPoint>, thickness: f32 }` where `WallPoint::{Node(NodeId), New(f32, f32), OnWall(WallId, f32)}`. Applying it creates nodes, splits walls hit by `OnWall` at a new node (openings stay on the part whose span contains them), splits both walls at proper crossings, and merges points closer than 1 mm into existing nodes. An opening spanning a split point → `EditError::Refused("split-hits-opening")` (review focus 2).
  - `fn exterior_walls(floor: &Floor) -> Vec<WallId>` (walls bordering exactly one room; Task 2.2.3 calls it after a room is created and applies `EXTERIOR_THICKNESS` to those that still have the default interior thickness, inside the same undo batch).
  - Tool UX: click adds a point; live length label at the segment midpoint (`{len:.2} m`, egui painter); typing digits opens an inline numeric field, Enter fixes the segment length along the current direction; `Esc` or double click ends the chain; default thickness `INTERIOR_THICKNESS`, a toolbar field changes it.
- [ ] **Step 1: Failing tests.**
  - `snap::priority`: a cursor 5 cm from node `n1` and 3 cm from a wall snaps to `Endpoint(n1)`; far from nodes but near a wall → `OnWall`; with `prev.dir = +X` and the cursor at 88° → `RightAngle`; at 31° → `Angle(30°)`; empty floor → grid multiple of `grid_m`; `enabled: false` → `Free` at the cursor.
  - `edit_walls::chain_joins_existing_nodes`: a chain starting at `Node(n2)` shares it (node count +1 for a 2-point chain).
  - `edit_walls::t_junction_splits_wall` and `crossing_splits_both` (review focus 2): wall count and validation; the opening of the split wall keeps its world position.
  - `edit_walls::split_through_opening_is_refused`.
  - `edit_walls::proptest_chain_is_valid`: random chains of 2–6 points on a 20 m grid always produce a house that passes `validate` and `build_geometry`, or a typed `EditError` — never a panic.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement** the snap function (pure geometry) and the command. New ids: `n<k>` / `w<k>` with the smallest unused `k` per floor (`fn next_id(prefix, existing)` in `edit.rs`).
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: 👤 checkpoint.** PR section: "Draw your own ground floor with `floorlight --house ~/.config/floorlight/houses/mine.ron` → `E`, wall tool. Report: anything that snapped wrong, anything you could not draw, time it took." Add the row.
- [ ] **Step 6: Commit.** `feat(house): add wall chain drawing with snapping and wall splitting`

### Task 2.2.3: Room detection (P2.2.3)

**Files:**
- Create: `crates/house/src/rooms.rs`
- Modify: `crates/house/src/edit.rs` (`AddRoom`, `RenameRoom`, `DeleteRoom`), `crates/ui/src/editor/tools.rs`
- Test: `crates/house/tests/rooms.rs`

**Interfaces:**
- Consumes: the floor graph (`nodes`, `walls`).
- Produces:
  - `house::rooms::detect_room(floor: &Floor, p: Vec2) -> Result<Vec<NodeId>, RoomError>`; `RoomError::NotClosed { gaps: Vec<NodeId> }` (dangling nodes, degree 1, nearest first) and `RoomError::Outside`.
  - Algorithm: build the half-edge structure of the node graph (walls are node-joined after Task 2.2.2). For every directed edge `u→v`, the next edge is the outgoing edge of `v` with the smallest counter-clockwise turn from `v→u`. Walk all faces; keep faces with positive signed area (bounded, CCW). Return the boundary of the **smallest-area** face that contains `p` (even-odd test). No bounded face contains `p` → `NotClosed` if the floor has dangling nodes, else `Outside`.
  - `EditCommand::AddRoom { floor, boundary: Vec<NodeId>, name: String }` (id `r<k>`), plus rename and delete.
  - Tool UX: double click inside a region → name prompt (default `Room {k}`, i18n); `NotClosed` → a message and the gap nodes drawn as red rings for 3 s.
- [ ] **Step 1: Failing tests.**
  - `rooms::rectangle`: 4 walls → the 4 nodes in CCW order.
  - `rooms::shared_wall`: two rooms side by side; a point in each finds its own room; the shared wall is in both boundaries.
  - `rooms::l_shape`: 6-node L; a point in the inner corner region finds all 6.
  - `rooms::nested`: a closet (separate wall loop) inside a room; a point in the closet → the closet; a point in the room outside the closet → the outer loop.
  - `rooms::open_region_reports_gap`: 3 walls of a rectangle → `NotClosed { gaps: [two end nodes] }`.
  - `rooms::proptest_grid_rooms`: random axis-aligned rectangle subdivisions; every cell centre detects a face of exactly the cell's area (± 1e-3).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): detect rooms as the smallest enclosing face of the wall graph`

### Task 2.2.4: Openings tool (P2.2.4)

**Files:**
- Modify: `crates/house/src/edit.rs` (`AddOpening`, `SetOpening`, `DeleteOpening`), `crates/ui/src/editor/tools.rs`
- Test: `crates/house/tests/edit_openings.rs`

**Interfaces:**
- Consumes: `wall_holes` validation (through `build_geometry` in `EditStack::apply`), `Footprint::clear_span`.
- Produces:
  - `EditCommand::AddOpening { floor, wall, opening: Opening }`, `SetOpening { floor, wall, id, patch: OpeningPatch }` (`OpeningPatch` has `Option` fields for `offset, width, height, sill, hinge, swing, contact`), `DeleteOpening`.
  - `house::edit::opening_offset_at(floor, wall, p: Vec2, width: f32) -> f32` (the cursor projected on the wall axis, centred, clamped to the clear span).
  - Defaults: door 0.90 × 2.10, sill 0; window 1.00 × 1.20, sill 0.90.
  - Tool UX: hover a wall shows a ghost; click places; dragging a selected opening moves it along the wall (one undo step per drag); the properties panel edits width, height, sill, hinge, swing and the contact entity (picker from Task 2.2.7, a plain text field until then). A rejected edit shows the `EditError` text (`editor-opening-invalid`) and keeps the old values.
- [ ] **Step 1: Failing tests.**
  - `add_door_defaults`; `drag_moves_offset`; `overlapping_openings_are_rejected`; `opening_wider_than_wall_is_rejected`; `shortening_wall_under_opening_is_rejected` (review focus 3: `MoveNode` that makes the opening not fit → `Err`, house unchanged).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): add the openings tool with validation`

### Task 2.2.5: Floors management (P2.2.5)

**Files:**
- Create: `crates/ui/src/editor/floors.rs`
- Modify: `crates/house/src/edit.rs`, `crates/app/src/state.rs` (`active_floor`)
- Test: `crates/house/tests/edit_floors.rs`

**Interfaces:**
- Produces:
  - `EditCommand::{AddFloor { name, elevation, height }, RenameFloor { floor, name }, MoveFloor { floor, to_index }, DeleteFloor { floor }, SetFloorLevels { floor, elevation, height }}`. `AddFloor` defaults: elevation = top of the highest floor (+ its height), height 2.60. `DeleteFloor` also removes the views that reference the floor (restored by undo).
  - `AppState::active_floor: usize` + `set_active_floor(i)`; the floor switcher (egui segmented buttons, bottom-left) appears in the viewer and the editor once there are ≥ 2 floors. Its visual effect lands in Task 2.3.2; until then picking is limited to the active floor.
  - Delete asks for confirmation (`editor-floor-delete-confirm`, names the floor and its object count).
- [ ] **Step 1: Failing tests.** `add_floor_stacks_on_top`; `reorder_and_undo`; `delete_floor_removes_its_views_and_undo_restores_them`; `negative_height_is_rejected`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): manage floors in the editor; add the floor switcher`

### Task 2.2.6: Object library and transforms (P2.2.6)

**Files:**
- Create: `crates/house/src/presets.rs`, `crates/ui/src/editor/gizmo.rs`
- Modify: `crates/house/src/{parts.rs, edit.rs}`, `crates/ui/src/editor/mod.rs`
- Test: `crates/house/tests/presets.rs`, `crates/ui/src/editor/gizmo.rs`

**Interfaces:**
- Produces:
  - `house::presets::PRESETS: &[Preset]` with `Preset { id: &'static str, default_size: (f32, f32, f32), parts: &'static [PresetBox] }` and `PresetBox { min: [f32; 3], max: [f32; 3] }` in unit object space. Ids: `sofa`, `bed`, `table`, `kitchen`, `cabinet`, `tv`, `speaker`, `soundbar`, `server` (`ObjectKind::Server` uses the `server` preset: rack with unit lines). `object_parts` resolves `ObjectKind::Preset(id)`; an unknown id → a single box (and a `warn!` once).
  - Library entries: `Box`, `Cylinder`, every preset, every `LampKind`, every `SensorKind`. Sensor objects get `fov: Some(Fov { h_deg: 120.0, range_m: 6.0 })` for `Presence`, `None` otherwise; the FOV is drawn as a 2D wedge in the plan view only.
  - `EditCommand::{AddObject { floor, object }, SetObjectTransform { floor, id, pos, yaw, size }, DeleteObject, SetObjectPoints { floor, id, points }}` (LED strip points are edited as a polyline with the wall tool's snapping).
  - `ui::editor::gizmo::Gizmo` (2D, plan view): drag the body → move (grid snap; `Alt` free); the ring handle → yaw with 15° snap (`Alt` free); corner handles → x/y size, a side slider → z size. `fn interact(&mut self, ui: &egui::Ui, cam: &PlanCamera, obj: &Object) -> Option<Transform>`; `fn round_cm(v: f32) -> f32` applies 1 cm precision to every value it emits. Numeric fields (x, y, z, yaw, size) in the properties panel use the same rounding.
- [ ] **Step 1: Failing tests.** `presets::every_preset_has_parts_inside_unit_box`; `presets::unknown_preset_is_one_box`; `gizmo::rotate_snaps_to_15`; `gizmo::values_round_to_cm`; `edit::add_and_transform_object_undo`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): add the object library, presets and transform gizmo`

### Task 2.2.7: Entity assignment (P2.2.7)

**Files:**
- Create: `crates/ui/src/editor/picker.rs`
- Modify: `crates/protocol/src/msg.rs`, `crates/ha/src/client.rs`, `crates/core/src/core.rs`, `crates/testkit/src/mock_ha.rs`, `crates/house/src/edit.rs` (`SetEntity`)
- Test: `crates/ha/tests/registry.rs`, `crates/testkit/tests/mock_ha.rs`, `crates/ui/src/editor/picker.rs`

**Interfaces:**
- Produces:
  - Protocol: `ClientMsg::ListEntities { req: u32 }`, `ServerMsg::EntityList { req: u32, source: ListSource::{Registry, States}, entities: Vec<EntityInfo> }`, `EntityInfo { id: EntityRef, name: Box<str>, device: Option<Box<str>> }`. `PROTOCOL_VERSION` stays 1 (no released peer yet; noted in CHANGELOG).
  - HA client: `Input::ListRegistry { req, now_ms }` sends `config/entity_registry/list` and `config/device_registry/list`; `Outputs.entity_list: Option<(u32, Result<Vec<EntityInfo>, Box<str>>)>`. On an error result (e.g. `unauthorized`) the core answers from its entity cache (`friendly_name` attribute, else the entity id) with `ListSource::States`.
  - Mock HA: answers both registry commands from the scenario entities; `Faults.deny_registry: bool` returns `{"success": false, "error": {"code": "unauthorized"}}`.
  - `ui::editor::picker::EntityPicker::filter(items: &[EntityInfo], query: &str, accepts: &dyn Fn(&str /*domain*/) -> bool) -> Vec<usize>`: case-insensitive substring match on name, entity id and domain; ranked: id prefix match, name prefix match, other matches; max 50 results. `accepts` comes from the registry: the domains any kind matching the object's `ObjectKind` accepts (`Lamp(_)` → `light`; box/preset/cylinder → `switch`, `input_boolean`, `light`, and any on/off domain; sensor objects → `sensor`, `binary_sensor`).
  - `EditCommand::SetEntity { floor, target: EntityTarget::{Object(ObjectId), OpeningContact(WallId, OpeningId)}, entity: Option<Entity> }` stores `Entity("…")`.
- [ ] **Step 1: Failing tests.** `registry::list_uses_registry`; `registry::denied_falls_back_to_states` (Mock HA `deny_registry`); `picker::ranks_prefix_first`; `picker::filters_by_domain`; `edit::set_entity_roundtrips_through_ron` (saved file contains `entity: Some(Entity("light.x"))`).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ui): add the entity picker backed by the HA registry with a state-list fallback`

### Task 2.2.8: Save with basic backups (P2.2.8)

**Files:**
- Modify: `crates/house/src/io.rs`, `crates/app/src/shell.rs` (`Ctrl/Cmd+S`, dirty marker, save on leaving the editor)
- Test: `crates/house/src/io.rs` (unit)

**Interfaces:**
- Consumes: `write_atomic`, `Paths.backups_dir`.
- Produces:
  - `house::io::save_with_backup(path: &Path, h: &House, backups: &Path, keep: usize) -> Result<Option<PathBuf>, HouseError>`: if `path` exists, copy it to `backups/<stem>.<unix_ms>.ron` first (create the dir), then `save`; prune to the newest `keep` backups of that stem. Returns the backup path.
  - `house::io::load_with_backup(path, backups) -> Result<House, HouseError>`: if `schema_of(text) < SCHEMA_VERSION`, write the backup before migrating. Internally `load_with_backup_at(path, backups, current: u32)` so the test can simulate a newer schema.
  - `BACKUP_KEEP = 20`.
- [ ] **Step 1: Failing tests.** `backup_before_save`; `keeps_last_20` (25 saves → 20 files, the newest kept); `crash_during_temp_write_keeps_old_file` (the write closure fails after writing half the bytes → the target still parses as the old house and no temp file is left); `migration_writes_backup_first` (with `current = 2`, a schema-1 file gets a backup before the migrate call fails/succeeds).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): save atomically with rotating backups`

### Task 2.2.9: Touch editor mode with PIN (P2.2.9) · 👤 🧪

**Files:**
- Create: `crates/app/src/{touch_lock.rs, config.rs}`
- Modify: `crates/app/Cargo.toml` (+ `ring`), `docs/decisions/0031-…md` (addendum 5), `crates/ui/src/editor/mod.rs`
- Test: `crates/app/src/touch_lock.rs`, `crates/app/src/config.rs`

**Interfaces:**
- Produces:
  - `app::config::DeviceConfig { touch_editor: Option<TouchEditorConfig> }` read from and written to `config.toml` (`[touch_editor] pin = "sha256$<salt hex>$<hash hex>"`); unknown keys are preserved (`toml::Table` round trip). P6.1.1 extends this struct.
  - `app::touch_lock::PinHash::new(pin: &str) -> Result<Self, PinError>` (4–8 ASCII digits, else `PinError::Format`; 16-byte salt from `ring::rand::SystemRandom`; hash = SHA-256(salt ‖ pin) via `ring::digest`), `fn verify(&self, pin: &str) -> bool` (constant-time compare), `Display`/`FromStr` for the config string.
  - `TouchLock { unlocked_at: Option<u64>, last_input_ms: u64 }` with `unlock(&mut self, hash, pin, now_ms) -> bool`, `on_input(now_ms)`, `is_unlocked(now_ms) -> bool` (false after `TOUCH_LOCK_MS` without input), `next_lock_ms() -> Option<u64>` (the shell wakes for it).
  - `EditorScope::{Full, Touch}`: `Touch` allows only `SetObjectTransform` (move/rotate; no size) and `SetEntity`; every other tool is hidden and `EditStack::apply` refuses other commands (`EditError::Refused("touch-scope")`). The scope is `Touch` when `--touch-editor` is passed (kiosk mode, P6.3.2, will set it automatically). The PIN is set in the full editor (`Settings → Touch editor PIN`).
  - ADR 0031 addendum 5: `ring` 0.17 (pinned to the version already in `Cargo.lock`, `default-features = false`, features `std`), reason: SHA-256 and a system RNG without a new crate in the tree.
- [ ] **Step 1: Failing tests.** `pin_format` (3 and 9 digits, letters → `Err`); `verify_roundtrip`; `different_salts_differ`; `config_string_roundtrip`; `locks_after_two_minutes_idle` (unlock at 0, input at 60 000, still unlocked at 179 999, locked at 180 000); `touch_scope_refuses_wall_edits`; `config_preserves_unknown_keys`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** The PIN pad is an egui grid of 10 large buttons (≥ 48 px), no system keyboard needed.
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: 👤 🧪 checkpoint.** PR section: "Mouse emulation only (no touch hardware yet): `floorlight --touch-editor`, unlock with your PIN, move a lamp, assign an entity, wait 2 min → locked. Not verified on touch hardware." Add the row.
- [ ] **Step 6: Commit.** `feat(app): add the PIN-protected touch editor mode`
- [ ] **Step 7: End of WP2.2.** CHANGELOG, ☑ P2.2.1–P2.2.9, PR `WP2.2: editor` with the 👤 sections of Tasks 2.2.2 and 2.2.9.

---

## WP2.3 Views · branch `wp/2.3-views`

### Task 2.3.1: Wall cutaway (P2.3.1) · 👤

**Files:**
- Create: `crates/render/src/{slots.rs, views.rs}`
- Modify: `crates/render/src/{scene.rs, renderer.rs, limits.rs}`, `crates/render/src/shaders/{common.wgsl, walls.wgsl, edges.wgsl}`, `crates/house/src/{floors.rs, edges.rs}` (carry the wall tag into edges), `crates/app/src/state.rs`
- Test: `crates/render/src/views.rs`, `crates/render/tests/snapshots.rs`, `crates/render/tests/pipelines.rs`

**Interfaces:**
- Consumes: `Mesh.wall_index` tags, `WallMesh.walls`, `HouseGeometry`.
- Produces:
  - `MeshVertex { pos, normal, material, slot: u32 }`, `EdgeInstance { a, b, slot: u32 }`. Slot layout: one slot per wall (in `HouseGeometry` order) followed by one slot per floor (floor and ceiling meshes). `render::slots::SlotLayout { walls: Vec<(FloorId, WallId, u32)>, floors: Vec<(FloorId, u32)> }` from `scene_mesh`.
  - `render::slots::SlotState { cap_z: f32 /* absolute z cap */, z_offset: f32, dim: f32 /* 1 = normal */, visible: f32 }`; `SlotTexture` = `Rgba32Float`, width 256, height `ceil(n / 256)` (≤ 2048 content-texture rule ⇒ ≤ 524 288 slots); written with one `queue.write_texture` per changed row. Vertex shaders: `textureLoad(slot_tex, vec2(slot % 256, slot / 256), 0)`; `z = min(z, cap_z)` where `cap_z` is an **absolute** z (the CPU adds the floor elevation, so the shader needs no floor data), then `z += z_offset`; `visible == 0` collapses the vertex to clip-space w = 0 (discarded); `dim` mixes the colour toward the background.
  - Check against Pi limits: vertex-stage texture sampling is required on GLES 3.0+ (≥ 16 units) and WebGL2; add an assertion to `limits.rs` tests that `max_sampled_textures_per_shader_stage ≥ 1` in `pi_limits()`.
  - `render::views::WallMode::{Auto, AllHigh, AllLow}`; `fn cutaway_targets(walls: &[WallInfo], eye: Vec3, mode: WallMode, out: &mut Vec<f32>)` where `WallInfo { slot, centre: Vec2, outward: Vec2, base_z: f32, top_z: f32 }`. `outward` = the wall normal pointing away from its floor's centroid. In `Auto`, a wall is low when `dot(outward, normalize(eye.xy − centre)) > CUTAWAY_DOT`; low = `base_z + PLINTH_M`.
  - `AppState` keeps a `Tween` per wall cap (`CUTAWAY_MS`), retargeted when the camera crosses the threshold; no allocation per frame (`out` and the tween vec are reused).
  - UI: a three-state toggle (icons + tooltips `walls-auto`, `walls-high`, `walls-low`) top-right.
- [ ] **Step 1: Failing tests.**
  - `views::auto_lowers_camera_facing_walls`: a 4-wall room, eye at (+10, 0, 5) → only the +X wall is low; eye straight above (eye.xy == centre) → no wall low (the direction is undefined; treat `length < 1e-3` as not facing).
  - `views::all_high_all_low`.
  - `pipelines::slot_texture_size`: 600 slots → 256 × 3.
  - Snapshots `cutaway_n`, `cutaway_e`, `cutaway_s`, `cutaway_w` (bench house ground floor, `Auto`, camera at yaw 0/90/180/270, pitch 45).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** `Renderer::set_slot_states(&mut self, gpu, changes: &[(u32, SlotState)])` mirrors `update_instances` (contiguous rows in one write, no allocation).
- [ ] **Step 4: Run** `cargo test --workspace`, `alloc_orbit` (cutaway active while orbiting: still 0 allocations in floorlight code), and `--bench orbit` on the Mac. Expected: PASS; orbit p95 within 10 % of the phase 1 report (`docs/perf/`). Report the numbers in the PR.
- [ ] **Step 5: 👤 checkpoint.** The four snapshots + "Is the plinth height right? Is 250 ms right? Does Auto pick the walls you expect?" Add the row.
- [ ] **Step 6: Commit.** `feat(render): add the wall cutaway with an animated plinth`

### Task 2.3.2: Floor views and exploded view (P2.3.2) · 👤

**Files:**
- Modify: `crates/render/src/views.rs`, `crates/app/src/state.rs`, `crates/ui/src/editor/floors.rs` (switcher drives the view)
- Test: `crates/render/src/views.rs`, `crates/render/tests/snapshots.rs`

**Interfaces:**
- Consumes: Task 2.3.1 slots, Task 2.2.5 `active_floor`.
- Produces:
  - `views::FloorView::{Normal { active: usize }, Exploded}`; `fn floor_states(floors: &[(f32 /*elevation*/, f32 /*height*/)], view: FloorView) -> Vec<FloorVisual>` with `FloorVisual { visible: bool, dim: f32, z_offset: f32 }`: Normal → active `dim 1`, below `BELOW_DIM`, above hidden; Exploded → all visible, `z_offset_i = Σ_{j<i} (EXPLODED_GAP − 1) × height_j`, walls forced to `AllLow`.
  - Object instances follow their floor: hidden → model scaled to zero, dimmed → colour × dim, offset → translated (computed on the CPU from `FloorVisual`, written through `update_instances` only when the view changes or animates).
  - Floor switch animation: `dim`, `visible` (as a fade on `dim`, then hide) and `z_offset` tween over `FLOOR_SWITCH_MS`.
  - `views::OverlayFilter::{All, ImportantOnly}`; `FloorView::Exploded` yields `ImportantOnly`. Phase 4 overlays read it (P4.1.1); in phase 2 it only exists and is tested.
  - Picking honours the view: only the active floor (Normal) or all floors with their offset (Exploded).
- [ ] **Step 1: Failing tests.** `floor_states_normal` (3 floors, active 1); `floor_states_exploded` (offsets for heights 2.6 / 2.5: 0, 1.3, 2.55); `exploded_forces_walls_low`; `exploded_filters_overlays`; `picking_ignores_hidden_floors`; snapshots `floors_normal_upper` and `floors_exploded` (bench house, 2 floors).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** Toolbar button `view-exploded` toggles; the floor switcher sets `Normal { active }`.
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: 👤 checkpoint.** Snapshots + "Is the dimmed lower floor readable? Is the exploded gap right?" Add the row.
- [ ] **Step 6: Commit.** `feat(render): add floor views and the exploded view`

### Task 2.3.3: Saved views and room focus (P2.3.3)

**Files:**
- Modify: `crates/house/src/{model.rs, edit.rs}` (`SaveView`, `DeleteView`, `SetHomeView`), `crates/render/src/camera.rs` (`OrbitCamera::animate_to`), `crates/app/src/state.rs`
- Test: `crates/render/src/camera.rs`, `crates/app/src/state.rs`, `crates/house/tests/edit.rs`

**Interfaces:**
- Produces:
  - `View.home: bool` (Task 2.1.1 field) — at most one home view per floor (`validate` enforces it). On start and on a floor switch, the camera goes to that floor's home view if one exists, else `OrbitCamera::framing`.
  - `OrbitCamera::animate_to(&mut self, target: CameraPose, now_ms: u64)`; `CameraPose { target: Vec3, yaw_deg, pitch_deg, distance }`; `update` interpolates over 400 ms ease-out (yaw along the shorter arc) and reports `is_moving` while it runs; any user gesture cancels it.
  - `house::rooms::room_at(floor: &Floor, p: Vec2) -> Option<&Room>` (point in the room polygon) and `room_bounds(floor, room) -> Aabb`.
  - `AppState`: `Gesture::DoubleTap(px)` → ray to the active floor plane → `room_at` → push the current pose on a one-deep "previous" slot and animate to a pose that frames the room bounds (pitch 60°, current yaw). A double tap outside any room restores the previous pose (no-op if none).
  - Editor: "Save view" (name prompt) and "Set as home view" in the view menu; views listed in a dropdown in the viewer.
- [ ] **Step 1: Failing tests.** `camera::animate_to_reaches_pose_in_400ms`; `camera::shorter_arc` (350° → 10° goes through 0°); `camera::gesture_cancels_animation`; `state::double_tap_room_focuses_and_back_returns`; `edit::two_home_views_on_one_floor_are_invalid`; `rooms::room_at_concave`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): add saved views, home view per floor and room focus`
- [ ] **Step 6: End of WP2.3.** CHANGELOG, ☑ P2.3.1–P2.3.3, PR `WP2.3: views` with the 👤 sections and the orbit numbers.

---

## WP2.4 Sweet Home 3D import · branch `wp/2.4-sh3d`

### Task 2.4.1: SH3D importer (P2.4.1) · 👤

**Files:**
- Create: `crates/house/src/import/{mod.rs, sh3d.rs}`
- Modify: `crates/house/Cargo.toml` (feature `import-sh3d = ["dep:zip", "dep:roxmltree"]`), `Cargo.toml` (`zip = { version = "=9.x.y", default-features = false, features = ["deflate"] }`, `roxmltree = { version = "0.21", default-features = false, features = ["std"] }`; exact versions verified with `cargo search` at implementation time), `docs/decisions/0031-…md` (addendum 6: the pins and features)
- Test: `crates/house/tests/sh3d.rs` (feature-gated), fixture built in the test

**Interfaces:**
- Consumes: `House` model, `validate`, `build_geometry`, `rooms::detect_room` (optional room re-detection).
- Produces:
  - `house::import::Importer` trait (ADR 0027): `fn id(&self) -> &'static str; fn extensions(&self) -> &'static [&'static str]; fn import(&self, bytes: &[u8]) -> Result<Import, ImportError>`; `Import { house: House, report: ImportReport }`; `ImportReport { floors, walls, openings, rooms, objects: u32, skipped: BTreeMap<Box<str>, u32> }`; `ImportError::{NotAZip, NoHomeXml, Xml(String), Invalid(HouseError)}`.
  - `house::import::sh3d::Sh3dImporter` mapping (cm → m, SH3D y down → floorlight y up: `y_m = −y_cm / 100`, angles in radians → `yaw_deg = −angle.to_degrees()`):

    | Home.xml | floorlight |
    |---|---|
    | `<level id name elevation height>` | `Floor` (no levels → one floor `eg`, height = `<home wallHeight>` or 2.50) |
    | `<wall xStart yStart xEnd yEnd thickness height level>` | `Wall`; endpoints within 1 cm merge into one node |
    | `<doorOrWindow x y angle width depth height elevation level doorOrWindow modelMirrored>` | `Opening` on the nearest parallel wall within `thickness/2 + depth/2 + 5 cm`; `offset = t − width/2`; kind = `Door` if `elevation < 0.05 m` else `Window`; `hinge = Right` if `modelMirrored`, else `Left`; `sill = elevation` |
    | `<room name level><point x y/>…</room>` | `Room`; points snap to wall nodes within 2 cm, otherwise new nodes |
    | `<pieceOfFurniture x y elevation angle width depth height level>` | `Object { kind: Box, pos: (x, y, elevation), yaw, size: (width, depth, height) }` |
    | `<furnitureGroup>` | its children, flattened |
    | anything else (`<light>` counts as furniture too, `<label>`, `<dimensionLine>`, `<polyline>`, `<camera>`, …) | counted in `skipped` |

  - Doors or windows that match no wall are counted in `skipped["doorOrWindow-without-wall"]`; zero-length walls and non-finite numbers are skipped and counted (review focus 5). The result always passes `validate`.
- [ ] **Step 1: Failing tests** (fixture: the test writes a CC0 `Home.xml` string into an in-memory zip with `zip::ZipWriter`; no binary file in the repo):
  - `sh3d::two_levels_walls_door_window_room_furniture`: counts in the report, wall endpoints shared, door hinge, window sill, room boundary nodes, furniture yaw sign.
  - `sh3d::not_a_zip` → `NotAZip`; `sh3d::zip_without_home_xml` → `NoHomeXml` (message mentions Sweet Home 3D ≥ 5.3).
  - `sh3d::nan_and_zero_length_are_skipped` (review focus 5).
  - `sh3d::unknown_elements_are_counted`.
  - `sh3d::result_builds_geometry`: `build_geometry(&import.house)` is `Ok`.
- [ ] **Step 2: Run** `cargo test -p floorlight-house --features import-sh3d`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace --all-features` and `cargo deny check`. Expected: PASS.
- [ ] **Step 5: 👤 checkpoint (optional).** PR section: "If you have a Sweet Home 3D file: `floorlight --import path/to/file.sh3` (after Task 2.4.2) and send the report line and a screenshot." Add the row.
- [ ] **Step 6: Commit.** `feat(house): add the Sweet Home 3D importer`

### Task 2.4.2: Import user interface (P2.4.2)

**Files:**
- Create: `crates/app/src/import.rs`, `crates/ui/src/file_browser.rs`
- Modify: `crates/app/Cargo.toml` (+ `rfd`, feature `file-dialog` on by default), `crates/app/src/args.rs` (`--import <file>`, `--kiosk`), `Cargo.toml`, `docs/decisions/0031-…md` (addendum 7: `rfd`, pinned, `default-features = false`, features `xdg-portal` + `tokio` on Linux so no GTK is linked; justification: native dialogs on macOS and Linux)
- Test: `crates/ui/src/file_browser.rs`, `crates/app/src/args.rs`, `crates/app/tests/import.rs`

**Interfaces:**
- Consumes: `Importer`, `Sh3dImporter`, `Editor`, `save_with_backup`.
- Produces:
  - `app::import::import_file(path: &Path, importers: &[&dyn Importer]) -> Result<Import, ImportError>` (by extension, case-insensitive).
  - `ui::file_browser::FileBrowser::new(roots: Vec<PathBuf>, extensions: &[&str])` with `show(&mut self, ui) -> Option<PathBuf>`; it never leaves its roots (canonicalised paths; `..` and symlinks out of the roots are refused). Roots in kiosk mode: `/media`, `/run/media` (those that exist).
  - Menu `File → Import…`: desktop → `rfd::FileDialog` (runs on the main thread on macOS, as rfd requires); `--kiosk` → `FileBrowser`. `--import <file>` does the same headlessly at start.
  - The result opens in the editor as a new, unsaved house named after the file; the first save asks for a name and writes `houses/<slug>.ron` (never overwrites without confirmation). The report shows as a toast (`import-report` with the counts).
- [ ] **Step 1: Failing tests.** `file_browser::stays_inside_roots` (a symlink to `/etc` inside a temp root is not listed / not enterable); `file_browser::filters_extensions`; `args::import_and_kiosk_flags`; `import::by_extension` (`.SH3` works, `.txt` → `ImportError::Unsupported`).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace --all-features`, `cargo deny check`, wasm check. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): add the import dialog and the kiosk file browser`
- [ ] **Step 6: End of WP2.4 and phase 2.** CHANGELOG, ☑ P2.4.1–P2.4.2, PR `WP2.4: Sweet Home 3D import`. Then the loop goes to mode B (phase 2 review).

---

## Dependencies and order

```
WP2.1:  2.1.1 → 2.1.2 → 2.1.3 → 2.1.4 → 2.1.5 → 2.1.6
WP2.2:  2.2.1 → 2.2.2 → 2.2.3 → 2.2.4 ; 2.2.1 → 2.2.5 ; 2.2.1 → 2.2.6 → 2.2.7 → 2.2.9 ; 2.2.1 → 2.2.8
WP2.3:  2.3.1 → 2.3.2 → 2.3.3   (2.3.2 uses 2.2.5's active floor; 2.3.3 uses 2.2.3's rooms)
WP2.4:  2.4.1 (needs 2.2.3, 2.2.4) → 2.4.2 (needs 2.2.8)
```

Recommended order: WP2.1 → WP2.2 → WP2.3 → WP2.4, each stacked on the previous branch while its PR is not merged yet. WP2.1 and WP2.2 touch `AppState` in different places; WP2.2 is branched from WP2.1 to avoid conflicts in `object_instances`.

## Decisions taken in this plan (owner delegation, recorded in the ADR addenda named above)

| # | Decision | Alternatives | Why |
|---|---|---|---|
| D1 | `DeviceKind` lives in `floorlight-ui` (it takes `&mut egui::Ui`); pure visual maths in `floorlight-core::visual` | trait in core with an abstract panel | the to-do fixes the egui signature; core stays egui-free |
| D2 | `on_tap(&self, &Replica, &EntityRef)` instead of `on_tap()` | stateless `on_tap()` | a relative toggle needs the current view (phase 1 review focus 2) |
| D3 | Additive house fields, schema stays 1 (ADR 0013 addendum) | schema 2 + migration | old files load unchanged; no released build reads the file yet |
| D4 | Lamps, presets, door leaves and LED strips are block instances (cube + cylinder) | a new mesh pipeline per object type | no new pipeline, animations are instance writes, Pi-friendly |
| D5 | Cutaway and floor views through a per-vertex slot and an `Rgba32Float` slot texture read in the vertex shader | rebuilding wall meshes per animation frame; storage buffers | no rebuild, no allocation; storage buffers are not available in WebGL2 vertex shaders |
| D6 | One viewport: `Tab` switches between plan view and live 3D preview | split view with two render passes | keeps one MSAA target on the Pi; revisit if the owner wants a split |
| D7 | PIN hash with `ring` (already in the tree) | `sha2` + `getrandom` | no new crates in `Cargo.lock` |
| D8 | Registry listing through new protocol messages, fallback to the state list in the core | UI asks HA directly | the UI never talks to HA (CLAUDE.md) |
| D9 | `PROTOCOL_VERSION` stays 1 for the new messages | bump to 2 | no released peer exists; the hub (phase 3) ships with them |
