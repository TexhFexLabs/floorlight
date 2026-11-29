# Phase 5 – Light and sun: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. In this project the owner chose native execution (CLAUDE.md): one session implements every task itself; a fresh agent reviews the finished phase.

**Status:** approved by the owner on 2026-11-29 (Q1: A, Q2: A, Q3: A).

**Goal:** lit lamps glow (billboard, floor decal, spot cone, LED line glow) in one additive instanced pass; the live sun throws a cached shadow map through the real windows; Blueprint dark and light themes come from theme files and switch at sunrise and sunset; quality presets trade MSAA, shadow size and render scale.

**Architecture:**
- **Glow is a second view of the emitter slots.** `object_instances` already gives every lamp an `Emitter` part whose `BlockInstance.emissive` carries the light's colour × brightness. It now also returns one `GlowSource` per emitter (kind, anchor, size). The renderer keeps a `GlowInstance` buffer and a slot → glow index table; `stage_instances` copies the emitter's emissive into its glow instance, so glow follows the light state, the cutaway and the floor views with no new code in `ui` and no per-frame allocation. One extra pass after the edges: one instanced draw of a unit quad (billboard, decal and line kinds switch in the vertex shader) and one instanced draw of a u16 cone mesh, additive blending, depth test on, depth write off.
- **The sun lives on the core host.** HA's `get_config` already reaches `ha::client` (`HaCoreConfig`). A sans-io `floorlight-core::sun::SunTracker` turns it plus the host clock into a `SunState { azimuth_deg, elevation_deg, day }`, recomputed every 60 s, and the core broadcasts `ServerMsg::Sun` only when the sun has moved ≥ 1° or `day` flipped (**Q1**). Clients (native, web) store it in the replica and never see the location; the web bundle does not grow by the SPA code.
- **The shadow map is a cached depth texture.** `render::shadow` owns a `Depth32Float` square map (2048², 1024² at Low), an orthographic light matrix fitted to the house bounds, and a dirty flag. The map is re-rendered in the frame after `Sun` changed, after `set_house`, and while a door or window leaf animates; it is skipped below the horizon. Walls, floors, blocks and the per-floor `ceiling_shadow_only` mesh (never drawn in the main pass) cast; the main pass samples it with a comparison sampler and 3×3 PCF in the key-light term of `shade()`. Shadows use the unexploded, uncut geometry: the sun shines through the real house even while the view lowers walls.
- **Themes are files on the core host, palettes on the wire.** `crates/app/themes/blueprint-{dark,light}.toml` are embedded; user themes live in `<config>/themes/*.toml` (the bundle importer already writes there). The core host parses them and sends the two resolved palettes plus the mode in `ServerMsg::Theme` (**Q2**). The UI picks dark or light from the mode and `SunState.day`, rebuilds the render palette and the egui visuals on a flip (not per frame).
- **Quality is per device.** `Quality { Low, Medium, High, Auto }` in `config.toml` (native) and the `Host` preferences (web). It decides MSAA, shadow size, render scale and whether cones are drawn. Auto picks Low on the GL backend or a V3D adapter, High otherwise, and steps one level down after 3 s of interaction frames over the threshold (**Q3**).

**Tech stack:** as phase 4. One new dependency, already named in SPEC §14 and ADR 0019: `solar-positioning = "=0.8.0"` with `default-features = false, features = ["std"]` (no `jiff`: the Julian date is computed from Unix milliseconds by hand, ΔT from `solar_positioning::delta_t::estimate`). It goes into `floorlight-core` only and needs ADR 0031 addendum 15 in the PR that adds it. No new crate for themes (`toml` is already a dependency of `floorlight-app`), none for colours (hex parsing by hand).

**Spec:** [`docs/SPEC.md`](../../SPEC.md) (§4 phase 5, §6 `light`, §7 budgets, §8.2 rendering, §9 settings, §11 themes). To-dos and acceptance criteria: [`../phase-5-light-sun.md`](../phase-5-light-sun.md). ADRs 0003, 0013, 0017, 0019, 0024, 0031, 0035, 0036. Executors read all of them. Each task maps to one to-do ID.

## Owner questions (answer before WP5.2 starts; WP5.1 does not depend on them)

| # | Question | Options | Recommendation |
|---|---|---|---|
| Q1 | Where is the sun computed? | **A** core host, `ServerMsg::Sun` broadcast; **B** every client from lat/lon sent to it | **A**: one clock, one computation, the location stays on the host, the wasm bundle does not grow, the 1° rule is applied once |
| Q2 | Theme file format and where it is parsed | **A** TOML parsed on the core host, palettes sent in `ServerMsg::Theme`; **B** RON parsed in `floorlight-ui` | **A**: `toml` is already in `app`, the web client cannot read files anyway, user themes need no client update |
| Q3 | Auto quality step-down threshold | **A** orbit p95 > 33.3 ms (the Pi orbit budget) over 3 s; **B** the ZimaBoard budget 16.7 ms | **A**: 16.7 ms would step down on any 60 Hz panel that misses a vsync; the venue budgets are checked by the bench, not at runtime |

## Global constraints

- Everything from the phase 1–4 constraints still holds:
  - the wasm rule: `core`, `ha`, `protocol`, `house`, `render`, `ui`, `sources` build for `wasm32-unknown-unknown`; no tokio, no `std::fs`, no OS clock in their non-feature-gated code (the sun tracker gets `now_unix_ms` passed in);
  - zero allocations per frame in the render path, the core and the replica (ADR 0036). This phase adds glow updates, the shadow pass and the sun tracker to the checked scope (`alloc_orbit` gets lamps on and a sun);
  - Pi limits, u16 indices, content textures ≤ 2048 (the shadow map is one), window-sized targets ≤ 4096 (the scaled colour target, ADR 0035);
  - render on demand, idle = 0 frames. A `Sun` message requests one frame only if it changes the picture (shadow dirty or theme flip); the 60 s sun tick itself never draws;
  - the pre-commit trio and Conventional Commits.
