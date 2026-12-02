# Phase 8 review

- Date: 2026-12-02
- Reviewer: an independent agent (MASTER-PROMPT mode B), with a fresh context and read-only access to the code. Its only write is this report.
- Scope: all of phase 8 on `wp/8-redesign` (no PR yet): the UI redesign WP8.0–WP8.8 and the additions WP8.9–WP8.14. That is `git diff main...wp/8-redesign`, 103 commits from `6fd3afa` to `54d052d`, 474 files (+50771/−3836). Checked against:
  - SPEC §7, §8.6 and §12
  - `phase-8-ui-redesign.md` and the step plan (D1–D40 plus the "Done" notes)
  - the phase 8 rows and owner decisions in `docs/plan/README.md`
  - `docs/design/README.md` (U1–U37)
  - ADRs 0031 (addenda 19–21) and 0040–0049
  - `docs/perf/redesign.md` and `budgets.toml`
- Method:
  - Read the security-relevant code line by line: the add-on mode, ingress, roles, the hub's HTTP/WS changes, the web client's URL handling, the Dockerfile and the release and bench workflows. Read render, core/protocol/house/sources and the UI crate by area, with a focused read-only pass per area.
  - Ran every local gate. All passed:
    - `cargo fmt --all -- --check`
    - `cargo clippy --workspace --all-targets --all-features -- -D warnings`
    - `cargo test --workspace --all-targets`: 126 test binaries, 1480 passed, 0 failed, 3 ignored
    - `cargo check -p floorlight-web --target wasm32-unknown-unknown`
    - `cargo build --release -p floorlight-app`
  - Mac bench at 1920×1080 (Metal, M4 Pro, release build of `54d052d`):
    - `idle`: 0 idle frames, 0.33 % CPU, RSS 36 MiB
    - `orbit`: p95 0.62 ms (p50 0.38)
    - `ui-anim`: p95 0.38 ms (p50 0.12), UI CPU p95 0.12 ms

    These match `docs/perf/redesign.md` (0.62 / 0.38 ms, idle 0.33 %).
  - `budgets.toml`: two lines were added (`ui_frame_p95_ms` per venue, and Mac `orbit_ultra_frame_p95_ms`); nothing was loosened. The `ui-anim` ZimaBoard miss is already with the owner and is not counted here.
  - Not run: nothing against a real Home Assistant, no ZimaBoard bench, no add-on image build.
- Fixes: see the "Fix status" table at the end.

## Summary

Most of the phase is solid:
- **Ingress trust.** The ingress listener (`crates/hub/src/server/ingress.rs`) accepts only the Supervisor proxy's address (`172.30.32.2`): every route checks the peer first and answers 403 to anyone else. `X-Remote-User-Id` is trusted only after that check. With no user header the answer is 401. The listener is not in the add-on's `ports:`.
- **The ingress prefix.** It reaches the page only through `valid_prefix`: path characters only, no `//`, at most 256 bytes. A test covers `"><script>` and `//evil`.
- **Pairing.** The pairing port, cookie and bearer paths are unchanged. `/fonts/{name}` serves a fixed list by exact name.
- **Add-on mode.**
  - Detected from `SUPERVISOR_TOKEN`; HA is reached at `ws://supervisor/core/websocket`.
  - Every file lives below `/data` (tested).
  - The token's `Debug` is redacted, and options parse with defaults.
  - `direct_port=false` binds 7420 to loopback.
  - The HA user list drops system-generated users, and a refused list is not asked for again within 5 minutes (tests `admin_list_cached`, `admin_users_fallback`, `auth_list_maps_admins`).
- **Release workflow.**
  - `contents: read` by default; write access only per job.
  - Actions pinned by SHA.
  - Every untrusted value goes through `env`/`$GITHUB_REF_NAME`. The only `${{ }}` in `run:` are static matrix values and `github.actor`.
  - The tag is checked against the workspace version, and rc tags become draft pre-releases.
  - The bench workflow passes its dispatch inputs through `env`.
