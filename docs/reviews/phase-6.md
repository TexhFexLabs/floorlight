# Phase 6 review

- Date: 2026-11-30
- Reviewer: an independent agent (MASTER-PROMPT mode B), with a fresh context and read-only access
- Scope: WP6.1 (#46), WP6.2 (#47), WP6.3 (#48), WP6.4 (#49) and WP6.6 (#50) as merged on `main` at `a8f07de` (`git diff 28b91f8..a8f07de`; WP5.F was reviewed with its own PR and is only touched where phase 6 builds on it). WP6.5 is not started. Checked against SPEC (§3, §7, §8.6, §10.2, §10.3, §11, §12, §14), ADRs 0008, 0029, 0031 (addenda 16, 17) and 0036, `phase-6-v1-completion.md`, the step plan with its decisions D1–D12, fixed values and five "Review focus" scenarios, and the PR descriptions.
- Method: I read the code. No full build ran (target/ was wiped and the build is long), so nothing here relies on test results. CI was green on every merged PR.
- Fixes: see the "Fix status" table at the end (empty until the fix round)

## Summary

Most of the phase is solid:
- **Bundle reader.** `bundle::read` checks the total size before it parses anything. It refuses `enclosed_name() == None` and any component that is not `Normal`, bounds every entry with `take(MAX_ENTRY_BYTES + 1)` (so a size header that lies cannot make the read unbounded), and refuses `format > 1`. `apply` validates every document before the first write, writes houses as new files, keeps existing themes, backs up both config files, and writes credentials only when the box is ticked and the transport allows it. Export leaves credentials out unless they are asked for and `credentials_allowed` is true.
- **Backups.** Rolling `prune` still matches only `<stem>.<digits-dash>.ron`, so daily and migration backups never count against the 20. The cap always keeps the newest backup of each house. `restore_backup` accepts only names that `list_backups` returned for this stem, and it backs up the current house first. Restore bumps the revision and broadcasts the house through `house_replaced`.
- **Login and refresh.** The sans-io `ha::login` parses HA's real response shapes. `refresh_due` runs on the loop's monotonic clock (`Instant`) and renews at half the token's life when the token is short-lived. `invalid_grant` marks the refresh as dead, and a test shows no retry after a revocation. Login and bundle secrets are gated on `credentials_allowed`. The admin-only list in `roles.rs` covers every new `ClientMsg`.
- **Kiosk state machine.** `IdleMachine` is sans-io and exact: home at 120 s, dim at 300 s, `in_night` wraps midnight with an inclusive start and exclusive end, and deadlines feed `next_wake_ms`. While the screen is off, `flush` holds the redraw flag back, so the wake frame shows the current state.
- **Pairing page and QR.** `?code=` is filled in only when it is exactly six ASCII digits; nothing else from the query reaches the page. The QR is cached per code. The hub's listener sniffs TLS against plain HTTP, so the `http://` QR URL works on a TLS hub.
- **Settings and i18n.** `DeviceSettings` round-trips and keeps unknown keys, and `write_atomic` now does fsync-then-rename at 0600. The web client stores its settings under the existing prefs key. The i18n lint runs in CI.

Three problems should be fixed before WP6.5:
- the kiosk idle machine never sees input that egui owns (C1);
- bundles over 1 MiB kill the web or client session (I1);
- an abandoned MFA step blocks every later login until restart (I2).

## Critical

### C1 – The kiosk idle machine never sees egui input: panels close while in use, and a wake touch reaches egui (review focus 5)

`crates/ui/src/app/input.rs:105-109` returns early when `shell.pointer_to_egui(..)` claims a press, move or release. So `Shell::pointer` (`crates/ui/src/app/shell.rs:1900-1925`) never runs for touches on panels, overlays, the settings window or the on-screen keyboard, and neither `IdleMachine::on_input` nor the wake-and-swallow logic runs. The native host has already passed the event to `egui_winit` (`crates/app/src/shell.rs:550-556`), and egui requests its own repaint there, which bypasses `Shell::flush`.

Consequences on a touch kiosk under cage (Wayland touch sends `Touch` events only, no `CursorMoved`):
1. Someone using the detail panel, a slider or the OSK for two minutes is "idle": `GoHome` closes the panel and the OSK under their finger, and the screen dims at 5 min.
2. A touch on a dimmed or dark screen that lands on an egui widget does not wake the screen and is acted on by egui. Overlay cards, media controls and an open panel's buttons all count, because the software dim area is `interactable(false)` and with a sysfs backlight there is no overlay at all. Review focus 5 ("the first touch only wakes, it never toggles a lamp") holds only for presses in the free 3D area.

The tests miss this: `crates/ui/tests/kiosk.rs` and the shell unit test call `Shell::pointer` directly and never go through `input::window_event`. A side effect of the same early return: `ui.last_touch` (D9's "the last pointer event was a touch") is only updated by 3D-view touches.

Fix: notify the idle machine at the top of `input::window_event` for every pointer and touch event, before the egui routing. When it reports "woke", drop the event for egui too: consume it in the host before `egui_winit`, or clear the injected pointer events for that frame. Add a test that drives `input::window_event` with a touch on a panel button while the screen is dimmed, and one that keeps the idle timers reset while touches land on a panel.

## Important

### I1 – A bundle over 1 MiB closes the web or client session

`decode_frame` (`crates/hub/src/server/mod.rs:368-382`) closes any session whose non-`SaveHouse` frame is larger than `MAX_FRAME_BYTES` (1 MiB). `ClientMsg::ImportBundle` is not exempt, yet the protocol comment says uploads are "bounded by the hub's 16 MiB message limit" (`crates/protocol/src/msg.rs:431`). The web picker accepts bundles up to 256 MiB (`crates/web/src/host.rs:523`). An import of a setup with a large house (SH3D imports) or several houses from the web client or a native client therefore drops the connection with no message. Preview and apply both send the full bytes, so even the preview fails. No test sends an `ImportBundle` larger than 1 MiB through the hub.

Fix: allow `ImportBundle` up to `MAX_SAVE_BYTES` (16 MiB), as `SaveHouse` is. Have the web picker refuse files over that size with a visible error instead of a console message. Fix the protocol comment, and add a hub test with a 2 MiB bundle.

### I2 – An abandoned MFA step blocks every later HA login until restart

`start_login` refuses with `busy` while `self.login.is_some()` (`crates/app/src/io_thread.rs:482-509`). After `NeedMfa`, the slot keeps `Some((owner, url, Some(flow)))` until a code arrives. Nothing ever clears it:
- the UI never sends `ClientMsg::HaLoginCancel` (no call site in `crates/ui/src`);
- the NeedMfa form has no cancel or back button (`crates/ui/src/panels/settings.rs:519-534`);
- a closed session does not release the slot;
- there is no timeout.

So if an admin starts a login on the phone, gets the MFA prompt and closes the tab, every later login from any device answers `ha-login-failed-busy` until the hub restarts. A reloaded page cannot recover either, because the NeedMfa state lives only in the old session's `AppState`.

Related:
- `login_mfa` and `HaLoginCancel` do not check that the sender is the login's owner (`io_thread.rs:511`, `:1195`).
- A cancel during an in-flight request followed by a new login can attribute the old result to the new login.
- A wrong MFA code ends the whole flow (`ha_auth::step` returns `Err` on `InvalidCode`), although HA keeps the flow open for another try.

Fix:
- add a cancel button that sends `HaLoginCancel`;
- release the slot when its session closes and after a timeout (for example 5 min);
- accept `HaLoginMfa` and `HaLoginCancel` only from the owner;
- tag each worker result with a login sequence number and drop stale ones;
- keep the flow on `InvalidCode` and show the error.

### I3 – An imported bundle is partly overwritten by the running core host before the restart

After a successful `apply`, `import_bundle` (`crates/app/src/io_thread.rs:714-770`) tells the user to restart. Until then, the I/O thread still holds the old `hub.toml` (`self.settings.hub`) and the old login (`self.refresh`):
- any admin settings change, a dashboards save, a token save or a login rewrites the whole `hub.toml` from memory (`io_thread.rs:441`, `:629`, `:1128`), which throws away the imported hub settings;
- with a login in use, the next token refresh (at most about 28 min later) calls `save_ha_login`, which writes the old access and refresh tokens over the imported `credentials.toml` (`io_thread.rs:540-552`).

Credentials imported with the "include credentials" box ticked silently revert if the user does not restart soon.

Fix: after `apply`, reload `hub.toml` and the credentials into the I/O thread, including `restart_ha` with the new token. If that is too much for V1, block further hub writes and stop the refresh until the restart, and say so in the result.

### I4 – Export with credentials loses the secrets when the keyring is in use

With `[device] keyring = true` on macOS, `credentials.toml` holds only `store = "keyring"` (`crates/app/src/credentials.rs`, `save_ha_to`). `bundle::export` copies the file as it is (`crates/app/src/bundle.rs:130-132`), so a bundle with credentials carries the marker but no secret. Importing it on another machine leads to `load_credentials` → "the HA token is in the system keyring, which is unavailable", or reads a different keychain. The export UI still says credentials are included.

Fix: when the box is ticked, write a self-contained `credentials.toml` into the bundle (with the secrets read from the keyring and without the `store` marker), and test it with the `MemoryStore` double.

### I5 – Server-side texts reach the UI untranslated (P6.4.1 acceptance)

The step plan requires every `Result<_, String>` that reaches the UI to carry a stable key and arguments. Bundle notes and errors are English sentences built on the core host, for example:
- "credentials dropped: this connection is not secure";
- "restart floorlight to use the imported settings";
- `BundleError`'s `Display`;
- "house imported to /abs/path".

They are shown verbatim (`crates/ui/src/panels/settings.rs:694-702`). `ThemeImported.error` is the same (`crates/ui/src/app/state.rs:1009-1014`). A failed restore is only logged (`io_thread.rs:633-650`): the UI gets the unchanged list and no error. The grep lint cannot catch runtime strings, so a German UI shows English here, and the notes expose absolute server paths to the web client.

Fix: send codes plus arguments (for example `bundle-house-imported { $name }`), render them with `t_args`, keep the paths in `tracing`, and answer a refused restore with a code.

### I6 – The revoked refresh token does not follow the plan's UX (review focus 4)

The plan (Task 6.2.1, D7) says "revoked → `ConnectionState::AuthFailed`, banner `conn-auth-expired`, the UI opens the login form". The code only broadcasts `HaLoginState::Failed { code: "expired" }` (`io_thread.rs:562-571`). That message is shown only inside the settings HA tab. It is not stored for sessions that connect later, and there is no banner. The user learns about it only when HA's socket reconnects with the expired access token and then fails with a generic auth error. The test (`crates/app/tests/hub_credentials.rs:241`) asserts only the broadcast.

Fix: set the core's connection state to `AuthFailed`, or keep a sticky "login expired" state in the core that goes into the resync, so the existing banner path shows it on every client. Then extend the test to cover the banner.

### I7 – Plan items marked ☑ but not built, with no recorded ruling

- **P6.1.1:** the active house picker (`HubSettings.house` and `houses`) does not exist (`crates/protocol/src/msg.rs:103-122`).
- **P6.6.2:** `ListAction::Assign` (assign an entity from the device list in the editor) is missing, and the picker was not merged into the list widget (`crates/ui/src/lists.rs:14-18`). The plan's "one code path" therefore does not hold.
- **P6.3.2:** the plan's `--bench idle --kiosk` numbers are missing.
- **Global constraint:** `alloc_orbit` was never extended with the kiosk machine active (`crates/app/tests/alloc_orbit.rs` is unchanged in this phase).
- **P6.6.1:** `buttons_meet_touch_size` (every interactive rect ≥ 44 × 44 at 800×480) became `chrome_buttons_are_tall_enough`, which checks chrome only at ≥ 32 px (`crates/ui/tests/style.rs:48-63`). That is a looser acceptance check, and no ruling records it.

Either build them or record a ruling in the plan or PR and flip the README boxes back to ☐ where the work is not done.

## Minor

- **M1** Test gaps against the step plan's named tests:
  - no oversized-entry or "300 MB bundle" test (review focus 3; `crates/app/tests/bundle.rs` covers not-a-zip, no manifest and zip slip only);
  - no hub test for `/pair?code=` prefill or injection (`pair_page_prefills_six_digit_code`, `pair_page_ignores_bad_code`); the code at `crates/hub/src/server/http.rs:335` is correct by inspection;
  - no `deadlines_are_exact` or `no_deadline_when_disabled`;
  - no `toggle_moves_secrets`;
  - no `language_override_beats_locale`;
  - no `pin_pad_uses_the_number_layout`.
- **M2** `host.local_day_ms()` runs on every pointer, key and timer call, even on non-kiosk devices (`crates/ui/src/app/shell.rs:1334`, `:1905`, `:2020`). The native host takes a mutex there and, once an hour, spawns `date +%z` synchronously on the UI thread inside an input handler (`crates/app/src/local_time.rs:37-48`). Call it only when `ui.kiosk` is set, and refresh the offset from the I/O thread or a timer.
- **M3** The software dim layer uses `egui::Id::unique("kiosk-dim")` (`crates/ui/src/app/shell.rs:2817`), which is a new area id for every frame drawn while the screen is dimmed (live updates do draw while dimmed). Unless egui garbage-collects area state, this grows egui memory, which ADR 0036 forbids. Use a fixed `Id::new`.
- **M4** A token refresh that fails because HA is unreachable retries every 30 s (`REFRESH_RETRY_MS`, `io_thread.rs:575`), not "at the WS backoff schedule" as the plan says. That is harmless, but it is a deviation.
- **M5** `restart_args` drops `--role` and `--connect`. A user who started with `--role client --connect X` and changed only the stored hub (not the stored role) restarts as standalone (`crates/app/src/restart.rs:6-21`, `args.rs` `apply_startup`). Offer the restart only when a stored role exists, or keep the CLI role when none is stored.
- **M6** The theme files in a bundle are checked only as TOML, not with `themes::parse_theme`, and their names are not checked against built-ins (`crates/app/src/bundle.rs:336-341`, `:354-362`). The in-app import refuses both.
- **M7** D8 deviations (keyring is macOS only; the hub device token stays in the file) are recorded in addendum 16 and PR #47 as an owner question. The step away from `keyring` 4 contradicts SPEC §14. Under CLAUDE.md's gate, the owner's answer should end up in a superseding ADR or SPEC change, not only an addendum.
- **M8** `crates/protocol/src/msg.rs:128`: the doc comment "A paired device as admins see it" now sits above `HaLoginState`, and `DeviceInfo` lost its doc comment.
- **M9** The web file picker leaks one `Closure` per pick (`on_change.forget()`, `crates/web/src/host.rs:556`). This is small, but `Closure::once_into_js` avoids it.

## Fix status

Fixed on `wp/6.R-review-fixes` (2026-11-30), each with a test written first.

| Finding | Status | Commit / note |
|---|---|---|
| C1 | fixed | `ccf03d5`: `input::kiosk_gate` runs before egui in the native host; tests drive the real routing (`tests/kiosk.rs`, `routed`) |
| I1 | fixed | `bb33a34`: `ImportBundle` may use 16 MiB; `MAX_UPLOAD_BYTES`; clients refuse larger files with a message |
| I2 | fixed | `90a84b4`: owner-only slot, freed on session close and after 5 min, sequence numbers, wrong code retries, Cancel button |
| I3 | fixed | `bb33a34`: `reload_after_bundle` reloads `hub.toml` and credentials and reconnects HA |
| I4 | fixed | `bb33a34`: `credentials::portable_credentials` inlines keyring secrets in the export |
| I5 | fixed | `bb33a34`: `Notice { key, args }`, `ServerMsg::RestoreFailed`; rendered with Fluent |
| I6 | fixed | this round: a revoked login sets `ConnectionState::AuthFailed` (banner on every client, also later ones) |
| I7 | ruled | kiosk allocation test added; house picker → P7.6.3, list assign → P7.6.4, kiosk idle CPU → WP7.9; touch size: owner keeps 32 px until the redesign (plan "Rulings after the phase 6 review") |
| M1 | partly | pair page prefill test added; kiosk deadlines are covered by `kiosk::tests`; the other named tests stay open |
| M2 | fixed | `ccf03d5`: the local time is read only on kiosks |
| M3 | disputed | `egui::Id::unique(str)` is a deterministic hash in egui 0.37 (`Id::new` is its deprecated alias), so the id is the same every frame |
| M4 | open | harmless; the 30 s retry stays |
| M5 | fixed | `restart_args` keeps `--role`/`--connect` when no role is stored |
| M6 | fixed | bundle themes go through `themes::check_theme` before any write |
| M7 | decided | owner accepted (2026-11-30): ADR 0039 supersedes the keyring clauses of SPEC §12/§14 |
| M8 | fixed | doc comments of `HaLoginState` and `DeviceInfo` |
| M9 | fixed | `bb33a34`: the picker closure is handed to JS (`into_js_value`) |