- WebGL2 must keep working: no storage buffers, no compute; the comparison sampler and `textureSampleCompareLevel` are allowed (WebGL2 has depth compare). Every task that touches `render` or `ui` runs `cargo check -p floorlight-web --target wasm32-unknown-unknown`.
- Without a `Sun` (HA not connected yet, no location) the picture is exactly today's: fixed key light, no shadow pass. All existing snapshots stay valid; new snapshots set the sun explicitly.
- House schema stays 1, `PROTOCOL_VERSION` stays 1 (no released peer); new protocol data goes into new variants (`Sun`, `Theme`) and new `HubSettings` fields with `#[serde(default)]`.
- Fixed values (the optics checkpoints may tune the visual ones; the change then goes into this table in the same PR):

  | Constant | Value | Where |
  |---|---|---|
  | `SUN_TICK_MS` | 60 000 | `core::sun` |
  | `SUN_MOVE_DEG` | 1.0 (angle between the old and new sun direction) | `core::sun` |
  | `DAY_ELEVATION_DEG` | −0.833 (sunrise/sunset with standard refraction) | `core::sun` |
  | refraction | standard (1010 hPa, 10 °C) | `core::sun` |
  | sun direction | `a = azimuth + north_deg` clockwise from +Y; `dir = (sin a · cos e, cos a · cos e, sin e)`, z up | `render::sun_direction` |
  | shading | no sun: today's fixed key; day: key = sun, `0.4 + 0.8 · lambert · shadow` (owner, 2026-11-29; was `0.55 + 0.45 ·`, the patch was too faint); night: `0.45` flat; no shadow pass while the direction is below the horizon (review N1) | `shaders/common.wgsl`, `render::renderer` |
| shadow bounds | walls, floors, ceiling slabs and every object instance (review N2) | `render::renderer` |
  | shadow map | 2048² (High), 1024² (Medium, Low), `Depth32Float`, 3×3 PCF, depth bias constant 2 / slope 2.0 | `render::shadow` |
  | glow: billboard | floor/table/generic lamps, radius 0.6 m at the emitter centre, falloff `(1 − r²)²` | `render::glow` |
  | glow: decal | ceiling/pendant: disc radius 1.5 m; spot: 0.5 m; on the floor slab top below the lamp | `render::glow` |
  | glow: cone | spot, height 2.0 m or down to the floor, half angle 20°, 16 segments, alpha 0.25 | `render::glow` |
  | glow: line | LED strip segment, camera-facing quad 0.12 m wide | `render::glow` |
  | glow intensity | `emissive.rgb × emissive.a × GLOW_GAIN`, `GLOW_GAIN` 0.6; × (1 − desaturation) | `shaders/glow.wgsl` |
  | quality presets | Low: MSAA 1×, shadow 1024, scale 0.75, no cones · Medium: 4×, 1024, 1.0 · High: 4×, 2048, 1.0 | `render::quality` |
  | Auto | Low on `Backend::Gl` or adapter name containing `V3D`, else High; one step down when the p95 of a 3 s window of interaction frames exceeds 33.3 ms, i.e. more than 5 % of its frames are slower (Q3, review M1); never steps up in a session | `ui::app::quality` |

Notes from the phase 5 review (`docs/reviews/phase-5.md`):
- The built-in dark theme file matches the old placeholder within 0.006 linear, which is about 1/255 in sRGB at those values (N3); the placeholder stays for snapshots until a cleanup.
- Glow has its own instance buffer: a flush writes two ranges (block instances and glows), not one (N6).
- Test names as implemented (N7): `glow_follows_staged_emissive` (the allocation half is in `alloc_orbit`), `glow_adds_one_draw_per_kind_group`, `shadow_only_ceiling_casts_but_is_not_drawn`, one `sun_times_of_day` test for the four sun snapshots with morning az 120°/el 35° and evening az 270°/el 20° (at az 90° no light enters a south or west window of the test house), and `themes_dark_and_light` for the two theme snapshots.
- New `HubSettings` fields and the `Sun`/`Theme` messages need the hub and every client updated together (postcard is positional, `#[serde(default)]` does not help); accepted while there is no release (M6). Themes are imported from the settings in P6.1.1 (M5).

## Review focus

1. **The sun crosses the horizon between two 1° updates, or HA's location changes** (owner edits it in HA, reconnect). Expected: `day` flips are always sent even below 1° of movement, the theme flips in that frame, the shadow pass stops below the horizon; a new `get_config` resets the tracker and sends a fresh `Sun`. → tests `day_flip_is_sent_below_one_degree` and `new_location_resets_the_tracker` in Task 5.2.1.
2. **A door opens while the sun shines through it, and the editor moves a wall.** Expected: the shadow map re-renders on every animation frame of the leaf and once after the edit; when nothing moves it is not re-rendered (counter stays). → test `shadow_renders_only_when_dirty` in Task 5.2.2.
3. **40 lamps flip on at once, then brightness sliders drag** (many glow updates in one frame, scenes in HA). Expected: one staged range, one buffer write, no allocation, no extra frame beyond the redraw policy. → test `glow_follows_staged_emissive_without_alloc` in Task 5.1.1 and the `alloc_orbit` extension.
4. **A broken or partial user theme file** (missing keys, bad hex, a 10 MB file, a name clash with a built-in). Expected: missing keys fall back to the built-in of the same base (dark/light), bad values are reported once with file and key, files over 64 KiB are skipped, built-ins win name clashes; the hub never fails to start because of a theme. → tests in Task 5.3.1.
5. **Quality changes at runtime** (Auto steps down mid-orbit, the user switches presets; MSAA 4× not supported by the adapter). Expected: targets and pipelines are recreated once, the shadow map is resized and marked dirty, no frame is drawn with mismatched sample counts, `supported_msaa` still lowers 4× to 1×. → tests in Task 5.3.2.