- **Dependencies.** The only new crates are `objc2`/`objc2-app-kit`: pinned, minimal features, already in the tree through winit, ADR 0031 addendum 21. The two new `web-sys` features are covered by addendum 20. `epaint_default_fonts` is gone.
- **wasm rule.** The new code in core, protocol, house and sources uses no `Instant`, `SystemTime`, `std::fs`, tokio, threads or locks; time is passed in. The wasm check passes.
- **Render path.**
  - Blur levels and scissor rects are clamped to the target, so a 0×0 resize is ignored and there are no u32 underflows.
  - `BlurRegions` has a fixed capacity.
  - The blur runs only under visible glass and only when something changed.
  - SSAO is built only for Ultra with MSAA, and its uniform layout matches the WGSL.
  - Atlas indices stay u16 per shape.
  - By reading, `render`, `blur_backdrop`, `present`, the SSAO and grid passes allocate nothing per frame (see M5 for the test gap).
- **Idle.**
  - `motion::anim`/`appear` ask for repaints only while they move.
  - The media pill ticks once per second only while playing and visible.
  - The pairing countdown ticks only while a code is valid.
  - Height-feedback repaints settle.
  - The Mac idle bench shows 0 frames.
- **i18n.** `en` and `de` have identical key sets and the same Fluent variables. Every literal key used in code exists in both files, and so do the keys built at runtime (`obj-preset-*`, `panel-state-*`, `settings-quality-*`, …).
- **Protocol.** The fields and variants appended without a version bump are a recorded decision for theme v2 (ADR 0041) and `QuickList` (ADR 0047); see N3.
- **Tests.** The tests ADRs 0043, 0046 and 0048 name all exist, and flow tests exist for palette, search, alerts, media, quick access, scene chrome, settings, panel, editor shell, kiosk and phone.

Four problems should be fixed before the PR: I1–I4.

## Critical

None.

## Important

### I1 – Two dashboard tiles on one entity make the alert list change on every evaluation

`Alerts::evaluate` (`crates/core/src/alerts.rs:211-232`) keeps when a tile entity reached its severity in `crossed`, keyed **by entity only**. Every tile that binds the same entity reads and writes that one entry:
- A tile that gives `None` removes it (`:225-227`).
- A tile with a different severity overwrites it with `unix_ms` (`:229-233`).

Failure scenario:
- Tile A on `sensor.cpu` has `warn = 70`. Tile B on the same entity, on another server card, has `warn = 90`. The value is 80.
- On each evaluation A inserts `(Warning, now)` and B removes it, so on the next evaluation A inserts again with a new `now`.
- `since_ms` changes every time, so `next != self.list` (`:250`) is always true. The hub broadcasts `ServerMsg::Alerts` to every client after each entity change and every `ALERT_TICK_MS`, forever, and the alert's "since" is always "now".

Two related problems:
- Entries of removed tiles are never pruned from `crossed`.
- `Alert.value` is part of the equality, so a threshold alert that is active also re-broadcasts on every value change (85 → 86 → 85 %).

Fix:
- Key `crossed` by tile (index or `(entity, server)`), and retain only the keys of current bindings when you rebuild.
- Leave `value` out of the change check, or round it.
- Add a test with two tiles on one entity and different thresholds: the list stays equal across evaluations.

### I2 – Threshold and battery alerts flap at the limit, and "Hide" undoes itself

There is no deadband:
- A tile alert fires at `v >= warn`/`crit` and clears as soon as `v` drops below (`alerts.rs:211-224`).
- The battery alert fires at `v < battery_pct` (`:198-205`).

`AlertsUi::prune` (`crates/ui/src/alerts_ui.rs:41-43`) forgets a hidden key as soon as the key leaves the list.

