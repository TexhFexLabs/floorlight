# Phase 7 – Extras: step-level plan

> **Approved in advance by the owner (2026-11-30, chat):** "plan and implement phase 7 in one go"; decisions below are Claude's under the owner's delegation. Block 2 of the batched PRs: one branch `wp/7-extras` (stacked on block 1 `wp/6.5-v1-prep`), one commit per to-do, one PR at the end, then the phase 7 review (mode B) and its fixes on the same branch.

**Goal:** the phase 7 extras the owner kept in scope: more device kinds, presence, more data sources, editor comfort, distribution, multiple HA instances.

**Out of scope (owner, 2026-11-30):** WP7.2 RoomPlan and WP7.4 WiFi map (later, with the iOS app), P7.8.3 native mobile apps (later), P7.9.1 Pi (no hardware), P7.8.1 wgpu 31 (not released; we are on wgpu 30.0.2 / egui 0.37.0, the newest), Homebrew tap (P7.7.2 ships the `.app` only).

**Global constraints (unchanged):** TDD; sans-io crates stay wasm-clean; no per-frame allocation in render/core/replica (`alloc_orbit`); idle draws 0 frames unless something visibly animates; every UI string in both `.ftl` files; new dependencies need an ADR 0031 addendum; `PROTOCOL_VERSION` stays 1 and new messages/fields are appended (no release yet); house schema stays 1 (new fields are `#[serde(default)]`, so old files load and old builds ignore nothing they need).

## Decisions