## Carry-over

- Phase 4 review findings (`docs/reviews/phase-4.md`) are fixed on `wp/4.R-review-fixes` before WP5.1 starts.
- The open budget question from #33 (`idle-live` CPU 2.42 % > 2.0 % on the ZimaBoard) is independent of this phase. Phase 5 adds no per-tick work to the idle path except the 60 s sun tick, which Task 5.2.1 measures in the `idle-live` bench (report the CPU before and after).

---

## File map (new and changed)

| Path | What |
|---|---|
| `crates/house/src/parts.rs` | nothing new; `object_parts` already marks emitters |
| `crates/render/src/glow.rs`, `crates/render/src/shaders/glow.wgsl` | `GlowKind`, `GlowSource`, `GlowInstance`, cone mesh, glow pipeline |
| `crates/render/src/scene.rs` | `SceneObjects.glows`; `Palette` gets `from`/theme fields |
| `crates/render/src/shadow.rs`, `crates/render/src/shaders/shadow.wgsl` | `ShadowMap`, light matrix fit, depth-only pipelines |
| `crates/render/src/quality.rs` | `Quality`, `QualitySettings`, `QualitySettings::of` |
| `crates/render/src/renderer.rs`, `shaders/{common,walls,blocks}.wgsl` | glow pass, shadow pass, sun uniform, scaled target + blit, `set_palette`, `set_quality` |
| `crates/render/tests/{snapshots.rs, pipelines.rs}`, `tests/snapshots/` | glow, sun and theme snapshots |
| `crates/core/src/sun.rs`, `crates/core/src/{core.rs, replica.rs}` | `SunTracker`, `Core::tick`, `Replica::sun` and `theme` |
| `crates/ha/src/client.rs` | `HaEvents.core_config` (already parsed, now passed on) |
| `crates/protocol/src/{msg.rs, theme.rs}` | `ServerMsg::{Sun, Theme}`, `SunState`, `ThemeSpec`, `ThemePalette`, `ThemeMode`, `HubSettings.{theme_dark, theme_light}` |
| `crates/hub/src/fanout.rs` | broadcast `Sun`/`Theme`, send them on hello |
| `crates/app/src/{io_thread.rs, themes.rs, config.rs, shell.rs, bench.rs}`, `crates/app/themes/*.toml` | sun tick, theme loading, device `quality`, benches |
| `crates/ui/src/app/{shell.rs, state.rs, quality.rs, theme.rs}`, `crates/ui/src/panels/hub_settings.rs` | apply sun/theme/quality, egui visuals, Auto step-down, theme pickers |
| `crates/web/src/host.rs` | `quality` preference |
| `xtask/src/{bench.rs, budget.rs}`, `budgets.toml` | `orbit-lit` scenario, shadow-frame metric (report-only) |
| `docs/decisions/0031-…md` | addendum 15 (`solar-positioning`) |
| `docs/perf/phase-5.md` | ZimaBoard numbers for glow and shadows |

---

## WP5.1 Lamp glow · branch `wp/5.1-glow`

### Task 5.1.1: Glow, decal and cone (P5.1.1) · 👤

**Files:**
- Create: `crates/render/src/glow.rs`, `crates/render/src/shaders/glow.wgsl`
- Modify: `crates/render/src/{scene.rs, renderer.rs, lib.rs}`, `crates/render/tests/{pipelines.rs, snapshots.rs}`, `crates/app/tests/alloc_orbit.rs`, `xtask/src/{bench.rs, budget.rs}`, `crates/app/src/bench.rs`, `budgets.toml`

**Interfaces:**
- Consumes: `object_parts` / `PartRole::Emitter` / `PartSpace` (`floorlight-house`), `BlockInstance.emissive`, `Renderer::stage_instances`, slot texture (`slot_state`, `slot_pos` in `common.wgsl`).
- Produces:
  ```rust
  // render::glow
  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  #[repr(u32)]
  pub enum GlowKind { Billboard = 0, Decal = 1, Line = 2, Cone = 3 }
  #[derive(Clone, Copy, Debug, PartialEq)]
  pub struct GlowSource { pub slot: u32, pub kind: GlowKind, pub a: Vec3, pub b: Vec3, pub radius: f32 }
  // a: centre (billboard), disc centre on the floor (decal), apex (cone), segment start (line);
  // b: unused, unused, base centre (cone), segment end (line).
  #[repr(C)] #[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
  pub struct GlowInstance { pub a: [f32; 4], pub b: [f32; 4], pub color: [f32; 4], pub meta: [u32; 4] } // a.w = radius, meta = [kind, slot, 0, 0]
  pub const GLOW_GAIN: f32 = 0.6;
  pub fn glow_sources(house: &House, objects: &SceneObjects, out: &mut Vec<GlowSource>);
  pub fn cone_mesh() -> (Vec<[f32; 3]>, Vec<u16>);   // unit cone, apex at origin, base z = −1, radius 1
  // render::scene
  pub struct SceneObjects { …, pub glows: Vec<GlowSource> }   // filled by object_instances
  // render::renderer
  impl Renderer { pub fn set_cones(&mut self, on: bool); pub fn glow_count(&self) -> u32; }
  ```