Failure scenario:
- A CPU tile with `warn = 80` reads 79.8 / 80.3 / 79.9 / 80.4. The bell count goes 0/1/0/1 with each update, and every change goes out to every client.
- The user hides the alert. At the next dip below 80 the hidden key is pruned, so the next rise shows it again.
- A battery that hovers around 15 % does the same.

ADR 0043 does not address this either way.

Fix:
- Clear a threshold alert only below `warn − margin` (for example 2 % of the threshold) and a battery alert only above `battery_pct + 1`. Alternatively, require the condition for one tick before raising or clearing.
- Test `threshold_does_not_flap_at_boundary`.

### I3 – The add-on image has no CA certificates, so HTTPS from the add-on fails

The image is `debian:bookworm-slim` with only the binary copied in (`deploy/addon/Dockerfile:7-19`). That base has no `ca-certificates`. The hub verifies TLS with `rustls-platform-verifier` (`crates/app/Cargo.toml:54`), and on Linux that reads the system trust store from `/etc/ssl/certs`.

Failure scenario:
- In the add-on, the artwork proxy's agent for absolute URLs (`crates/app/src/artwork.rs:73,102`) cannot verify any HTTPS host. Cover art that HA reports as an external URL never loads in the phase 8 media bar (WP8.11). Typical sources are the Spotify CDN and radio station logos.
- Every extra source on `https://` (Glances, Prometheus, Uptime Kuma, a second HA over TLS) fails too.
- The HA connection itself is unaffected (plain `ws://supervisor`), so the add-on otherwise looks healthy.

Uncertain and unverified (no image was built): the x86_64 binary is built natively on `ubuntu-latest` (glibc 2.39, `release.yml:74`) and runs on bookworm (glibc 2.36). If it references a symbol newer than 2.36, the container does not start. The arm64 binary is built in a `cross` container and is not affected.

Fix:
- Add `ca-certificates` to the image. Without a RUN step, the cleanest way is to `COPY --from=debian:bookworm-slim` with a stage that installs it, or to switch to a base that ships certificates.
- In the `addon` job, check the binary's highest required `GLIBC_` version (`objdump -T`) against bookworm's, or run `docker run --rm <image> --version` in the job as a smoke test.

### I4 – The ingress role is fixed when the panel connects: a fresh HA admin can be a controller, and a demoted admin stays admin

`HubEvent::IngressRole` (`crates/app/src/io_thread.rs:1463-1468`) answers with the role from whatever `IngressRoles` holds at that moment. The role is set once per WebSocket session (`ingress.rs:95-111`) and never re-checked. The user list is fetched only from `ingress_tick` on the 1 s tick, and only once HA is connected (`io_thread.rs:510-517`).

Failure scenarios:
- **Admin gets controller.** HA restarts, or the add-on starts, and an HA admin opens the panel within the first seconds, before `config/auth/list` has answered. With `admin_users` empty they get `controller`, and settings and the editor are hidden. The session stays that way until the WebSocket drops, which can be hours in a panel that stays open, and nothing tells the user why.
- **Demoted admin stays admin.** The same happens after a refused or `disconnected` list answer (`refused` blocks a new request for 5 minutes). The reverse case is a security concern: an HA user who loses admin rights keeps full floorlight admin rights in every open panel session. ADR 0048 implies at most 5 minutes of staleness ("caches it for 5 minutes").

Fix:
- Hold the first ingress answer until the list arrives or a short timeout passes, or re-greet the session with the new role once the list arrives.
- On every new list, close (or re-role) ingress sessions whose role changed. The fanout can find them by `INGRESS_DEVICE` and a stored HA user id.
- Test: an admin who connects before the list arrives becomes admin, and a user removed from `system-admin` loses admin within one list refresh.

## Minor

