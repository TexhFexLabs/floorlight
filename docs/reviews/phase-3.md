# Phase 3 review

- Date: 2026-11-29
- Reviewer: an independent agent (MASTER-PROMPT mode B), with a fresh context and read-only access
- Scope: all of phase 3 as it exists on `wp/3.3-web` (main with #23, #24, #25, #26 merged, plus the open #27), checked against SPEC, the ADRs (0004, 0005, 0006, 0009, 0010, 0026, 0031 addenda 9–12, 0033, 0037), `phase-3-hub-web.md`, the step plan with its fixed values and its five "Review focus" scenarios, and the deviations listed in the #27 description
- Fixes: see the "Fix status" tables at the end

## Summary

The phase is in good shape. The sans-io split holds: `Fanout`, `Pairing`, `roles` and the stores are sans-io and well tested, and the wasm crates stay clean. The axum glue never touches `Core`, so there are no locks. Four of the five review-focus scenarios are implemented as planned and have tests: the Origin check, `CommandId` remapping, the proxy-header guard, and single-use codes with revocation. The fifth, the stalled client, is only partly met (I6). Cookie flags, 0600 secret files, constant-time hash checks, the constant-only pairing page and table-only asset lookup are correct. Both size budgets are met by a wide margin.

The main problems are at the edges between components, not inside them:
- One admin setting sends the stored HA token to any URL (I1).
- House revisions are not unique across hub restarts (I2).
- A lost save leaves the editor unable to save again (I3).
- The close-time save can be lost (I4).
- The resync after a stall forgets the house (I5).
- The browser cannot tell that the hub is gone (I6).
- The phone frame-time overlay measures CPU time, not frame time, so it cannot judge the 33 ms budget (I7).

No Critical findings.

## Commands run by the reviewer

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | clean |
| `cargo test --workspace --all-targets` | 639 passed, 0 failed, 3 ignored (hub `server` tests included through feature unification) |
| `cargo check --target wasm32-unknown-unknown` -p protocol, core, ha, house, render, ui, sources, web | passes |
| `cargo check --target wasm32-unknown-unknown -p floorlight-ui --features winit` | passes |
| `cargo deny check` | advisories, bans, licenses, sources ok (warnings: 19 duplicate versions, one `license-not-encountered`) |
| `cargo xtask web-build` (wasm-bindgen 0.2.130, wasm-opt) | ok: first load 2.48 MiB gzip (2 601 824 B), 7.38 MiB raw |
| `cargo xtask web-size-check` | ok: 2.48 MiB ≤ 5 MiB |
| `alloc_orbit` (part of the test run) | passes (`steady_orbit_render_path_zero_alloc`) |
| static scan of the wasm crates for `std::fs`, `tokio`, `Instant`, `SystemTime`, `Mutex` | only inside `#[cfg(test)]` in `core::transport` |

Not run: the 40 MiB release-binary check (a full release build; #27 reports 23.0 MiB on macOS arm64, and CI job `web` checks it), GPU benches, the `toggle --remote` bench, and anything that needs the network or hardware. At review time CI on #27 was still pending for `test`, `web`, `bench`, `aarch64` and `zimaboard`.

## Findings

### Critical

None.

### Important

| ID | Finding | Where | Fix and test |
|---|---|---|---|
| I1 | **The HA token can be sent to any URL with `SetHubSettings`.** `HubConfig::apply` accepts a new `ha_url` (`ws://` allowed). `hub_settings` then calls `restart_ha(url)`, which builds a new `HaClient` with the **stored** token, so the hub sends its long-lived HA token to that host in the auth message. The credential guard (`credentials_allowed`) is checked only for `SetHaCredentials`, not here. So an admin session over plain LAN HTTP can do this, including one whose cookie was sniffed from plain HTTP (the guide says plain HTTP leaks the cookie): it sets `ha_url = ws://attacker/api/websocket` and gets a token that controls all of HA. This breaks the global constraint "the HA token never leaves the core host" and gets around the plain-HTTP guard of P3.1.6. | `crates/app/src/io_thread.rs:489-526` (`hub_settings`, `restart_ha` at 523), `crates/app/src/config.rs:159-173` | Let only `SetHaCredentials` (URL and token together, guarded by transport) change the URL. `SetHubSettings` either refuses a changed `ha_url` or clears the stored token so that it is not reused. Test in `app/tests/hub_settings.rs`: an admin over plain non-local HTTP sends `SetHubSettings` with a second mock-HA URL. That mock HA must never receive an `auth` message, and the reply says why. |
| I2 | **House revisions are not unique across hub restarts.** `HouseHost` starts at `rev: 1` on every start. `Replica::apply(House)` stores a document only if `rev` differs, and `adopt_house` reloads only if `rev != scene.rev`. A client at rev 1 that reconnects after a restart gets `House { rev: 1, doc: <new> }` and keeps its old house. This happens to an open browser tab or a native client, for example after the documented `floorlight import` with the hub stopped, or after any change to the file. Its next save with `base_revision: 1` passes the hub's check and **overwrites** the new file. The plan assumed every client reloads after a restart ("Welcome.house_rev changes"). That is true only if the client was past rev 1. | `crates/app/src/house_host.rs:36`, `crates/core/src/replica.rs:92`, `crates/ui/src/app/shell.rs:1052` | Make the revision unique per hub run, for example by starting at `unix_ms` or putting a random 32-bit epoch in the high half. Another option is to compare the document, or a hash of it, as well as the number. Tests: `HouseHost::open` twice on the same file gives different revisions. In `hub_house.rs`, a client paired before a restart (with the file replaced while the hub was down) gets the new document after reconnecting, and its save with the old base answers `Conflict`. |
| I3 | **A lost save blocks every later save.** `Replica::save_house` sets `saving`, and only a matching `SaveResult` clears it. `Shell::save_house` queues each further save while `is_saving()`. A `SaveHouse` or its `SaveResult` is lost in four ways, and nothing clears `saving` afterwards (not a reconnect, not `Welcome`, not a `ConnectionState` change):<br>(a) the web link drops UI messages while the socket is closed (`HubBridge::outgoing` → `None`);<br>(b) the native client drops them in `drain_offline`;<br>(c) the session closes while a save is in flight;<br>(d) the fan-out drops the `SaveResult` on a full or desynced queue (I5).<br>From then on the editor can never save, and the save on window close (`close_requested`) is only queued, never sent, so the edits are lost. This contradicts "edits are never lost" (phase 2 I2). | `crates/core/src/replica.rs:101,244`, `crates/ui/src/app/shell.rs:922-941`, `crates/web/src/bridge.rs:68-70`, `crates/web/src/transport.rs:60-69`, `crates/app/src/hub_client.rs:325-337` | On a `ConnectionState` other than `Connected`, or on `Welcome`, the replica gives up the save in flight and the shell sends it again (or keeps the editor dirty and asks to save again). The bridges answer a `SaveHouse` they drop with `SaveResult { Failed { "disconnected" } }`, as `drain_offline` already does for commands. Tests: a `ui::app` test that drops the link while a save is in flight, reconnects, and asserts that the next save is sent; a `bridge` test where `SaveHouse` while closed yields a local `Failed`. |
| I4 | **The I/O loop can stop without draining the UI lane** (uncertain how often; the code path is verified). On window close the shell sends `SaveHouse` and the host then drops `IoThread`, which calls `request_stop`. The loop checks `stopping()` at the top of each turn and breaks without `drain_ui`. In `open_socket`, the stop notification returns at once. If the stop arrives while the loop is in `flush` or reconnecting to HA (common while HA is down), the last save never reaches `HouseHost`. Before D2 the UI saved synchronously, so this is a regression introduced by moving the house into the core host. | `crates/app/src/io_thread.rs:334-337, 366-371, 380-384` | Before breaking on stop, drain the local lane once (`drain_ui` plus `flush` without network sends). Test: `IoThread` with an HA URL that never answers (a listener that accepts and stays silent), send `SaveHouse` and call `shutdown()` at once; the file holds the document. |
| I5 | **The resync after a stall forgets the house and the replies.** While a session is desynced, `Session::push` throws away every message that does not fit, not only the ones a snapshot covers: `House`, `HouseRevision`, `SaveResult`, `CommandResult`, `Devices`, and so on. `try_resync` then sends only `ConnectionState` and `Snapshot`. The plan says `Snapshot` + `Welcome`, and even that would miss the house. A phone tab that was in the background while someone saved comes back with live entities but the old house, and keeps it until it reconnects (its next save then conflicts). A lost `SaveResult` leads to I3. `full_queue_resyncs` checks only the snapshot. | `crates/hub/src/fanout.rs:161-203`, `crates/hub/tests/fanout.rs:321` | In `try_resync`, also send `Welcome` and, if the house revision changed while desynced (or always; it is one message), the current `House`. Keep the last `SaveResult` per session in a one-message slot that is delivered on resync. Test in `fanout.rs`: fill a remote queue, call `house_saved` from another session, drain, `resync`, and assert that the stalled session receives `House { rev: 2 }`. |
| I6 | **The browser cannot notice a dead hub, and the hub does not close silent sessions** (review focus 4, P3.3.2 "the reconnect policy is the same as native"). The native client pings every 5 s and gives up after 15 s (#26). The browser cannot send WebSocket pings, and neither the hub nor the web link has a heartbeat. With a pulled hub cable the web UI shows live controls until the browser's TCP gives up, which can take minutes or never happen, so there is no banner and no greyed-out states (ADR 0010). On the hub side, `WRITE_TIMEOUT` bounds only a single `sink.send`. A dead client whose kernel buffer still takes data, or a quiet house with nothing to write, is never closed. The step plan's "after 30 s without a read it is closed" is not implemented, and no server-level test covers a stalled socket (only the sans-io queue test). | `crates/hub/src/server/mod.rs:348-388`, `crates/web/src/transport.rs`, `crates/web/src/bridge.rs` | Hub: send a WebSocket Ping to every remote session every 10 s, and close the session when no frame (Pong included) has arrived for 30 s. Make the timings configurable for tests. Web: add a new `ServerMsg` variant (allowed by D4) as an application heartbeat, sent every 10 s, and let `HubBridge` report `Reconnecting` and reopen after 25 s without any frame. Tests: an `app/tests/hub_ws.rs` client that stops reading is closed after the (shortened) timeout while another client keeps getting deltas; a `bridge` test where silence past the limit gives `Reconnecting`. |
| I7 | **The phone overlay measures CPU time, not frame time** (P3.3.4 budget instrument). `WebApp::redraw` records `perf_now()` around `Shell::redraw`. In browsers, `getCurrentTexture`/`submit` (WebGPU) and GL calls (WebGL2) do not wait for the GPU, so a GPU-bound phone frame does not show in this number. The owner's "orbit p95 ≤ 33 ms" screenshot can pass while the real frame rate is lower. Natively the same span is closer to the truth because a Fifo present blocks. Per CLAUDE.md, a budget must be measured, not inferred. | `crates/web/src/host.rs:308-313` | While animating, record the interval between consecutive presented frames (rAF to rAF, that is `now_ms` deltas between `redraw` calls that drew), and show it as the p95 (CPU time can stay as a second line). Unit test on the pure part: a `FrameClock` that is fed timestamps reports intervals and ignores the first frame after idle. Tell the owner about the change before the P3.3.4 run. |

### Minor

| ID | Finding | Fix and test |
|---|---|---|
| M1 | HA network I/O runs inline on the I/O loop. `open_socket().await` can block for up to `CONNECT_TIMEOUT` (10 s) toward an unreachable HA, and `tokio_transport::send(...).await` in `flush` has no bound. Meanwhile every `HubEvent` waits: pairing, the WebSocket `Auth` before an upgrade, every session's commands, and the local UI. The pattern dates from phase 1, but the hub makes it visible (`io_thread.rs:380-397, 667-675`). | Run the connect as a spawned task whose result comes back through the `select!`, and bound each send (for example 5 s, then treat it as closed). Test: while the HA mock accepts TCP and stays silent, a hub client still pairs and gets `Welcome` within 1 s. |
| M2 | The native and web bridges throw away hub messages when the UI queue is full (`hub_client.rs:316-321`, `web/src/transport.rs:34-38`). The replica then stays wrong until the next reconnect. The hub's own local lane resyncs instead. | On `SendError::Full`, close the socket on purpose, so that the reconnect brings a fresh `Snapshot` and `House`. Test with a capacity-2 pair. |
| M3 | Web client: a refused upgrade (401 after a revoke or an expired cookie) looks like any close, so the tab shows "Reconnecting" forever and never goes back to `/pair`. A `Hello { error }` (major mismatch) is retried as well. Native treats both as final (`web/src/transport.rs:114-118`). | After a close that came before any frame, call a small `GET /auth` (204 or 401) with `fetch`; on 401 go to `/pair`. Treat `Hello { error }` as final. Test the decision in `HubBridge`. |
| M4 | The hub setting `web` is stored and shown but nothing reads it. With `web = false` the hub still serves the client and still accepts browser pairing (`config.rs:51,151,171`). | Reject form pairing and assets when the setting is off (or remove it until it does something). Test: `web = false` → `GET /` and the `POST /pair` form answer 404. |
| M5 | `floorlight hub pair` prints the fingerprint of `hub/cert.pem` (`hub_cli.rs:74`, `stored_fingerprint`). With `tls_cert`/`tls_key` set, that is not the certificate the hub serves, so the line the user is told to compare (ADR 0037) is wrong or missing. | Return the served fingerprint from `POST /local/code` (the `Registry` knows it) and print that. Test with `user_cert_files_are_used`. |
| M6 | After the hub certificate changes (re-generated, or user files renewed, for example Let's Encrypt every 60–90 days), a paired native client fails the pin and retries forever as "cannot reach the hub" (`hub_client.rs:370-372`). ADR 0037 says that means re-pairing, but the user is never told. | Map a pin failure (`InvalidCertificate`) to a final error with the message "the hub's certificate changed; pair again", like `Refused`. Test with `wrong_fingerprint_refuses_to_connect`. |
| M7 | Revocation races and id reuse. `HubEvent::Open` does not check the device again (`io_thread.rs:408-427`), so a revoke between `Auth` and `Open` leaves that session open. `DeviceStore::add` uses `max(id) + 1` (`store.rs:156`), so revoking the newest device lets the next pairing get the same `DeviceId`. | Check `store` again in `Open` (refuse if the device is gone). Keep a `next_id` in `devices.toml`. Tests: revoke, then pair, gives a new id; an `Open` for a revoked device closes at once. |
| M8 | The `POST /pair` form has no Origin check. Any website the owner visits can post codes from the owner's browser. Since the lock is global, it can keep pairing locked indefinitely (5 posts a minute). | Refuse form posts whose `Origin` is present and not the same origin (reuse `same_origin`). Test: `Origin: http://evil.example` → 403, and the failure counter is not touched. |
| M9 | `Registry::authenticate` rewrites and fsyncs `devices.toml` on every WebSocket connect **and** every `GET /`, on the I/O loop (`registry.rs:72-79`). That wears an SD card and stalls the loop on slow storage. | Write `last_seen_ms` at most once per device per 10 minutes, or on a timer. Test: two authentications within a minute write once. |
| M10 | `fp_proof` is optional on the native (postcard) path (`pairing.rs:265-270`). An active man in the middle simply removes it, so ADR 0037's "refuses an active attacker who did not also show the user a matching fingerprint" holds only if the user compares. | Require `fp_proof` for postcard `PairRequest`s; only the browser form goes without it. Fix the ADR 0037 rationale sentence. Test: a postcard request without a proof → `FingerprintMismatch`. |
| M11 | The `toggle --remote` budget ("≤ standalone + 5 ms p95") is met by construction. `input_to_present` is the optimistic local redraw, so the hub and the LAN are not on the measured path (#26: 0.88 ms vs 0.88 ms). The owner question from #26 (measure the confirmation round trip) is still open. | Ask the owner for an answer. If yes, add a report-only `tap_to_confirmed_p95_ms` (planned for P4.1.2) and state in `budgets.toml` what the current metric covers. |
| M12 | Service worker: the cache `floorlight-v1` keeps every hashed wasm forever (about 7.4 MiB raw per release) and is never pruned. `index.html` is never cached, so the "offline starts" in the comment do not happen (`crates/hub/web/sw.js:5,16-25`). | On `activate`, delete entries whose names are not referenced by the current `index.html` (or name the cache after the build hash and delete the other caches). Fix the comment. |

### Nit

| ID | Finding |
|---|---|
| N1 | `docs/guide/remote-access.md`: with a proxy on another machine the WebSocket is **refused** (403: the `https` Origin does not match the `http` scheme the hub sees), not just "insecure and remote". Say so, because otherwise it looks like a bug. Tailscale's `Host` and `X-Forwarded-*` behaviour is marked "not verified", which is right. |
| N2 | `build.rs` only warns when `dist/` is missing (a sound #27 deviation for `--all-features`). The release workflow (P6) must set `FLOORLIGHT_REQUIRE_WEB=1` as CI job `web` does; note it in the plan so that it is not forgotten. |
| N3 | Cookies are not scoped to a port: `fl_token` is also sent to every other service on the hub's host name (for example HA on `:8123` on the same box). Mention it in the guide. |
| N4 | `floorlight import` refuses only while a **hub** holds `hub/lock`. A running `standalone` also owns the house now (D2) and overwrites an import on its next save. |
| N5 | `form_decode` accepts `%+1`-style escapes (`u8::from_str_radix` takes a sign). This is harmless, but `%XX` should require two hex digits. |

## Deviations in #27 (judged)

| Deviation | Verdict |
|---|---|
| `Host` trait without `send`; `pick_import`/`take_import`; PIN as `has_pin`/`check_pin`/`set_pin` with `touch_lock` in `ui` | Sound: no fork of the shell, and the clock is injected. |
| `[profile.web]` (opt-level z, full LTO) instead of a per-crate override | Sound; first load 2.48 MiB. |
| `build.rs` warns instead of failing without `dist/`; `FLOORLIGHT_REQUIRE_WEB=1` in release builds | Sound, see N2. |
| Cookie `Max-Age` 400 days | Acceptable: revocation ends it at once. Over plain HTTP it is a long-lived bearer secret in clear text; the guide says so. This raises the stakes of I1. |
| `?demo` scripted core; `cargo xtask mock-ha` | Sound (dev tools, no hub contact). |

## Checked and OK (reviewer)

- **Review focus 1:** `Origin` must equal `http(s)://<Host>` with the scheme from the transport, and no `Origin` requires a bearer token (`server/mod.rs:215-271`); the tests are in `web_auth.rs`.
- **Review focus 2:** a global id per command and per entity-list request, mapped back to the sender (`results_go_to_their_sender`, `entity_list_requests_are_remapped_too`). `Core::on_client` never emits a `CommandResult` synchronously, so no global id leaks.
- **Review focus 3:** `Transport::of` covers the full table, including v4-mapped loopback (`hub/tests/credentials.rs::guard`, `app/tests/hub_credentials.rs`).
- **Review focus 5:** codes work once, expired and mismatched codes count as wrong, there is a global lock after 5 failures, and a revoke closes the device's sessions (`pairing.rs` and `hub_auth.rs` tests). Remaining gaps: M7.
- Constant-time comparison of token hashes and of the CLI secret. `/local/code` needs both loopback and the secret, and a cross-site page cannot set the custom header.
- Secrets: `devices.toml`, `key.pem`, `cli.secret` and the client's `credentials.toml` are written 0600 (`create_new` plus rename) and refused if looser. No `ServerMsg` carries the HA token (`settings_never_carry_the_token`), except for the redirect in I1.
- Pairing page: only fixed error strings are inserted, nothing from the request. Assets come from an exact-match table lookup, so there is no path traversal (`/../index.html` → 404, tested).
- Frame limits (1 MiB, 16 MiB only for `SaveHouse`), garbage frames and non-binary frames close only that session. The listener handshakes in a task per connection, with a 10 s timeout.
- TLS: `PinnedVerifier` checks the end-entity hash and the handshake signatures. The probe connection refuses every certificate and carries no data.
- wasm rule, the `ui::app` move (D7) with `shell_runs_without_a_window`, and `alloc_orbit` after the move.
- First load 2.48 MiB gzip ≤ 5 MiB (measured here); binary 23.0 MiB ≤ 40 MiB (from #27, not re-measured).

## Fix status (wp/3.R-review-fixes)

| Finding | Status | Commit |
|---|---|---|
| I1 | fixed: the HA URL changes only with `SetHaCredentials` (new token, transport guard) | `fix(app): change the HA URL only together with the token` |
| I2 | fixed: a run's first revision is the wall clock in ms, above every earlier run | `fix(app): never reuse a house revision after a hub restart` |
| I3 | fixed: `Welcome` fails a save in flight; both links answer a save dropped offline with `Failed` | `fix(core): give up a save whose session was lost` |
| I4 | fixed: the I/O loop drains the UI lane after a stop | `fix(app): handle the UI's last messages before the I/O loop stops` |
| I5 | fixed: the newest dropped `House` and `SaveResult` are sent after the resync snapshot | `fix(hub): resend the house and the save result after a resync` |
| I6 | fixed: hub ping + `Heartbeat` every 10 s, sessions closed after 30 s of silence; the browser reconnects after 25 s of silence | `fix(hub): ping sessions and close silent ones; …` |
| I7 | fixed: the overlay records the interval between presented frames | `fix(web): show the time between frames in the stats overlay` |


## Fix status (wp/3.R2-review-minor)

| Finding | Status | Commit |
|---|---|---|
| M1 | fixed: the HA connect runs as a spawned task whose result comes back through the `select!`; each send to HA is bounded by 5 s. Test `ha_stall.rs`: pairing, `Welcome` and a fresh pairing within 1 s while HA never completes the handshake | `fix(app): connect to Home Assistant in a task and bound each send` |
| M2 | fixed: on a full UI queue the native and the browser link drop the session, so the reconnect resyncs. Tests: `client_role.rs` (capacity-4 pair, a second `Welcome`), `bridge.rs` (capacity-2 pair) | `fix(app): reconnect when the UI queue overflows instead of dropping hub messages` |
| M3 | fixed: after an attempt that ended before any frame the browser asks the new `GET /auth` and goes to `/pair` on 401 (a network error keeps retrying); `Hello { error }` is final (`AfterClose::Stop`). Tests in `bridge.rs` and `web_auth.rs` | `fix(hub): refuse pairing forms from foreign origins; add GET /auth`, `fix(web): send an unpaired browser to /pair and stop on a version mismatch` |
| M4 | fixed: a `WebSwitch` shared by the I/O loop and the server; `web = false` → `/`, assets, `/auth`, `/pair` and the form answer 404, native pairing works. Test `hub_settings.rs` | `fix(hub): honour the web setting: no browser client or form pairing when off` |
| M5 | fixed: `POST /local/code` answers the served fingerprint as a third field, `floorlight hub pair` prints it (falls back to `hub/cert.pem`). Tests: `tls.rs::user_cert_files_are_used`, `hub_cli` unit test | `fix(hub): print the fingerprint of the certificate the hub serves` |
| M6 | fixed: a pin mismatch is final, reported as the new `ConnectionState::CertificateChanged` (additive, plan D4) with a "pair again" banner. Test `client_role.rs::a_changed_hub_certificate_stops_retrying` | `fix(app): treat a changed hub certificate as final and say to pair again` |
| M7 | fixed: `devices.toml` keeps `next_id`; `HubEvent::Open` checks the device again. Test `pairing.rs::device_ids_are_never_reused` (the `Open` race has no end-to-end test: the window between `Auth` and `Open` cannot be hit from outside) | `fix(hub): never reuse a device id; refuse a session revoked before it opens` |
| M8 | fixed: a form whose `Origin` is present and not the hub's own is refused with 403 before the failure counter. Test `web_auth.rs::a_foreign_origin_cannot_post_the_pairing_form` | `fix(hub): refuse pairing forms from foreign origins; add GET /auth` |
| M9 | fixed: last-seen reaches the disk at most every 10 min per device. Test `pairing.rs::last_seen_is_written_at_most_every_ten_minutes` | `fix(hub): write a device's last-seen time at most every 10 minutes` |
| M10 | fixed: a native (postcard) request without a proof is a `FingerprintMismatch`; the ADR 0037 rationale is corrected (wording only; an active TLS-terminating attacker can recompute the proof, so only the user's comparison stops it). Test `pairing.rs::a_native_request_without_a_proof_is_refused` | `fix(hub): require the fingerprint proof on native pairing requests` |
| M11 | not in this branch: goes into the phase 4 plan (report-only `tap_to_confirmed_p95_ms`, P4.1.2) | – |
| M12 | fixed: `web-build` stamps the build hash into `sw.js`; one cache per build, older ones deleted on `activate`; `/` is cached for offline starts (never the redirect). Test `xtask::web::the_service_worker_cache_is_per_build` | `fix(hub): give the service worker one cache per build and keep the page` |
| N1 | fixed: the guide says the WebSocket is refused behind a proxy on another machine | `docs(guide): explain the refused socket behind a remote proxy and the port-wide cookie` |
| N2 | fixed: P6.5.3 and P7.7.1 say to set `FLOORLIGHT_REQUIRE_WEB=1` | same commit |
| N3 | fixed: the guide explains the port-wide cookie | same commit |
| N4 | fixed: every core host (`standalone` too) holds `hub/lock`. Test `import_cli.rs` (message) | `fix(app): hold the core lock in standalone too, so import cannot race it` |
| N5 | fixed: `%XX` needs two hex digits. Unit test in `server/http.rs` | `fix(hub): accept only two hex digits in a form escape` |