| # | Question | Decision | Why |
|---|---|---|---|
| D1 | How do covers and fans move? | New `PartRole::Moving` parts in new presets `blind`, `garage_door`, `fan`. `VisualState` gains `spin: f32` (revolutions per second). `AppState` keeps a `MotionBinding` per object with moving parts, built like `LeafBinding`: cover parts are scaled from the top by `1 − open` (300 ms tween, as doors), fan parts rotate around +Z by `spin · t`. | Reuses the proven leaf path (slot model updates, no mesh rebuild). |
| D2 | A spinning fan and the idle budget | While a visible fan spins the shell keeps drawing, capped at **30 FPS** (next wake 33 ms, not continuous). A fan on a hidden floor or off does not draw. | SPEC says the animation redraws while spinning; 30 FPS halves the cost on a Pi. |
| D3 | Which taps ask first | `requires_confirmation`: lock (every lock/unlock), cover with `device_class: garage` or `gate`. | Plan text. |
| D4 | Lock look | Preset `lock` (a small body with an emitter pin). Locked = green pin, unlocked = amber, jammed/unavailable = red. | Visible from the orbit distance; colour-blind safe enough with the panel text. |
| D5 | Triggers (scene/script/button) | Device kind `trigger` for `scene`, `script`, `button`, `input_button`: tap → `scene.turn_on` / `script.turn_on` / `button.press` / `input_button.press`, not optimistic (HA reports only the time of the last run, so there is no state to predict and no flash; the button's own press feedback is enough). **Trigger bar:** `House.triggers: Vec<Entity>` (new, default empty) shown as buttons in the `TopCenter` chrome slot; editable in the editor (Triggers panel). | No new screen; a button object in a room covers "placed in a room". |
| D6 | Climate panel | `climate`: current temperature, setpoint with −/+ (0.5 °C steps, `target_temp_step` if present) and slider, `hvac_modes` as a selectable row; heating/cooling `hvac_action` tints the object (orange/blue). `fan`: on/off, percentage slider, `preset_mode` if any. | HA's attribute names; no new protocol. |
| D7 | Presence markers (LD2450) | Object `Sensor(Presence)` with `fov` and a new `targets: Vec<(Entity, Entity)>` (x/y sensor pairs, mm, sensor frame: +y forward, +x right). A target with x = y = 0 or unavailable is absent. Markers are **egui circles** projected from floor coordinates, drawn under the overlays; they never touch meshes. Readings are Numeric (≤ 1 Hz redraw is too slow for walking) → marker entities use a new class `Fast`: redraw on change, coalesced, at most 10 Hz. The editor fills the three LD2450 targets from the ESPHome entity prefix (`<prefix>_target_<n>_x/_y`) and sets the LD2450 field (120°, 6 m) if none is set. | Dynamic layer without a mesh rebuild, as SPEC §8.4 demands. |
| D8 | FP2 zones | `Room.occupancy: Option<Entity>` (a `binary_sensor`); occupied rooms get a translucent accent fill (earcut triangulation of the room outline → `egui::Mesh`) at floor height. The editor's room form gets an "Occupancy" entity field. | Works for FP2 zones and any other occupancy sensor. |
| D9 | Other data sources (P7.5) | Poll sources publish **synthetic entities** into the core under their own `SourceId`, so tiles, badges, history and dashboards work unchanged. Sources are configured in `hub.toml` `[[sources]]` (`id ≥ 1`, `kind`, `name`, `url`, kind-specific keys). HTTP runs on the I/O thread (`ureq`, existing dependency); parsing is sans-io in `floorlight-sources` (`prometheus`, `glances`, `uptime_kuma` modules) and unit-tested with recorded bodies. Poll period default 15 s (Prometheus, Glances), 30 s (Kuma). | One code path for every source; no new dependency (`serde_json` already used). |
| D10 | Entity syntax for other sources (P7.8.2, P7.5) | In house files and dashboards an entity is `"<entity_id>"` (source 0, the primary HA) or `"<source id>:<entity_id>"`, e.g. `"2:sensor.cpu"`. `Entity::to_ref` parses it. The editor picker lists source names. | Stable, needs no lookup in the sans-io crates; HA ids never contain `:`. |
| D11 | Multiple HA instances (P7.8.2) | `hub.toml` `[[sources]] kind = "home_assistant"` with `id`, `url`, token in `credentials.toml` `[source.<id>]`. The I/O thread runs one `HaClient` per instance; `Core` keeps the cache per source (`replace_all` only replaces that source's entities); commands route by `EntityRef.source`. The connection banner shows the primary HA; others show as a warning row in Settings → Home Assistant. | Minimal change to the core; the primary stays the default. |
| D12 | Active house picker (P7.6.3) | `HubSettings.house` (file stem) + `houses` (list); the settings Hub tab lists them; switching reloads the hub's `HouseHost` and broadcasts `house_replaced`. | From phase 6 review I7. |
| D13 | Assign from the device list (P7.6.4) | `ListAction::Assign(EntityRef)` in the full editor: with an object selected, ☰ Devices lists exactly the entities the picker offers (`assign_candidates` calls the picker's filter and domain rules, so there is one code path for matching) and a click binds it (undoable edit). The picker window itself stays; it is the keyboard-first path. | From phase 6 review I7. |
| D14 | Roof (P7.6.1) | `Floor.roof: Option<Roof { kind: Flat \| Gable { ridge_deg, pitch_deg }, overhang }>` on the top floor; built from the floor's wall footprint bounding polygon (flat: a slab; gable: two slopes + gable walls over the footprint's bounding rectangle, rotated by `ridge_deg`). Drawn as a separate slot group, hidden by the wall toggle "low" and in the cutaway, toggle in the views menu. | Simple and predictable; complex roofs are out of scope. |
| D15 | Wall view (P7.6.2) | Editor: select a wall → "Elevation" opens a 2D side view of that wall (length × height) with its openings as rectangles; drag openings along the wall (offset) and vertically (sill), edit height/width by handles; same undo stack. | Elevation editing is what the plan asks; no free 3D editing. |
| D16 | Packages (P7.7.1) | `cargo-deb` metadata in `crates/app/Cargo.toml` (`[package.metadata.deb]`, assets: binary, systemd units `floorlight-hub.service` and `floorlight-kiosk.service`, udev rule), tarballs via `cargo xtask dist <target>`; `.github/workflows/release.yml` on tags `v*` builds amd64 and arm64 (`cross`) after `cargo xtask web-build` with `FLOORLIGHT_REQUIRE_WEB=1` and uploads to a **draft** release. Not run until the release (block 3 end). `cargo-dist` is not used (one more tool for the same result). | cargo-deb and cross are CI tools, not crate dependencies. |
| D17 | macOS `.app` (P7.7.2) | `cargo xtask macos-app` builds `floorlight.app` (Info.plist, icon placeholder, binary) and a zip; unsigned (Gatekeeper note in the install guide); added to the release workflow on `macos-14`. | Owner: no Homebrew tap. |

## Tasks

Each task: failing test first, then code, then `.superpowers/check.sh` (fmt, clippy, test, wasm), commit, push; status ☑ in `docs/plan/README.md`; `CHANGELOG.md` entry.

### Task 7.1.1 cover (P7.1.1)
- **Files:** `house/src/parts.rs` (`PartRole::Moving`), `house/src/presets.rs` (`blind`, `garage_door`), `core/src/visual.rs`, `ui/src/devices/cover.rs` (new), `ui/src/devices/mod.rs`, `ui/src/app/state.rs` (`MotionBinding`), `render` scene build (moving parts get their own slots, like leaves), both `.ftl`.
- **Tests:** `cover_visual_open_follows_position` (position 30 → open 0.3; no position: open/closed → 1/0); `garage_cover_requires_confirmation`; `cover_tap_toggles_open_close_with_optimistic_state`; `cover_panel_slider_sends_set_cover_position`; app-state `cover_position_change_animates_then_stops` (tween 300 ms, then no frames).
- **Accept:** a blind's slab shortens from the top as the position rises; garage door taps ask first; no allocation per frame (`alloc_orbit` unchanged).

### Task 7.1.2 climate + fan (P7.1.2)
- **Files:** `ui/src/devices/climate.rs`, `ui/src/devices/fan.rs`, preset `fan`, `state.rs` (spin in `MotionBinding`), `shell.rs` (30 FPS cap while spinning).
- **Tests:** `climate_panel_setpoint_plus_sends_set_temperature` (21.0 + 0.5 → 21.5), `climate_mode_row_sends_set_hvac_mode`, `heating_tints_orange`; `fan_spin_follows_percentage` (50 % → 1.5 rps at 100 % = 3 rps), `spinning_fan_keeps_drawing_at_30_fps`, `fan_off_draws_nothing` (idle 0 frames), `hidden_floor_fan_draws_nothing`.

### Task 7.1.3 lock (P7.1.3)
- **Files:** `ui/src/devices/lock.rs`, preset `lock`.
- **Tests:** `lock_tap_requires_confirmation`, `lock_tap_sends_unlock_when_locked`, `lock_colours_by_state` (locked/unlocked/jammed).

### Task 7.1.4 scene / script / button (P7.1.4)
- **Files:** `ui/src/devices/trigger.rs`, `house/src/model.rs` (`House.triggers`), `ui/src/app/shell.rs` (trigger bar in `TopCenter`), `ui/src/editor/` (Triggers panel), both `.ftl`.
- **Tests:** `trigger_services_by_domain`, `trigger_bar_shows_and_runs_house_triggers`, `candidates_are_trigger_domains_not_yet_in_the_bar` (headless UI), `house_without_triggers_loads` (old file), editor round trip.

### Task 7.3.1 LD2450 targets (P7.3.1)
- **Files:** `house/src/model.rs` (`Object.targets`), `ui/src/presence.rs` (new: sensor frame → floor coordinates, marker list), `ui/src/app/redraw.rs` (`Class::Fast`, 10 Hz), shell drawing, editor fields.
- **Tests:** `target_maps_through_pose_and_yaw` (sensor at (2,3) yaw 90°, target x=0 y=1000 mm → floor (1,3)), `zero_target_is_absent`, `target_outside_fov_range_is_dropped`, `fast_class_coalesces_to_10_hz`, `markers_do_not_rebuild_meshes` (scene revision unchanged).

### Task 7.3.2 Aqara FP2 zones (P7.3.2)
- **Files:** `Room.occupancy`, `ui/src/presence.rs` (room fill), editor room form, both `.ftl`.
- **Tests:** `occupied_room_is_filled` (headless: a mesh shape exists), `unoccupied_room_is_not`, `concave_room_triangulates`.

### Task 7.6.3 active house picker (P7.6.3)
- **Files:** `protocol/src/msg.rs` (`HubSettings.house`, `houses`), `app/src/io_thread.rs`, `app/src/house_host.rs`, `ui/src/panels/settings.rs`.
- **Tests:** `switching_house_broadcasts_replacement` (app test with the hub), `unknown_house_is_refused`, settings UI lists houses.

### Task 7.6.4 assign from the device list (P7.6.4)
- **Files:** `ui/src/lists.rs` (`ListAction::Assign`), `ui/src/editor/` (picker uses the list widget).
- **Tests:** `click_device_with_object_selected_assigns` (undoable), `picker_and_list_share_filtering`.

### Task 7.6.1 roof (P7.6.1)
- **Files:** `house/src/model.rs` (`Roof`), `house/src/roof.rs` (mesh), render scene, views menu toggle, editor floor form.
- **Tests:** `flat_roof_covers_footprint`, `gable_roof_ridge_height` (pitch 30°, width 8 m → ridge 2.31 m), `roof_hidden_in_cutaway`, snapshot test of a gable house.

### Task 7.6.2 wall view (P7.6.2)
- **Files:** `ui/src/editor/elevation.rs` (new), editor wiring.
- **Tests:** `drag_opening_changes_offset_within_wall`, `drag_sill_clamped_to_wall_height`, `elevation_edit_is_undoable`.

### Task 7.8.2 multiple HA instances (P7.8.2)
- **Files:** `house/src/model.rs` (`Entity::to_ref` parses `id:`), `core/src/cache.rs` + `core.rs` (per-source replace), `app/src/config.rs` (`[[sources]]`), `app/src/io_thread.rs` (one client per instance, command routing), `app/src/credentials.rs` (`[source.<id>]`), settings HA tab (list).
- **Tests:** `entity_with_source_prefix_parses`, `snapshot_of_one_source_keeps_the_other`, `command_routes_to_its_source` (two mock HAs), `second_ha_down_keeps_primary_banner_clean`.

### Task 7.5.1 Prometheus (P7.5.1)
- **Files:** `sources/src/prometheus.rs` (query config → `/api/v1/query` instant values as entities; `/api/v1/query_range` for backfill), `app/src/poll_sources.rs` (I/O), config.
- **Tests:** parse vector, scalar, error body; `range_backfill_fills_history`; app test against a tiny mock HTTP server in testkit.

### Task 7.5.2 Glances (P7.5.2)
- **Tests:** parse `/api/4/cpu`, `/mem`, `/fs`, `/containers` → `sensor.<name>_cpu` etc.; containers as `binary_sensor.<container>` running.

### Task 7.5.3 Uptime Kuma (P7.5.3)
- **Tests:** parse the status page API (`/api/status-page/<slug>` + `/api/status-page/heartbeat/<slug>`) → `binary_sensor.<monitor>` up/down with `latency_ms` attribute.

### Task 7.7.1 .deb + tarballs + systemd (P7.7.1)
- **Files:** `crates/app/Cargo.toml` metadata, `packaging/systemd/floorlight-hub.service`, `xtask/src/dist.rs`, `.github/workflows/release.yml`.
- **Tests:** xtask unit tests for the tarball layout; `cargo deb --no-build` dry run locally in Docker; the release workflow is exercised at the release (block 3).

### Task 7.7.2 macOS .app (P7.7.2)
- **Files:** `xtask/src/macos_app.rs`, `packaging/macos/Info.plist`.
- **Tests:** `info_plist_has_version_and_bundle_id`; local run produces `target/dist/floorlight.app` that starts.

## Order

7.1.1 → 7.1.2 → 7.1.3 → 7.1.4 → 7.3.1 → 7.3.2 → 7.6.3 → 7.6.4 → 7.6.1 → 7.6.2 → 7.8.2 → 7.5.1 → 7.5.2 → 7.5.3 → 7.7.1 → 7.7.2 → PR → phase 7 review (mode B) → fixes → merge.

## Review focus (for the phase 7 reviewer)

1. A fan spinning on a hidden floor, a fan switched off mid-spin, two fans: idle 0 frames when none is visible and on.
2. A garage cover and a lock: no tap on the 3D object acts without confirmation. Panel buttons (Lock, Unlock, Open, Close) are deliberate actions and do not ask again.
3. A house file from phase 6 (no triggers, no roof, no targets, no occupancy) loads unchanged and saves without new keys.
4. Second HA instance down or with a bad token: the primary keeps working, commands to the second fail visibly, no reconnect storm.
5. Poll sources: a slow or hanging endpoint never blocks the I/O thread or HA traffic; a 10 MB response is refused.