- **M1** The quick access list loses the entity's source on save.
  - Where: `HubConfig::apply` stores only `e.id` (`crates/app/src/config.rs:285-287`), and `QuickConfig::refs` rebuilds every entry as `SourceId(0)` (`:96-104`). `check_quick` (`protocol/src/msg.rs:442`) does not refuse other sources, and the editor's `quick_bar::candidates` (`crates/ui/src/quick_bar.rs:427-438`) offers every replica entity, including a second HA's (source ≥ 1).
  - Failure: an admin adds `switch.office_fan` from the office HA. After the save the hub sends it back as source 0, so the chip shows unavailable, or toggles the primary HA's entity of the same id.
  - Fix: store `source:id` in `[quick]` (or the source name), or limit candidates and `check_quick` to source 0. Add a round-trip test with a source-1 entry.
- **M2** Settings → Settings navigation drops unsaved device-form edits without asking.
  - Where: `navigate_to` (`crates/ui/src/app/shell.rs:2274-2282`) runs the dirty check only when leaving to a non-Settings page, then calls `settings.open_with` (`:2311`), which overwrites `draft`, `stored` and `night_text` (`panels/settings.rs:192-200`).
  - Failure: change the quality on Settings → Device, then click the header's HA chip or a banner link that opens Settings → Home Assistant. The edits are gone with no prompt.
  - Fix: for Settings → Settings set only `settings.tab` and `ui.page`. Flow test in `tests/settings_v2.rs`.
- **M3** Hub-settings edits are not covered by the unsaved-changes bar or the leave prompt.
  - Where: `SettingsPanel::is_dirty` looks only at the device form (`settings.rs:239`). `HubSettingsPanel::sync` (`panels/hub_settings.rs:146-153`) replaces the draft whenever a new base arrives.
  - Failure: an admin edits alert thresholds; a theme pick from the rail popover, or another admin's save, sends new hub settings, and the edits vanish silently.
  - Fix: keep the draft while it differs from the old base, and include it in the dirty check.
- **M4** Ultra's scene target is capped at a fixed 4096, not at the adapter's limit.
  - Where: `scene_size` (`crates/render/src/quality.rs:23-33`) scales the already-fitted window by up to 1.25 and caps at `MAX_SCENE_SIDE`, not at `max_dim`. `render_size` (`renderer.rs:1443-1448`) fits to `max_dim` only before scaling. The blur pyramid does clamp to `max_dim`.
  - Failure: on an adapter that reports `max_texture_dimension_2d = 2048` (an old GL driver; `cap_limits` keeps the lower value), choosing Ultra in a 2000×1000 window asks for a 2500×1250 target, and texture creation fails validation.
  - Fix: pass `max_dim` into `scene_size` and cap at `min(max_dim, MAX_SCENE_SIDE)`. Unit case with `max_dim = 2048`.
- **M5** The zero-allocation test does not exercise the new render-path functions.
  - Where: `crates/app/tests/alloc_orbit.rs` now calls `present`, but never calls `blur_backdrop`, never draws a UI-only frame from the scene cache (the `ui-anim` path), and never runs Ultra/SSAO.
  - Impact: by reading they allocate nothing, but the dhat rule ("a dhat test enforces this") does not cover them.
  - Fix: add glass regions and `blur_backdrop` to the measured loop, and a few scene-cache-only frames.
- **M6** Phase 8 adds command surfaces that a viewer sees as active.
  - Where: `controls_enabled()` (`crates/ui/src/app/state.rs:1671-1673`) checks only the connection; this is unchanged from `main`. The new quick-bar chips, the media pill (play, seek, volume, source) and the info-card actions all reach `send_command` for a `viewer`.
  - Failure: the optimistic state flips, the hub refuses, the state flips back, and nothing explains why.
  - Fix: `controls_enabled()` also requires `role != Some(Viewer)`. Use it for the chips and the pill.
