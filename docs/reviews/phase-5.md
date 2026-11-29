# Phase 5 review

- Date: 2026-11-29
- Reviewer: an independent agent (MASTER-PROMPT mode B), with a fresh context and read-only access
- Scope: all of phase 5 as on `wp/5.3-themes` (#39 WP5.1 and #41 WP5.2 merged, #42 WP5.3 open; `git diff 75ca614..wp/5.3-themes`, which also contains the ops commits of #40, reviewed lightly). Checked against SPEC (§4, §6, §7, §8, §9, §11, §14), the ADRs (0003, 0013, 0017, 0019, 0024 with addendum 2, 0031 with addendum 15, 0035, 0036), `phase-5-light-sun.md`, the step plan with its fixed values and its five "Review focus" scenarios, the implementer's rulings ledger, `docs/perf/phase-5.md` and the PR descriptions.
- Fixes: see the "Fix status" table at the end

## Summary

Most of the phase is solid:
- **Sun.** `SunTracker` follows the plan: it is sans-io and allocation-free, sends after a new location, after ≥ 1° and on every day flip. The SPA reference and the two NLR calculator cases pass within ±0.1°. The core host owns the clock. `Sun` is sent on hello in the right order, and a resync sends it again.
- **Glow.** Glow is a second view of the emitter slots and is staged with them, so it follows the light state, the dimming, the disconnect grey, the cutaway and the floor views with no new UI code. The cone draw only exists when the house has spots.
- **Shadow.** The shadow map is cached. It is rendered only when dirty and by day, and the cast geometry is uncut and unexploded. It is allocated 1 × 1 until a sun is known. The renderer tests cover every step of review focus 2. The new bindings are WebGL2-compatible: a depth texture, a comparison sampler and `textureSampleCompareLevel`, with no storage buffers. The number of uniforms, samplers and inter-stage variables stays within `pi_limits()`.
- **Quality.** `set_quality` rebuilds pipelines and targets in one call and resizes the shadow map. It goes through `supported_msaa`. A test shows GPU memory is flat over High → Low → High → Low.
- **Themes.** The theme library cannot stop the hub: oversized files are skipped, broken TOML and bad hex give warnings, and built-ins win name clashes.
- **Rules.** The wasm crates build and contain no `std::fs`, tokio, OS clock or locks. `solar-positioning` is pinned with `std` only, and ADR 0031 addendum 15 is complete.
- **Checks.** fmt, clippy, the 878 tests and `cargo deny` pass.

No Critical findings.

Important:
- **I1: egui visuals do not follow the theme once the OS appearance differs from what it was when the theme was applied.** `Context::set_visuals` writes only the style of egui's *current* theme. That theme follows the OS (`ThemePreference::System`, which egui-winit feeds on native and web). When macOS or iOS switch appearance (both do so automatically at sunset), the panels fall back to egui's stock style. Reproduced with egui 0.37.
- **I2: the core broadcasts `Sun` about every 4 minutes all night, and every client draws a frame for each one.** Below the horizon the picture does not change (flat night ambient, no shadow pass). Simulated for Berlin on 2026-12-21: 196 night sends against 92 by day. This breaks "idle = 0 frames" and the plan rule "a `Sun` message requests one frame only if it changes the picture". The test meant to catch it only sends an identical sun.

## Checks run

| Command | Result |
|---|---|
| `git branch --show-current` | `wp/5.3-themes`, working tree clean |
| `cargo fmt --all --check` | clean |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | clean |
| `cargo test --workspace --all-targets` | 878 passed, 0 failed, 3 ignored |
| `cargo check --target wasm32-unknown-unknown` -p core, ha, protocol, house, render, ui, sources, web | all pass |
| static scan of the phase 5 additions in the wasm crates for `std::fs`, `tokio`, `SystemTime`, `Instant::now`, `Mutex`, `RwLock`, `thread_local` | none |
| `cargo deny check` | advisories, bans, licenses, sources ok (warnings: 19 duplicate versions and one `license-not-encountered`, as in phase 4) |
| `cargo build --release -p floorlight-app` | ok |
| `cargo xtask bench --scenario orbit-lit --venue mac --size 1920x1080` | 29 442 frames, p50 0.38 ms, p95 0.38 ms, p99 0.63 ms; `shadow_frame_p95_ms` 0.38, `shadow_renders` 491, quality `high`, RSS 30 MiB, GPU 79.8 MiB |
| `cargo xtask bench --scenario idle-live --venue mac` | 61 frames in 60.6 s (60 idle frames), CPU 0.50 % |
| `gh run view 46304529786` (ZimaBoard bench, merge of #39) | `orbit` 7.62 ms and `orbit-lit` 7.62 ms ✓ (before shadows). `idle-live` CPU 2.62 % failed the old 2 % budget, which ADR 0024 addendum 2 since raised to 5 %. The shadow-frame runs (46304768150, 46306623193) were still running |
| scratch program in `/tmp` (egui 0.37, no repo change) | confirms I1: after `set_visuals(theme)` with the OS light, an OS switch to dark shows stock visuals (`panel_fill` lost) |
| scratch program in `/tmp` (depends on `floorlight-core`) | confirms I2: one day of 60 s ticks in Berlin on 2026-12-21 gives 196 sends at night, 92 by day and 2 flips |

Not run:
- the ZimaBoard and Pi benches (the shadow numbers are pending in `docs/perf/phase-5.md`);
- the web build and the bundle size check;
- anything on WebGL2 in a real browser;
- the 10-minute soak;
- anything against real HA.

## Findings

### Critical

None.

### Important

| ID | Finding | Where | Fix and test |
|---|---|---|---|
| I1 | **egui visuals follow the OS appearance, not only the floorlight theme.** egui 0.37 keeps one style per `Theme`, and `set_visuals` writes `style_mut_of(self.theme(), …)`. With the default `ThemePreference::System`, `theme()` is the OS theme, which egui-winit reports on macOS and in browsers (`prefers-color-scheme`).<br>**Startup:** `Shell::new` writes `Visuals::dark()` while the system theme is still unknown, so it goes into the Dark slot. With the OS in light mode the UI starts in stock light visuals, even though the scene is Blueprint dark.<br>**Later:** `apply_theme` writes only the slot of the OS theme at that moment. When macOS "Auto" appearance or iOS automatic dark mode flips (both at sunset, so at the same time as floorlight's Auto flip), egui switches to the other slot. That slot holds stock visuals, and the panel, accent, text and warning colours are lost. This happens on the owner's Mac and on the iPhone web client.<br>So "egui visuals follow the theme" (P5.3.1 acceptance) holds only while the OS appearance stays the same. `visuals_follow_the_theme` tests the `Visuals` value, not the `Context`. | `crates/ui/src/app/shell.rs:273`, `shell.rs:1380-1384` (`apply_theme`), `crates/ui/src/app/theme.rs:25` | Pin egui's theme to floorlight's: in `apply_theme` (and in `Shell::new`) call `ctx.set_theme(if p.dark { Theme::Dark } else { Theme::Light })` and write the visuals into that slot (`ctx.set_visuals_of(theme, v)`), or write both slots. Test: a `Context` that runs frames with `RawInput.system_theme = Light`, then `Dark`, after a dark theme was applied → `ctx.style().visuals.panel_fill == panel` and `dark_mode` in both frames. Same for a light theme. |
| I2 | **About 200 needless frames per night on every client.** `SunTracker::update` applies the 1° rule below the horizon too. At night the sun keeps moving, so `Sun` goes out about every 4 minutes. `AppState::on_server_msgs` sets `changed = true` for any sun that differs, so every client wakes and draws a frame. The renderer then marks the shadow dirty but skips the pass, because it is night, and night shading is a flat 0.45 that does not depend on the direction. The picture is identical.<br>Simulated for Berlin on 2026-12-21: 196 sends at night against 92 by day. This breaks CLAUDE.md "Idle = 0 frames" and the plan's global constraint ("a `Sun` message requests one frame only if it changes the picture (shadow dirty or theme flip); the 60 s sun tick itself never draws"). The cost per frame is small, but a Pi kiosk wakes all night. `idle_sun_tick_without_change_draws_nothing` only re-sends an identical sun, so it cannot catch this. | `crates/core/src/sun.rs:116-123`, `crates/ui/src/app/state.rs:934-940` | Fix both ends: (1) in `SunTracker::update`, while `!old.day && !new.day`, send only on a day flip or a reset; (2) in `on_server_msgs`, request a frame only if `day` flipped or the new sun is by day (store the sun either way). Tests: core `night_sends_only_the_flip` (a night of 60 s ticks → 0 sends until sunrise, then 1); ui `night_sun_change_draws_nothing` (two different night suns → `on_server_msgs` returns `false`, and the theme does not change). |

### Minor

| ID | Finding | Fix and test |
|---|---|---|
| M1 | **Auto quality is not "p95 over 3 s".** `AutoQuality::on_frame` resets the window on *any* frame ≤ 33.3 ms, so it steps down only if every interaction frame of 3 s is slow. A device that alternates 20 ms and 45 ms frames (p95 45 ms) never steps down. The acceptance says "steps one level down if orbit p95 exceeds the budget for 3 s", and the fixed-values table says "3 s of interaction frames with p95 > 33.3 ms". The test encodes the stricter rule ("one fast frame resets") (`crates/ui/src/app/quality.rs:33-48`). | Keep a fixed-size ring (no allocation) of the last 3 s of interaction frame times, and step when its p95 > 33.3 ms with at least 3 s covered. Test: alternating 20 / 45 ms for 3 s → `Some(Medium)`; 94 % of frames at 20 ms → `None`. |
| M2 | **`alloc_orbit` has no sun and no shadow frames.** The plan's global constraint says "alloc_orbit gets lamps on and a sun", and Task 5.2.2 Step 7 says "`alloc_orbit` includes those frames". The test sets no sun, never calls `take_sun`/`take_theme`/`set_sun`/`invalidate_shadow` and never renders a shadow frame. Reading the code, those paths do not allocate today, but nothing enforces it (`crates/app/tests/alloc_orbit.rs:53-221`). | Send a `Sun` and a `Theme` in the snapshot. Each frame, call `take_theme`/`take_sun` and, on `leaves_moved`, `invalidate_shadow`, as `Shell::redraw` does. Invalidate every 60 frames. Assert `renderer.shadow_renders() > 0` and keep `ours == 0`. |
| M3 | **The 🧪 acceptance of P5.2.2 is ticked without the ZimaBoard numbers.** `docs/plan/README.md` marks P5.2.2 ☑, but `docs/perf/phase-5.md` still says "_pending: bench run 46304768150_" for the orbit p95 with shadows and the shadow-frame p95. At review time that run and run 46306623193 were still going. The P5.3.2 ZimaBoard row (`--quality low/high`) is "run by hand" and has no number. | Before #42 merges, put the ZimaBoard numbers from the bench job into `docs/perf/phase-5.md`. If the shadow frame or the orbit misses a budget, report it to the owner (CLAUDE.md) instead of ticking. |
| M4 | **Theme files: the size check and the read are separate, and the read runs on the I/O loop.** `ThemeLibrary::load` checks `metadata().len()` and then calls `read_to_string`. A file that grows in between, or a symlink to a special file that reports length 0 (`/dev/zero`, a FIFO), is read without a bound or blocks. The read is blocking `std::fs` inside the async I/O loop. It runs at start and on every `SetHubSettings`, even when the save failed, and the number of files is not capped. The directory is the owner's, so the risk is low (`crates/app/src/themes.rs:156-175`, `crates/app/src/io_thread.rs:407-424, 697-713`). | Open the file and read through `take(THEME_MAX_BYTES + 1)` (more than the cap → skipped). Skip anything that is not a regular file (`symlink_metadata`, or `metadata().is_file()`). Cap the count (e.g. 64) and call `load_themes` only when `apply` succeeded. Test: a 70 KiB file that reports a small size is impossible to fake portably, so test `take` with a FIFO on unix or a non-regular entry → skipped with a warning. |
| M5 | **User themes are "imported through the settings" only in a narrow sense.** The bundle importer writes `<config>/themes/*.toml`, but nothing reloads the library afterwards. A theme shows up only after an admin saves the hub settings or the hub restarts. The settings UI has no way to import a single theme file. This follows the plan ("the bundle importer already writes there"), but it is weaker than the acceptance wording (P5.3.1). | Owner decision: accept until P6.1.1, or reload the themes when an import reports `theme imported`, plus an "Import theme…" action in Hub settings. Either way, write the current behaviour into the P5.3.1 checkpoint text. |
| M6 | **The new `HubSettings` fields depend on "no released peer"; `#[serde(default)]` does nothing here.** The codec is postcard, which is positional, so `#[serde(default)]` on `theme_dark`/`theme_light` has no effect. Because the fields sit in the middle of the struct, any peer from before phase 5 misdecodes `HubSettings`/`SetHubSettings` and fails on `ServerMsg::Sun`/`Theme`, while `PROTOCOL_VERSION` 1 passes the hello. The owner runs a hub on the ZimaBoard and clients on the Mac and the iPhone, so updating one side first breaks the connection after the hello, not at it. This is within the plan ("`PROTOCOL_VERSION` stays 1"), but the attribute suggests a compatibility that does not exist (`crates/protocol/src/msg.rs:106-112`). | Remove the misleading attribute, or keep it and add a comment that postcard ignores it. Note in the WP5.3 PR that hub and clients must be updated together. If this matters to the owner, bump `PROTOCOL_VERSION`, so a mismatch is refused cleanly at the hello. |

### Nit

| ID | Finding |
|---|---|
| N1 | Between geometric elevation −0.833° and an apparent elevation of 0°, the sun is `day = true` while `sun_direction` points below the horizon. For those few minutes the shadow pass renders from below. The floors get a Lambert term of 0, so the effect is invisible, but the pass is wasted. Clamp `dir.z ≥ 0` in `sun_direction`, or skip the pass when `dir.z ≤ 0` (`crates/render/src/shadow.rs:24-28`, `crates/core/src/sun.rs:113`). |
| N2 | `shadow_bounds` uses only walls, floors and ceiling slabs. Objects outside that box, such as garden lamps or furniture on a terrace, are clipped out of the shadow map and do not cast (`crates/render/src/scene.rs`, `shadow_bounds`). |
| N3 | The fixed-values table says the built-in dark file matches the placeholder "± 1/255". The test allows 0.006 *linear*, which is about 1/255 in sRGB at those values (ruling 30). Both palettes stay in the code until the cleanup, so the runtime dark (from the file) and the snapshot dark (placeholder) differ slightly. Write the interpretation into the table or finish the cleanup. |
| N4 | `request_history`'s doc comment ("Sends the next recorder batch…") is now on `load_themes`, and `request_history` has none (`crates/app/src/io_thread.rs:403-404`). |
| N5 | The Hub settings pickers list every theme in both slots, so a light theme can be picked as the "dark theme". Then Auto shows light at night and egui uses light visuals. Filter each picker by `ThemePalette.dark`; this needs `ThemeSpec.available` to carry the flag. |
| N6 | Review focus 3 asks for "one staged range, one buffer write". The glow has its own buffer, so a flush writes two ranges (instances and glows). That is fine, but it should be stated in the plan. |
| N7 | Documented test renames: `glow_follows_staged_emissive_without_alloc` → `glow_follows_staged_emissive` (the allocation half is in `alloc_orbit`, ruling), `glow_adds_two_draw_calls` → `glow_adds_one_draw_per_kind_group`, `shadow_only_ceiling_is_not_drawn` → `shadow_only_ceiling_casts_but_is_not_drawn`, the four sun snapshots → `sun_times_of_day`, the two theme snapshots → `themes_dark_and_light`, and `sun_round_trips` → covered by the protocol round-trip list. Not documented: the morning and evening snapshots use different angles (ruling 21) than the plan's table. The table was not updated, although the plan asks for it ("the change then goes into this table in the same PR"). |

## Review focus

1. **The sun crosses the horizon between two 1° updates, or HA's location changes.**
   - **Holds:**
     - `SunTracker::update` sends whenever `day` flips (`day_flip_is_sent_below_one_degree`, a 10 s step with < 1° of movement).
     - A new `get_config` calls `set_location(Some(..))`, which resets `sent`; `Io::flush` then calls `Core::tick` at once (`new_location_resets_the_tracker`, `get_config_sends_sun`).
     - In the client, the flip sets `changed`, and `take_theme` switches the palette in that frame.
     - The renderer skips the pass when `day` is false.
   - **Caveats:**
     - HA sends `get_config` only after (re)connecting, so a location edited in HA takes effect at the next reconnect. That is what the plan says.
     - At night the 1° rule still sends (I2).
2. **A door opens while the sun shines through it, and the editor moves a wall.**
   - **Holds:**
     - `AppState::frame` reports `leaves_moved` on every tween step and on direct sets (ruling 23).
     - The shell and the bench call `invalidate_shadow`.
     - Editor changes and theme flips go through `set_house`, which marks the map dirty.
     - `shadow_renders_only_when_dirty` covers each step: the counter stays at 1 over ten idle frames, a 0.5° change re-renders, the same sun again does not, `None` and night do not, and a new house does.
   - **Caveat:** window sashes are four frame bars, so the sun still gets through a closed window.
3. **40 lamps flip on at once, then brightness sliders drag.**
   - **Holds:**
     - `stage_instances` copies each emissive into its (up to two) glows and widens one pending glow range. One `flush_uploads` writes the instance range and the glow range, two `write_buffer` calls (N6).
     - `glow_follows_staged_emissive` checks the colours for all 40 lamps.
     - `alloc_orbit` runs with all 40 lamps on and finds 0 allocations in floorlight code.
     - Glow does not touch `RedrawPolicy`, so it adds no frames.
4. **A broken or partial user theme file.**
   - **Holds:**
     - Missing keys come from the built-in of the file's `dark` base (`missing_keys_fall_back_to_the_builtin_base`).
     - Bad hex and unknown keys give a warning with the file and the key, and the value falls back (`bad_hex_is_reported_with_key`).
     - Files over 64 KiB are skipped (`oversize_file_is_skipped`) and built-ins win name clashes (`builtin_wins_name_clash`).
     - Broken TOML and an unreadable directory leave the built-ins (`unreadable_dir_gives_builtins_only`).
     - `load` cannot fail, and the built-ins are compiled in and tested.
   - **Caveats:**
     - The size check and the read are separate steps, and special files are not handled (M4).
     - Warnings are logged on every reload, not "once".
5. **Quality changes at runtime.**
   - **Holds:**
     - `set_quality` clamps MSAA through `supported_msaa`, returns early for the same preset, and rebuilds the wall, block, edge and glow pipelines together with the targets in one call. No frame can see mismatched sample counts.
     - egui renders onto the surface at 1×, independent of the scene MSAA.
     - The shadow map is replaced (if allocated) and marked dirty, and the cones follow.
     - `set_quality_recreates_targets_once` checks: MSAA, the 0.75 render size, a 1024 map that re-renders, one draw call fewer, flat GPU memory over four switches, and no re-render for the same preset.
     - `msaa_falls_back_when_unsupported` passes.
     - Auto steps down on the next redraw and never steps up.
   - **Caveat:** the step-down rule is stricter than p95 (M1).

## Rulings ledger

The rulings are sound, with these notes:
- **Ruling 21** (other snapshot angles) needed the fixed-values table updated (N7).
- **Ruling 22** (patch contrast +15, faint patch) is correctly raised as an owner question in #41.
- **Ruling 31** (a theme flip goes through `set_house`) is safe: `set_scene` marks every bound entity dirty and the same redraw applies them, so lamps, glows, leaves and cutaway are back in the flip frame.
- **Ruling 34** ("interacting" = `animating`) means door swings and wall tweens count as interaction frames. That is acceptable.

## Fix status

| Finding | Status | Commit/PR |
|---|---|---|
| I1 egui visuals follow the OS theme | fixed: `theme::apply` pins egui with `set_theme` and writes `set_visuals_of` (test `apply_pins_egui_to_the_theme`, red on the old code) | wp/5.R-review-fixes |
| I2 ~200 sun sends per night | fixed: no sends while the sun stays below the horizon; the sunset and sunrise flips are still sent (test `night_moves_are_not_sent`, 184 → 1) | wp/5.R-review-fixes |
| M2 `alloc_orbit` without sun/shadow frames | fixed: fixed sun, shadow re-render every 60 frames, still 0 allocations | wp/5.R-review-fixes |
| M3 ZimaBoard shadow numbers pending | fixed: orbit p95 12.38 ms with shadows (budget 16.7), shadow frames p95 23.1 ms, in `docs/perf/phase-5.md` | wp/5.R-review-fixes |
| M1 Auto quality not p95 | fixed: 3 s windows, step when > 5 % of frames are slow (test `uneven_frames_step_down_by_p95`) | wp/5.R-review-fixes |
| M4 theme file read | fixed: regular files only, bounded read (test `special_files_are_skipped`) | wp/5.R-review-fixes |
| M5 theme import | moved to P6.1.1 (owner) | plan |
| M6 protocol compatibility | accepted until the first release (owner); noted in the step plan | plan |
| N1 shadow pass from below | fixed (test `no_shadow_pass_from_below_the_horizon`) | wp/5.R-review-fixes |
| N2 shadow bounds without objects | fixed (test `instance_bounds_cover_every_object`) | wp/5.R-review-fixes |
| N3, N6, N7 | documented in the step plan | wp/5.R-review-fixes |
| N4 doc comment | fixed | wp/5.R-review-fixes |
| N5 theme pickers | fixed: `ThemeEntry { name, dark }`, each picker lists its base only | wp/5.R-review-fixes |
| Owner: sun patch faint | shading `0.4 + 0.8 · lambert · shadow`; sun test asserts +40 | wp/5.R-review-fixes |