- [ ] **Step 1: Write the failing tests (CPU side)** in `crates/render/src/glow.rs`:
  - `every_lamp_kind_maps_to_its_glow`: a house with one lamp of each `LampKind` → Ceiling/Pendant `Decal` (with `a.z` = floor slab top of its floor), FloorLamp/TableLamp/Generic `Billboard` at the emitter centre, Spot one `Cone` + one small `Decal`, LedStrip with 3 points → 2 `Line` sources whose `a`/`b` are the point positions at the strip height.
  - `glow_source_slots_are_emitter_slots`: each `GlowSource.slot` is a slot whose role is `PartRole::Emitter` in `objects.slots_of(id)`.
  - `non_lamp_emitters_get_no_glow`: a `media_player` object (emits while playing) gets no glow source (glow is for lamps only, SPEC §6).
  - `cone_mesh_is_u16_and_closed`: 17 + 1 vertices max, index count 16 × 3 × 2, all indices < vertex count.
- [ ] **Step 2: Run** `cargo test -p floorlight-render glow` → FAIL (module missing).
- [ ] **Step 3: Implement** `glow.rs` and call `glow_sources` at the end of `object_instances`. Decal height: the floor's `elevation` + slab top from `HouseGeometry`-independent data (`Floor.elevation`), lifted 5 mm to avoid z-fighting.
- [ ] **Step 4: Write the failing renderer tests** in `crates/render/tests/pipelines.rs`:
  - `glow_follows_staged_emissive_without_alloc`: set a house with 40 lamps (`xtask` bench house shape, built in-test), stage emissive on all 40 emitter slots, `flush_uploads`, assert the renderer's glow instance colours equal emissive × `GLOW_GAIN` and that the stage+flush path allocates 0 bytes (dhat, as in `alloc_orbit`).
  - `glow_adds_two_draw_calls`: a house with lamps → `draw_calls_last_frame()` = the same house without glow sources + 2 (quads, cones), whether the lamps are on or off (dark instances are collapsed in the vertex shader and cost only vertex work; the draw count stays stable). A house without lamps adds 0.
  - `cones_off_drops_the_cone_draw`: `set_cones(false)` → + 1.