- **M7** Raw egui widgets remain in phase 8 screens, against the "only `ds/` components" rule (CLAUDE.md, ADR 0040):
  - the tap-confirm dialog's `egui::Button` (`shell.rs:4430-4436`)
  - the trigger bar's `egui::Button` (`shell.rs:2908`)
  - the house picker's `Button::selectable` (`shell.rs:3691`)
  - the settings window in the editor (`settings.rs:553`, `:1512`, `:1522`)
  - `dashboard/setup.rs` (ComboBox, DragValue, and `small_button("×")` as a remove icon at `:186`)
  - the editor's objects list (`lists.rs:673-765`, with "•"/"·" markers)
  - `devices/fan.rs:114` (`selectable_label`)

  Either move them to `ds::widgets`/`ds::icon`, or record which legacy windows are exempt.
- **M8** A hand-edited `hub.toml` can block every hub-settings save.
  - Where: `[alerts]` is not validated on load. `battery_pct` is `f32` in `AlertsConfig` but goes out as `round() as u32` (`config.rs:259-263`; NaN → 0). `apply` refuses any `HubSettings` whose thresholds fail `is_valid` (`:281`), and the UI sends back the loaded values unchanged.
  - Failure: `battery_pct = 0` or `open_min = 0` in `hub.toml`. Every later save from the UI, even a theme pick, fails with "alert thresholds out of range".
  - Fix: clamp `AlertsConfig` on load and make `battery_pct` a `u32`.
- **M9** `uptime_seconds` overflows on hostile input.
  - Where: `crates/sources/src/glances.rs:333` computes `days * 86_400 + h * 3_600 + …` unchecked.
  - Failure: a body with `"99999999999999999 days, 0:00:00"` panics in debug and test builds and wraps in release. A Glances endpoint is a network input.
  - Fix: `checked_mul`/`checked_add` → `None`.
- **M10** The open rule is broader than ADR 0043, and the change is not recorded.
  - Where: `OPEN_COVERS` is `["garage", "gate", "door"]` and `opening` counts as open (`alerts.rs:87`, `:194`). The ADR says "a garage `cover` is open".
  - Fix: add an ADR 0043 addendum, or narrow the rule.
- **M11** On short desktop windows the model ignores the docked panel.
  - Where: `stage_map` (`shell.rs:3010-3025`) returns from the `short` branch before it looks at `panel`. The caller builds `short` from the rail to the right edge (`:3831-3841`), without the panel.
  - Failure: in a 1440×580 window with an object selected, the panel docks (Desktop ≥ 560 px) and the model centres behind it.
  - Fix: intersect `short` with the area right of `panel_rect`. Add one case to the existing `stage_map` test.

## Nit

