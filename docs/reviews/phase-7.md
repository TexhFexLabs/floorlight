# Phase 7 review

- Date: 2026-11-30
- Reviewer: an independent agent (MASTER-PROMPT mode B), with a fresh context and read-only access
- Scope: all of phase 7 on `wp/7-extras` (PR #55), `git diff origin/main...HEAD`: 17 commits from `f11e292` to `591ff7f`, 132 files (+8023/−114). Checked against SPEC §7/§8, ADRs 0003/0006/0011/0012/0013/0021/0024/0027/0031/0033–0036, `phase-7-extras.md`, the step plan with decisions D1–D17 and its five "Review focus" scenarios, and the PR description.
- Method: read the code and ran every local gate:
  - `cargo fmt --all -- --check`, clippy `-D warnings` and `cargo test --workspace --all-targets` (105 test binaries) all passed; the wasm check of `floorlight-web` passed.
  - `cargo xtask web-build` and a release build.
  - Mac bench at 1920×1080 (M4 Pro): `idle` 0 idle frames, 0.22 % CPU (v1: 0, 0.17 %); `orbit` p95 0.38 ms (v1: 0.38 ms); `idle-live` 60 frames in 60 s, p95 2.38 ms, 0.40 % CPU (v1: 1 frame/s, 3.12 ms, 0.58 %). No regression. The bench house has no fan, cover or radar, so these numbers say nothing about the new animation paths (see I3).
- Fixes: see the "Fix status" table at the end

## Summary

Most of the phase is solid:
- **Hub house picker (P7.6.3).** `SelectHouse` is admin-only in `roles.rs:30-34` and in the registry (`registry.rs:129-135`). The stem is accepted only if `house_stems(dir)` lists it (`io_thread.rs:763`), so `../home`, `""` and `flat.ron` are refused (test `hub_houses.rs:112`). A house that only lives in memory is saved first; `bump_above` makes the new house a new revision, so a stale `SaveHouse` conflicts instead of overwriting it.
- **Tap confirmation.** One path from a 3D tap to a command: `AppState::tap` (`state.rs:1441-1458`), then `run_tap` or the `confirm` prompt. `on_tap` has no other caller; panel buttons act directly (`lock.rs:67-80`, `cover.rs:105-115`).
- **Old house files.** All five new fields carry `#[serde(default, skip_serializing_if = …)]` (`House.triggers`, `Floor.roof`, `Room.occupancy`, `Object.targets`); `Roof` validation sits in `validate`.
- **Core with several sources.** `Core::on_source` (`core.rs:148-190`) only touches its own source; a source snapshot goes out as a delta; the primary's snapshot keeps the others' entities (`core.rs:113-118`); `core/tests/sources.rs` covers both directions.
- **Second HA connection behaviour.** A down instance answers commands with `not_connected`; `AuthFailed` stops reconnecting; the backoff prevents a storm; a missing token skips the source and commands fail with `unknown_source`.
- **Poll sources.** Each poll runs in `spawn_blocking`; the ureq agent has a 5 s `timeout_global` and follows no redirects; the body is capped at 4 MiB; a failed poll marks the last entities `unavailable`.
- **Credentials.** Extra HA tokens live only in `credentials.toml [sources.<id>]`; `save_ha_to` keeps the other tables; bundles carry credentials only with `with_secrets`; `HubSettings` never carries source URLs or tokens.
- **Release workflow.** Only on `v*` tags, gated on `github.repository`, `contents: read` by default, actions pinned by SHA, uploads to a draft release.
- **Redraw policy.** `Class::Fast` is coalesced to 100 ms; presence draws through egui and never touches meshes; a fan that is off or on a hidden floor draws nothing.
- **i18n.** Identical key sets in `en` and `de`; the German is correct; no hard-coded UI strings.

Three problems should be fixed before the merge: I1, I2, I3.

## Critical

None.

## Important

### I1 – Entities of other sources cannot be picked; the guide and D10 say they can

`Core::on_entity_list` (`crates/core/src/core.rs:256-286`) answers `ListEntities` with HA's registry list (source 0 only), falling back to the cache only when the registry is refused. The editor's picker, the devices tab's `assign_candidates`, the trigger window and the radar prefix fill all use it, so none offers an entity of source ≥ 1. `docs/guide/sources.md:48` says "The editor's picker and device list do this for you" and D10 says "The editor picker lists source names"; neither is implemented and no ruling is recorded.

The guide also says dashboards accept `"4:sensor.zima_cpu"`. Dashboard tiles store `EntityRef` (`{ source, id }`, `protocol/src/entity.rs:26-30`), so that string does not deserialize in `hub.toml`.

Fix: the core host appends the cached entities of every source ≥ 1 to the `EntityList` (source name as `device`); either give `EntityRef` a string serde form for dashboards or correct the guide; test that the picker list contains a configured source's entities.

### I2 – A second HA that is down keeps stale values and is shown nowhere (review focus 4, partly)

`send_outputs` only logs an extra HA's state (`crates/app/src/sources.rs:268-282`) and `Io::on_source` ignores `ev.state`; the core keeps that source's entities at their last values. D11's warning row in Settings → Home Assistant does not exist.

Failure scenario: the office HA reboots or its token is revoked; for hours the 3D view shows the office light `on` and old sensor values, with no badge and no banner. The bad-token path has no test.

Fix: on `Reconnecting`, `Disconnected` or `AuthFailed` of source n, mark its entities `unavailable` (the next snapshot restores them); carry per-source states to admins and show the D11 row; app tests for a second mock HA that goes away and one with a bad token.

### I3 – A spinning fan re-renders the shadow map in every spin frame

In `AppState::frame`, every motion that does anything sets `leaves_moved = true`, including every spin frame (`crates/ui/src/app/state.rs:1649`); the shell then calls `renderer.invalidate_shadow()` (`crates/ui/src/app/shell.rs:716-717`). `docs/perf/v1.md` gives 17–23 ms for a shadow frame on the ZimaBoard against 11–12 ms for a normal one, so one visible fan makes every one of 30 frames/s a shadow frame. The cost is unmeasured (no bench scenario has a fan).

Fix: set `leaves_moved` only for cover tweens, not for spin (fan blades' shadows are invisible at this scale); add a bench scenario with a spinning fan and record its numbers.

## Minor

- **M1** The spin check uses `policy.is_visible(e)`, which ORs all visibility bits (`redraw.rs:138-140`, `state.rs:1626`): a fan also visible through an overlay or dashboard keeps 30 FPS while its floor is hidden. Test the `Vis::SCENE` bit only.
- **M2** `refresh_scene_visibility` marks presence entities visible regardless of the editor; with the editor open a moving radar target still asks for up to 10 frames/s. Clear `Vis::PRESENCE` while the editor is open.
- **M3** Prometheus range backfill (D9) is not wired: `range_url` and `parse_range` have no caller in `crates/app`; the test `range_backfill_fills_history` only covers the parser and `HistoryStore`. Wire it or record a ruling.
- **M4** Review focus 5 is untested at host level: no test serves a 10 MB body or a stalling endpoint through the hub.
- **M5** Glances: a failed `containers` fetch is ignored, but a parse error of that body fails the whole poll (`sources.rs:465`). Treat it like a fetch error.
- **M6** `reload_after_bundle` (`io_thread.rs:933-963`) does not restart `self.sources`; imported `[[sources]]` take effect only after a restart.
- **M7** The Uptime Kuma slug goes into the URL path unencoded (`sources.rs:471`). Encode or validate it.
- **M8** Prometheus and Glances have no credentials path; users behind auth must put `user:pass@` into the URL in `hub.toml`, which bundles export without "with secrets" and error logs may show. Refuse userinfo in `validate` or add `[sources.<id>]` auth.
- **M9** The `gable_roof` snapshot has only a Metal reference; on CI it reports "no reference" and guards nothing.
- **M10** `alloc_orbit` does not cover fan spin, cover tween or `Presence::markers`.
- **M11** `.deb` with `depends = "$auto"` for aarch64 on an amd64 runner may fail in `dpkg-shlibdeps`; first real run is the release. Suggest a `workflow_dispatch` dry run before block 3 ends.
- **M12** `docs/guide/home-assistant.md:32` does not list cover, fan, climate, lock or scene/script/button.
- **M13** The confirmation prompt falls back to the login key `ha-login-confirm` when a kind has no `tap_label` (`shell.rs:3013`); use a neutral key.

## Review focus scenarios

1. **Fans and idle: holds, with I3 and M1.** A fan spins only with `spin > 0` and a visible entity; the shell wakes every 33 ms only while `needs.spinning`; off mid-spin stops at the next frame; a hidden floor never spins; with two fans the last one switched off ends the wakes.
2. **Garage cover and lock: holds.** A 3D tap asks first; the command runs only through `confirm_tap` after OK; panel buttons do not ask again.
3. **Phase 6 house file: holds.** Every new field is `default` plus `skip_serializing_if`.
4. **Second HA down or bad token: partly.** The primary keeps working and the banner follows it; commands fail visibly; no reconnect storm. But the down instance's entities stay stale with no indicator (I2), and the bad-token path is untested.
5. **Slow or large poll endpoint: holds by reading, untested (M4).**

## Not verified

- Pi or touch hardware. The ZimaBoard cost of I3 is derived from `docs/perf/v1.md`, not measured.
- Whether a dashboard tile `"4:sensor.x"` fails to load `hub.toml` or is dropped.
- The release workflow, cross builds and cargo-deb `$auto` for arm64.
- Whether `ureq` error texts contain the URL (M8).

## Fix status

| Finding | Status | Commit / note |
|---|---|---|
| I1 | fixed | `Core::on_entity_list` appends every extra source's cached entities (device = the source's name; `set_source_names`); picker, device list, trigger window and dashboard setup offer them; `docs/guide/sources.md` corrected (dashboards store `{ source, id }` in `hub.toml`). Test `entity_list_includes_other_sources` |
| I2 | fixed | a non-connected state of an extra HA marks its entities `unavailable` (`Core::mark_unavailable`), the next snapshot restores them. Tests `lost_source_marks_its_entities_unavailable`, app `second_ha_drop_marks_its_entities_unavailable`. Ruling: no separate settings row in V1; the unavailable entities are the indicator (D11 deviation, recorded here) |
| I3 | fixed | spin frames no longer set `leaves_moved` (only cover tweens re-render the shadow map); test in `spinning_fan_keeps_drawing_until_off`. A fan bench scenario is not added: with no shadow re-render a spin frame is an ordinary frame (orbit p95 on the ZimaBoard 12.4 ms) at 30 FPS |
| M1 | fixed | spin checks `is_visible_in(.., Vis::SCENE)`; test in `hidden_floor_fan_does_not_spin` |
| M2 | fixed | `AppState::set_presence_drawn`; the shell clears presence visibility in the editor and on the dashboard page; test `presence_asks_for_no_frames_while_not_drawn` |
| M3 | ruled | Prometheus range backfill stays unwired in V1: a Prometheus entity's history starts with the hub. `range_url`/`parse_range` remain for a later backfill; CHANGELOG wording corrected |
| M4 | fixed | app test `oversized_or_stalling_poll_never_blocks_the_hub`: a 10 MB body and an 8 s stall mark the entity unavailable while primary commands answer within 1 s |
| M5 | fixed | a Glances containers parse error is logged and skipped; cpu, mem and fs stay |
| M6 | fixed | `reload_after_bundle` restarts the sources (`start_sources`) |
| M7 | fixed | `validate` refuses a Kuma slug other than letters, digits, `-`, `_` |
| M8 | fixed | `validate` refuses URLs with userinfo |
| M9 | fixed | `gable_roof.lavapipe.png` generated in the CI container (`floorlight-ci`, lavapipe) |
| M10 | fixed | `alloc_orbit` now runs a spinning fan, a moving blind and a radar target: 0 allocations |
| M11 | ruled | a `workflow_dispatch` dry run of the release workflow into a throw-away draft is part of the release step (P6.5.3, after block 3) |
| M12 | fixed | `docs/guide/home-assistant.md` lists the phase 7 kinds and links the sources guide |
| M13 | fixed | neutral key `tap-confirm-run` |