- [ ] **Step 5: Implement** in `renderer.rs`: `glows: Vec<GlowInstance>`, `glow_of_slot: Vec<u32>` (u32::MAX = none), a glow buffer updated through the existing pending-range pattern, the glow pipeline (additive `One`/`One`, depth compare `LessEqual`, no depth write, same MSAA), drawn after the edges. `glow.wgsl`: quad kinds expand a unit quad in the vertex shader (billboard: camera-facing; decal: in the floor plane; line: along `b − a`, widened toward the camera); collapse to outside the depth range when `color.a == 0` or the slot is hidden; apply `slot_pos` so cutaway and exploded views move glows with their floor; fragment falloff `(1 − r²)²`, cone alpha 0.25 fading to 0 at the base.
- [ ] **Step 6: Run** `cargo test -p floorlight-render` → PASS.
- [ ] **Step 7: Snapshot tests** in `crates/render/tests/snapshots.rs`: `glow_lamps_on` (one of each kind, warm white, full brightness), `glow_colours` (red/green/blue RGB lamps, 30 % brightness), `glow_cutaway` (glow drops with its wall's floor view). Generate with `INSTA`-style accept flow used by the existing snapshot tests (`check_snapshot`), commit the PNGs for `lavapipe`.
- [ ] **Step 8: Bench**: scenario `orbit-lit` in `xtask/src/bench.rs` (accepted by `parse`, mock entities with every bench-house light `on`, brightness 255, warm white) and in `crates/app/src/bench.rs`; `budget.rs` checks `orbit-lit` against `orbit_frame_p95_ms`. `alloc_orbit` turns all lamps on before measuring.
- [ ] **Step 9: Verify**: pre-commit trio, `cargo check -p floorlight-web --target wasm32-unknown-unknown`, `cargo xtask bench --scenario orbit-lit --venue mac` (report-only number into the PR).
- [ ] **Step 10: Commit** `feat(render): glow, floor decal, spot cone and LED line glow in one additive pass`, push, open PR WP5.1 with screenshots (lamps on, Blueprint dark) under "👤 Owner checkpoint" (optics feedback: glow size, strength, decal radius, cone visibility) and the `orbit-lit` numbers from the Mac and, once the bench job ran, the ZimaBoard; add the checkpoint row to the README.

---

## WP5.2 Sun and shadows · branch `wp/5.2-sun`

### Task 5.2.1: Sun position (P5.2.1)

**Files:**
- Create: `crates/core/src/sun.rs`
- Modify: `crates/core/{Cargo.toml, src/lib.rs, src/core.rs, src/replica.rs}`, `crates/ha/src/client.rs`, `crates/protocol/src/msg.rs`, `crates/hub/src/fanout.rs`, `crates/app/src/io_thread.rs`, `crates/web/…` (replica only, no code if generic), `Cargo.toml` (workspace dep), `deny.toml` if needed, `docs/decisions/0031-dependency-policy-and-crate-selection.md` (addendum 15)

**Interfaces:**
- Consumes: `floorlight_ha::wire::HaCoreConfig { latitude, longitude, elevation, .. }` (already parsed in `ha::client`), `HaEvents` (`core::on_ha`), the I/O loop's existing `tick` interval.
- Produces:
  ```rust
  // protocol
  #[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
  pub struct SunState { pub azimuth_deg: f32, pub elevation_deg: f32, pub day: bool }
  ServerMsg::Sun(Option<SunState>)          // None: no location known
  // core::sun
  pub const SUN_TICK_MS: u64 = 60_000; pub const SUN_MOVE_DEG: f32 = 1.0; pub const DAY_ELEVATION_DEG: f64 = -0.833;
  pub struct Location { pub latitude: f64, pub longitude: f64, pub elevation_m: f64 }
  pub fn solar_position(loc: &Location, unix_ms: u64) -> Option<(f64, f64)>;   // (azimuth°, elevation°), refraction corrected
  pub struct SunTracker { … }
  impl SunTracker {
      pub fn set_location(&mut self, loc: Option<Location>);           // resets the last sent state
      pub fn update(&mut self, unix_ms: u64) -> Option<Option<SunState>>; // Some(x): send x
      pub fn current(&self) -> Option<SunState>;
  }
  // core
  impl Core { pub fn tick(&mut self, unix_ms: u64, out: &mut Vec<ServerMsg>); }  // also called once after get_config
  // replica
  impl Replica { pub fn sun(&self) -> Option<SunState>; }
  // ha
  pub struct HaEvents<'a> { …, pub core_config: Option<&'a HaCoreConfig> }
  ```

- [ ] **Step 1: Write the failing tests** in `crates/core/src/sun.rs`:
  - `matches_nrel_spa_reference`: the SPA paper example (Reda & Andreas 2004, Table A5.1: 2003-10-17 19:30:30 UTC, lat 39.742476, lon −105.1786, elevation 1830.14 m, ΔT 67 s) → zenith 50.11162°, azimuth 194.34024°, within ±0.1° (with the paper's pressure 820 hPa / 11 °C passed through a test-only helper; production uses the standard refraction).
  - `matches_nrel_calculator_berlin_and_sydney`: two more location/date pairs with expected values read from the NREL SPA online calculator (`midcdmz.nrel.gov/solpos/spa.html`); write the inputs and the calculator output into the test as a comment. Berlin 52.52 N 13.405 E 34 m on 2026-06-21 10:00 UTC, Sydney 33.8688 S 151.2093 E 58 m on 2026-12-21 02:00 UTC; ±0.1°. If the calculator cannot be reached, stop and ask the owner instead of inventing values.
  - `sends_only_after_one_degree`: updates at 0, 60, 120, 180, 240 s → first is sent, a later one only once the direction moved ≥ 1° (assert by computing the angle).
  - `day_flip_is_sent_below_one_degree` (review focus 1): start 0.5° above `DAY_ELEVATION_DEG`, step until it crosses; the crossing update is sent with `day == false` even if the movement is < 1°.
  - `new_location_resets_the_tracker`: `set_location(Some(b))` after `a` → the next `update` is sent regardless of the angle; `set_location(None)` → `Some(None)` once.
  - `invalid_location_gives_none`: latitude 91 → `solar_position` returns `None`, no panic.
- [ ] **Step 2: Run** `cargo test -p floorlight-core sun` → FAIL.
- [ ] **Step 3: Implement** `sun.rs`: Julian date `unix_ms / 86_400_000 + 2_440_587.5`, ΔT `delta_t::estimate(decimal_year)` (year from the Julian date, no time crate), `spa::time_dependent` + `spa::solar_position` with `RefractionCorrection::new(1010.0, 10.0)`. `SunTracker` keeps the last sent direction as a unit vector and `day`; no allocation.
- [ ] **Step 4: Run** → PASS. Add the dependency entry: workspace `solar-positioning = { version = "=0.8.0", default-features = false, features = ["std"] }`; ADR 0031 addendum 15 (why: SPEC §14/ADR 0019; features: `std` only, no `jiff`; licence MIT; pinned because the API changed between minors). `cargo deny check`; `cargo check -p floorlight-core --target wasm32-unknown-unknown`.
- [ ] **Step 5: Write the failing protocol and core tests**:
  - protocol `sun_round_trips` (postcard/whatever codec `msg.rs` tests use).
  - core `get_config_sends_sun`: `on_ha` with `core_config` → `Core::tick(now)` pushes `ServerMsg::Sun(Some(_))`; a second tick 60 s later pushes nothing.
  - core `welcome_includes_current_sun`: after a sun is known, `welcome` emits `Sun` after `House`/`Dashboards` and before `Snapshot` (match the existing order test).
  - replica `applies_sun`: `Replica::apply(ServerMsg::Sun(..))` stores it and returns "changed".
  - hub fanout `sun_is_broadcast_to_every_session` (pattern of the `HaEvent` broadcast test).
- [ ] **Step 6: Implement**: `ha::client` passes `out.core_config` in `HaEvents`; `Core` owns a `SunTracker` (`set_location` on a new `core_config`), `Core::tick`; replica field; fanout routing; I/O loop calls `core.tick(unix_ms, &mut out)` on its existing tick, but only every `SUN_TICK_MS` (keep the last call time).
- [ ] **Step 7: Run** the trio, the wasm check for every wasm crate, and `cargo xtask bench --scenario idle-live --venue mac` before/after (CPU into the PR; the 60 s tick must not change it measurably).
- [ ] **Step 8: Commit** `feat(core): compute the live sun on the core host and broadcast it`, push.

### Task 5.2.2: Shadow map (P5.2.2) · 👤 🧪

**Files:**
- Create: `crates/render/src/shadow.rs`, `crates/render/src/shaders/shadow.wgsl`
- Modify: `crates/render/src/{renderer.rs, scene.rs, lib.rs}`, `crates/render/src/shaders/{common.wgsl, walls.wgsl, blocks.wgsl}`, `crates/render/tests/{pipelines.rs, snapshots.rs}`, `crates/ui/src/app/{state.rs, shell.rs}`, `crates/app/src/bench.rs`, `crates/core/src/{metrics.rs, bench.rs}`, `xtask/src/budget.rs`, `budgets.toml`, `docs/perf/phase-5.md`

**Interfaces:**
- Consumes: `SunState` and `Replica::sun()` (Task 5.2.1), `FloorMeshes.ceiling_shadow_only`, `index_chunks`, the block instance buffer, `SceneObjects.leaves`.
- Produces:
  ```rust
  // render
  pub fn sun_direction(sun: &SunState, north_deg: f32) -> Vec3;      // unit, z up
  // render::shadow
  pub struct ShadowMap { … }
  impl ShadowMap {
      pub fn new(gpu: &GpuContext, size: u32) -> Self;               // size ∈ {1024, 2048}
      pub fn light_view_proj(dir: Vec3, min: Vec3, max: Vec3) -> Mat4; // ortho fitted to the 8 corners
      pub fn renders(&self) -> u64;                                   // how often the pass ran
  }
  // render::renderer
  impl Renderer {
      pub fn set_sun(&mut self, sun: Option<Vec3>, day: bool);        // marks dirty if the direction changed
      pub fn invalidate_shadow(&mut self);                            // door/window animation, edits
      pub fn shadow_renders(&self) -> u64;
      pub fn last_frame_rendered_shadow(&self) -> bool;
  }
  ```

- [ ] **Step 1: Write the failing tests** in `shadow.rs` / `renderer` tests:
  - `sun_direction_respects_north`: azimuth 180°, elevation 30°, north 0° → `(0, −cos30, sin30)`; north 90° → `(−cos30, 0, sin30)` (± 1e-5).
  - `light_matrix_contains_the_house`: every AABB corner maps into NDC x, y ∈ [−1, 1], z ∈ [0, 1].
  - `shadow_renders_only_when_dirty` (review focus 2): `set_house` → first render runs the pass (`shadow_renders` 1); ten more renders → 1; `set_sun` with a 0.5° different direction (the renderer does not re-apply the 1° rule, the core does: it marks dirty on any change) → 2; `invalidate_shadow` → 3; `set_sun(None)` → stays 3 and `last_frame_rendered_shadow` false; below horizon (`day == false`, elevation < 0) → no pass.
  - `shadow_only_ceiling_is_not_drawn`: a one-room house seen from above with the sun off: the pixel at the room centre equals today's snapshot colour (the slab is not in the main pass).
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement**:
  - `ShadowMap`: `Depth32Float` texture (`TrackedTexture`), size from the quality preset (default 2048), comparison sampler (`CompareFunction::LessEqual`, linear filter), a light uniform (`light_view_proj`, sun dir, `[day, has_sun, texel, 0]`).
  - Depth-only pipelines in `shadow.wgsl`: mesh vertices (walls/floors chunks plus a separate `ceiling_shadow_only` chunk set built in `set_house`), block instances (cubes and cylinders). No slot state in the shadow pass (full, uncut, unexploded house; leaves use their current animated model). Depth bias per the table.
  - Main pass: bindings 5 (shadow depth) and 6 (comparison sampler) in the existing bind group; `shade()` gets the world position before `slot_pos` and uses `pcf3x3(light_pos)` with `textureSampleCompareLevel`. No sun → today's key light exactly. Night → flat 0.45.
  - The shadow pass is recorded into the same encoder before the scene pass, only when dirty and `day`.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Wire it up** in `ui::app::state` / `shell`: on `Replica::sun()` change call `set_sun(Some(sun_direction(&s, house.north_deg)), s.day)` and request one frame; while a `SceneLeaf` animation runs call `invalidate_shadow` per frame; editor saves already go through `set_house`. Test in `state.rs`: `sun_change_requests_one_frame` and `idle_sun_tick_without_change_draws_nothing` (a `Sun` equal to the current one → no frame).
- [ ] **Step 6: Snapshots**: `sun_morning` (az 90°, el 15°), `sun_noon` (az 180°, el 60°), `sun_evening` (az 270°, el 10°), `sun_night` (el −10°) on a test house with two rooms and one south and one west window; the sun patch must be visible on the floor behind each window and nowhere else (assert the patch pixels in code too, so a regenerated snapshot cannot hide a regression).
- [ ] **Step 7: Bench**: `FrameStats` (or `BenchReport`) records frames that rendered the shadow map in a separate histogram; report `shadow_frame_p95_ms` and `shadow_renders` (report-only in `budgets.toml`, with a comment). The `orbit` and `orbit-lit` scenarios set a fixed sun (az 200°, el 35°) and force a re-render every 60 frames so the metric has samples. `alloc_orbit` includes those frames.
- [ ] **Step 8: Verify**: the trio, the wasm check, `cargo xtask bench --scenario orbit --venue mac`; after the ZimaBoard bench job: numbers into `docs/perf/phase-5.md` (orbit p95 with shadows, shadow frame p95, at 1920×1080).
- [ ] **Step 9: Commit** `feat(render): cached sun shadow map with 3×3 PCF through the real windows`, push, open PR WP5.2 with snapshots under "👤 Owner checkpoint" (optics: sun patch strength, night ambient; real house on the Mac at three times of day) and add the README row.

---

## WP5.3 Themes and quality · branch `wp/5.3-themes`

### Task 5.3.1: Theme files, dark/light, auto switch (P5.3.1) · 👤

**Files:**
- Create: `crates/protocol/src/theme.rs`, `crates/app/src/themes.rs`, `crates/app/themes/{blueprint-dark.toml, blueprint-light.toml}`, `crates/ui/src/app/theme.rs`
- Modify: `crates/protocol/src/{lib.rs, msg.rs}`, `crates/render/src/{scene.rs, renderer.rs}`, `crates/core/src/{core.rs, replica.rs}`, `crates/hub/src/fanout.rs`, `crates/app/src/{io_thread.rs, config.rs, main.rs}`, `crates/ui/src/app/{shell.rs, state.rs}`, `crates/ui/src/panels/hub_settings.rs`, `crates/ui/i18n/{en,de}/main.ftl`, `crates/render/tests/snapshots.rs`

**Interfaces:**
- Consumes: `SunState.day` (Task 5.2.1), `HubSettings.theme`, `Palette`, `object_instances(house, palette)`.
- Produces:
  ```rust
  // protocol::theme
  #[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
  pub enum ThemeMode { #[default] Auto, Dark, Light }
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub struct ThemePalette {            // linear RGBA
      pub name: Box<str>, pub dark: bool,
      pub background: [f32; 4], pub wall: [f32; 4], pub floor: [f32; 4], pub block: [f32; 4],
      pub edge: [f32; 4], pub accent: [f32; 4], pub text: [f32; 4], pub panel: [f32; 4], pub warn: [f32; 4],
  }
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub struct ThemeSpec { pub mode: ThemeMode, pub dark: ThemePalette, pub light: ThemePalette, pub available: Vec<Box<str>> }
  ServerMsg::Theme(ThemeSpec)
  HubSettings { …, #[serde(default)] pub theme_dark: Option<Box<str>>, #[serde(default)] pub theme_light: Option<Box<str>> }
  // `HubSettings.theme` now means the mode: "auto" (default), "dark", "light".
  // app::themes
  pub const THEME_MAX_BYTES: u64 = 64 * 1024;
  pub struct ThemeLibrary { … }
  impl ThemeLibrary {
      pub fn load(dir: Option<&Path>) -> (Self, Vec<String>);       // built-ins + user files; warnings
      pub fn spec(&self, settings: &HubSettings) -> ThemeSpec;
  }
  pub fn parse_theme(text: &str, fallback: &ThemePalette) -> Result<(ThemePalette, Vec<String>), String>;
  // render
  impl From<&ThemePalette> for Palette { … }
  impl Palette { pub fn blueprint_dark() -> Self; pub fn blueprint_light() -> Self; } // replaces the placeholder
  impl Renderer { pub fn set_palette(&mut self, gpu: &GpuContext, palette: Palette); }
  // ui::app::theme
  pub fn active_palette<'a>(spec: &'a ThemeSpec, sun: Option<SunState>) -> &'a ThemePalette; // Auto without sun: dark
  pub fn visuals(p: &ThemePalette) -> egui::Visuals;
  ```
- Theme file (`blueprint-dark.toml`), colours as sRGB hex, converted to linear on load:
  ```toml
  name = "Blueprint dark"
  dark = true
  [colors]
  background = "#162235"
  wall = "#95adcb"
  floor = "#3f5069"
  block = "#7c95b3"
  edge = "#daedff"
  accent = "#5cc8ff"   # new keys (accent, text, panel, warn): today's egui dark defaults, tuned at the checkpoint
  text = "#e6eef8"
  panel = "#0b1424"
  warn = "#ffb84d"
  ```
  The dark values must convert to exactly today's `blueprint_dark_placeholder()` linear values (± 1/255); the light theme is new (white paper background, dark blue lines), tuned at the checkpoint.

- [ ] **Step 1: Write the failing tests** in `crates/app/src/themes.rs` (review focus 4):
  - `builtin_dark_matches_the_placeholder`: parsed built-in dark → `Palette::from` equals the old placeholder values ± 1/255.
  - `missing_keys_fall_back_to_the_builtin_base`: a user file with only `name`, `dark = false`, `[colors] accent` → the other colours are Blueprint light's; one warning per missing key is not emitted (missing is allowed), but `accent` is the user's.
  - `bad_hex_is_reported_with_key`: `wall = "#zz0000"` → warning containing the file name and `wall`, value falls back.
  - `oversize_file_is_skipped`, `builtin_wins_name_clash`, `unreadable_dir_gives_builtins_only`.
  - `spec_follows_hub_settings`: `theme = "light"` → `mode == Light`; unknown `theme_dark = "nope"` → built-in dark and a warning.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement** the library; load at core-host start and on `SetHubSettings`; `Core` (or the I/O thread, whichever owns `HubSettings` today) sends `ServerMsg::Theme` after `Dashboards` on hello and to every session on change. Warnings go to the log.
- [ ] **Step 4: Write the failing UI tests** in `crates/ui/src/app/theme.rs` / `state.rs`:
  - `auto_follows_day`: `Auto` + `day = true` → light, `day = false` → dark, no sun → dark.
  - `manual_mode_overrides_the_sun`: `Dark` + `day = true` → dark.
  - `theme_flip_rebuilds_palette_once`: a `Sun` with a `day` flip → exactly one `set_palette` and one instance re-upload, one frame requested; a `Sun` without flip → none.
  - `visuals_follow_the_theme`: `visuals(light).dark_mode == false`, `panel_fill` = panel colour, `selection.bg_fill` = accent.
- [ ] **Step 5: Implement** `Renderer::set_palette` (colours uniform + background; caller re-uploads instances with `object_instances(house, &palette)`), the shell applies `visuals()` with `egui_ctx.set_visuals`, `hub_settings.rs` turns the theme text field into a mode combo (Auto/Dark/Light) plus two pickers from `ThemeSpec.available`; i18n keys `hub-settings-theme-mode`, `-auto`, `-dark`, `-light`, `hub-settings-theme-dark`, `hub-settings-theme-light` (DE and EN).
- [ ] **Step 6: Snapshots** in both themes: `theme_dark_house`, `theme_light_house` (with glow on and a sun, so the light theme's glow and sun patch are checked too).
- [ ] **Step 7: Verify** the trio, the wasm check (web gets themes from the hub; `crates/web` needs no theme code), and that every existing snapshot still passes in dark.
- [ ] **Step 8: Commit** `feat(ui): theme files, dark and light Blueprint, sun-driven auto switch`, push.

### Task 5.3.2: Quality presets (P5.3.2)

**Files:**
- Create: `crates/render/src/quality.rs`, `crates/render/src/shaders/blit.wgsl`, `crates/ui/src/app/quality.rs`
- Modify: `crates/render/src/{renderer.rs, gpu.rs, lib.rs}`, `crates/ui/src/app/{shell.rs, host.rs}`, `crates/app/src/{config.rs, shell.rs}`, `crates/web/src/host.rs`, `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Consumes: `ShadowMap::new(size)`, `Renderer::set_cones`, `supported_msaa`, `fit_surface`, `core::metrics` frame histogram, `Host` preferences (phase 4 pattern).
- Produces:
  ```rust
  // render::quality
  #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
  pub enum Quality { Low, Medium, High, #[default] Auto }
  #[derive(Clone, Copy, PartialEq, Debug)]
  pub struct QualitySettings { pub msaa: u32, pub shadow: u32, pub scale: f32, pub cones: bool }
  impl QualitySettings { pub fn of(level: Quality) -> Self; }    // Auto is resolved before
  pub fn auto_level(backend: wgpu::Backend, adapter_name: &str) -> Quality;   // Low or High
  impl Quality { pub fn step_down(self) -> Self; pub fn as_str(self) -> &'static str; pub fn parse(s: &str) -> Option<Self>; }
  // render::renderer
  impl Renderer { pub fn set_quality(&mut self, gpu: &GpuContext, q: QualitySettings); pub fn render_size(&self) -> (u32, u32); }
  // ui::app::quality
  pub struct AutoQuality { … }
  impl AutoQuality {
      pub const WINDOW_MS: u64 = 3_000; pub const THRESHOLD_MS: f32 = 33.3; // Q3
      pub fn new(start: Quality) -> Self;
      pub fn on_frame(&mut self, now_ms: u64, frame_ms: f32, interacting: bool) -> Option<Quality>; // Some: step down now
  }
  ```

- [ ] **Step 1: Write the failing tests** in `quality.rs` (both crates):
  - `presets_match_the_table`: Low/Medium/High → the fixed-values table exactly.
  - `auto_picks_low_on_gl_and_v3d`: `(Backend::Gl, "anything")` → Low; `(Backend::Vulkan, "V3D 7.1")` → Low; `(Backend::Vulkan, "Intel(R) Graphics")` → High; `(Backend::Metal, "Apple M4 Pro")` → High.
  - `steps_down_after_three_seconds_over_budget`: 3 s of interaction frames at 40 ms → one `Some(Medium)` from High; then another 3 s → `Some(Low)`; Low never steps further; frames while not interacting never count; 2.9 s over then one fast window → no step.
  - `never_steps_up`: fast frames after a step → `None`.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement** the pure parts.
- [ ] **Step 4: Write the failing renderer tests** (review focus 5) in `crates/render/tests/pipelines.rs`:
  - `set_quality_recreates_targets_once`: High → Low → `msaa()` 1, `render_size()` = 0.75 × size (rounded, ≥ 1, ≤ 4096 per `fit_surface`), shadow map 1024 and dirty, cone draw gone; a frame renders without a validation error; tracked GPU memory (`gpu.mem`) does not grow over High → Low → High → Low.
  - `msaa_falls_back_when_unsupported`: requesting 4× on an adapter/format that only supports 1× gives `msaa() == 1` (existing `supported_msaa` path).
- [ ] **Step 5: Implement**: `set_quality` recreates the MSAA-dependent pipelines and `Targets`; with `scale < 1` the scene renders into an internal `Rgba8UnormSrgb`/surface-format colour target of `render_size()` and `blit.wgsl` (fullscreen triangle, linear sampler) copies it onto the surface view before egui; picking and overlays keep using the window size (same aspect).
- [ ] **Step 6: Wire it up**: device setting `quality` in `config.toml` (`DeviceConfig`, default `auto`) and in the web `Host` preferences; the shell resolves Auto with `auto_level(adapter backend, adapter name)` at start, feeds `AutoQuality::on_frame` with the frame time of interaction frames (orbit/gesture active), applies a step with `set_quality` and logs it; the HUD (`?stats=1` / `--stats`) shows the active level. A quality combo in the device section of the existing settings panel (i18n `settings-quality`, `-auto`, `-low`, `-medium`, `-high`).
- [ ] **Step 7: Verify** the trio, the wasm check, `cargo xtask bench --scenario orbit --venue mac` with `--quality low|high` (new `bench` flag passed through to the app; report both numbers in the PR).
- [ ] **Step 8: Commit** `feat(render): quality presets with auto step-down`, push, add the CHANGELOG entry for WP5.3, open PR WP5.3 with the theme screenshots under "👤 Owner checkpoint" (dark/light look on the Mac and the iPhone via the hub; auto switch observed at sunset or forced with HA's location) and the README row.