- **N1** `BlurRegions` derives `PartialEq` over all `MAX_REGIONS` slots, including stale ones past `len` (`render/src/blur.rs:49-53`), so the blur cache can miss for no reason. A NaN rect passes `push`'s empty check and never compares equal. Compare `rects[..len]` and reject non-finite rects.
- **N2** `UP_OFFSET` (`blur.rs:14`) is unused: the up-sample pass writes `DOWN_OFFSET`'s spread.
- **N3** The protocol stays at version 1 while `Welcome.device`, `HubSettings.alerts`/`.quick` and the variants `HaInfo` and `Alerts` were appended (postcard is positional, so `#[serde(default)]` does not help). ADRs 0041 and 0047 record this only for their own messages. Add one line that covers all phase 8 protocol changes, or bump the version before 1.0.0.
- **N4** The web client builds the socket URL from `location.pathname` (`crates/web/src/host.rs:156-160`, `bridge.rs:185-196`). A panel opened without the trailing slash (`/api/hassio_ingress/<token>`) connects to `/api/hassio_ingress/ws`. `document.baseURI` already carries the injected `<base href>` and would be robust.
- **N5** The Dockerfile's base is a floating tag, not a digest, and the hub runs as root in the container.
- **N6** In a dispatched bench run with `quality` or `tweaks` set, `budget-check` judges the tweaked numbers (`.github/workflows/bench.yml:61-87`). Skip `budget-check` unless `quality=auto` and `tweaks=none`.
- **N7** Hard-coded user-visible strings: `"OK"` (accessibility label, `devices/media.rs:352`), `"min"` (`info_card.rs:299`, `hub_settings.rs:316`) and the `"Esc"` chip (`ds/nav/palette.rs:159`).
- **N8** Glyphs used as markers: `"→ {r}"`, `"• {f}"` in `profiles/hydronode.rs:137,142`.
- **N9** Dead code: `ui.settings_request` is never set (`shell.rs:188`, `:1597`), and `heat::heat_menu` (`heat.rs:146`, which uses `ui.radio`) has no caller. `HeatState::apply_changes` indexes `f.rooms[*ri]` unchecked (`heat.rs:101`); it is safe today only because `bind_scene` marks the heat stale.
- **N10** `demo::backfill` derives its first sample from the window's length, not from `start` (`sources/src/demo.rs:1097-1098`), so an unaligned window misses its first points. This only affects the demo.
- **N11** The doc comment "Bumps whenever new themes arrive." now sits above `Replica::quick()` (`core/src/replica.rs` ≈ 351), and `USAGE` in `app/src/args.rs:178` does not list `orbit-ultra`.
- **N12** Uncertain: SSAO samples a multisampled depth texture (`texture_depth_multisampled_2d`). Ultra is blocked on wasm and the kiosk, but not on the desktop GL backend. If the GL downlevel flags do not allow it, picking Ultra by hand there fails validation. Gate `ssao` on the backend or the matching downlevel flag.
- **N13** `edges.wgsl:12`: the Ultra edge-AA `across` value is interpolated with perspective correction, so the falloff is slightly lopsided on lines whose two ends have different depths. `@interpolate(linear)` fixes it.

## Not verified

- That the Supervisor's ingress proxy always sets `X-Remote-User-Id` and strips a client-supplied one. The listener trusts it from `172.30.32.2` as ADR 0048 says.
- Cross-site WebSocket use of the ingress URL: the ingress port skips the Origin check by design (`ingress_websocket_upgrades`). This relies on HA's `ingress_session` cookie policy (SameSite) and the secret ingress token in the path.
- Whether the Supervisor token may read `config/auth/list` (ADR 0048 addendum 1: still open).
- Everything on real hardware: no ZimaBoard bench, no Pi, no touch, no add-on install. The add-on image was not built (see I3).

## Fix status

| ID | Status | Commit |
|---|---|---|
| I1 | fixed | 660446b |
| I2 | fixed | 660446b |
| I3 | fixed (smoke test runs in the release job) | 94cc107 |
| I4 | fixed | 8916ac5 |
| M1 | open: question to the owner in the phase 8 PR | |
| M2 | open: question to the owner in the phase 8 PR | |
| M3 | open: question to the owner in the phase 8 PR | |
| M4 | fixed | 9c91453 |
| M5 | open: question to the owner in the phase 8 PR | |
| M6 | open: question to the owner in the phase 8 PR | |
| M7 | open: question to the owner in the phase 8 PR | |
| M8 | fixed | a70265f |
| M9 | fixed | 9c91453 |
| M10 | fixed (ADR 0043 addendum 1) | 660446b |
| M11 | fixed | 9c91453 |
| N1 | open: question to the owner in the phase 8 PR | |
| N2 | open: question to the owner in the phase 8 PR | |
| N3 | open: question to the owner in the phase 8 PR | |
| N4 | open: question to the owner in the phase 8 PR | |
| N5 | open: question to the owner in the phase 8 PR | |
| N6 | open: question to the owner in the phase 8 PR | |
| N7 | open: question to the owner in the phase 8 PR | |
| N8 | open: question to the owner in the phase 8 PR | |
| N9 | open: question to the owner in the phase 8 PR | |
| N10 | open: question to the owner in the phase 8 PR | |
| N11 | open: question to the owner in the phase 8 PR | |
| N12 | open: question to the owner in the phase 8 PR | |
| N13 | open: question to the owner in the phase 8 PR | |
