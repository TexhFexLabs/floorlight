# Phase 3 – Hub and web: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. In this project the owner chose native execution (CLAUDE.md): one session implements every task itself; a fresh agent reviews the finished phase.

**Status:** approved by the owner on 2026-11-29 (Q1: option A).

**Goal:** one device acts as the hub. Native and browser clients pair with it and work exactly like standalone, with the same "next frame" behaviour.

**Architecture:**
- **One core loop for every role.** The I/O thread already runs `Core` + `HaClient` and serves one in-process `ServerEnd`. This phase turns its single UI lane into a set of **sessions**: the local UI (in-process, always `admin`) and any number of remote sessions (WebSocket). `floorlight-hub::Fanout` is the sans-io router between `Core` and the sessions: role checks, command-id remapping, broadcast vs. reply, bounded per-session queues with resync. `floorlight-hub::server` is the axum glue (feature `server`, native only). `standalone` is `hub+app` with the listener off (ADR 0004), so all roles share this path.
- **The core host owns the house.** The I/O thread loads, saves and backs up house files for every role. The UI receives the document through the protocol (`ServerMsg::House`) and saves through `ClientMsg::SaveHouse` with its base revision. The UI only reads the `Replica` (CLAUDE.md), so the replica now also holds the current house document.
- **Transport security.** One TCP port (7420) serves TLS and plain HTTP: the listener peeks the first byte (`0x16` = TLS handshake). TLS uses the hub's self-signed certificate (`rcgen`) or user-supplied certificate and key files. Native clients always use TLS and pin the certificate's SHA-256 fingerprint at pairing. Browsers use whatever they reach (HTTPS through a proxy or Tailscale, or plain HTTP with the WebGL2 fallback).
- **The web client reuses the native shell.** `AppState` and the platform-neutral parts of `shell.rs` move from `floorlight-app` into `floorlight-ui::app` (wasm-clean; the winit event mapping behind a `winit` feature). `floorlight-app` and `floorlight-web` become thin hosts: window and surface, transport, file access, clock.

**Tech stack:** as phase 2. New in this phase (each with an ADR 0031 addendum in the PR that adds it):
- `axum` 0.8 (SPEC §14)
- `tokio-rustls` as a direct dependency (already in the tree)
- `rcgen` (planned in ADR 0031)
- for the web: `wasm-bindgen`, `web-sys`, `js-sys`, `wasm-bindgen-futures`
- wgpu features `webgpu` and `webgl`, for the wasm target only

Compression uses `flate2` (gzip), which is already in the tree through `zip`. No brotli crate is added.

**Spec:** [`docs/SPEC.md`](../../SPEC.md) (§3, §4 phase 3, §8.2, §8.3, §8.6, §10.2, §10.3, §12). To-dos and acceptance criteria: [`../phase-3-hub-web.md`](../phase-3-hub-web.md). ADRs 0004, 0005, 0006, 0009, 0010, 0026, 0031, 0033. Executors read all of them. Each task maps to one to-do ID.

## Global constraints

- Everything from the phase 1 and 2 constraints still holds:
  - the wasm rule
  - zero allocations per frame in the render path, core and replica
  - Pi limits, u16 indices, content textures ≤ 2048, window-sized targets ≤ 4096
  - render on demand, idle = 0 frames
  - the pre-commit trio and Conventional Commits
- `floorlight-hub` is native only. Its sans-io parts (`fanout`, `pairing`, `roles`) build without the `server` feature, so they are tested without sockets.
- `floorlight-ui` stays wasm32-clean after it takes `AppState` over. CI's wasm check gains `floorlight-web`.
- The HA token never leaves the core host. No `ServerMsg` carries it, not even to admins: settings return `has_token: bool`.
- Secrets on disk are `0600` and refused if looser, as `credentials.toml` already is. This covers `hub/devices.toml`, `hub/key.pem`, `hub/cli.secret`, and the client's `credentials.toml` with `hub_token` and `hub_fingerprint`.
- Fixed values:

  | Constant | Value | Where |
  |---|---|---|
  | `HUB_PORT` | 7420 (configurable) | `hub::server` |
  | pairing code | 6 digits, `CODE_TTL_MS` = 300 000, single use | `hub::pairing` |
  | `PAIR_MAX_FAILS` / `PAIR_LOCK_MS` | 5 / 60 000 (global, not per peer) | `hub::pairing` |
  | device token | 32 random bytes (`ring::rand`); only SHA-256 stored | `hub::pairing` |
  | `SESSION_QUEUE` | 256 messages per remote session | `hub::fanout` |
  | `MAX_FRAME_BYTES` | 1 MiB (16 MiB for `SaveHouse`) | `hub::server` |
  | LAN toggle latency | ≤ standalone + 5 ms p95 (bench `toggle --remote`) | P3.2.1 |
  | web first load | ≤ 5 MB compressed (CI gate) | P3.3.3 |
  | native binary with web assets | ≤ 40 MB (CI gate) | P3.3.3 |
  | phone orbit | p95 ≤ 33 ms over HTTPS (👤) | P3.3.4 |

- `PROTOCOL_VERSION` stays 1. No released peer exists yet (as in phase 2, D9).
  - The **layout of `Hello` is frozen**: variant index 0 in both enums, and its fields never change.
  - New information goes into new variants. This keeps every future major-mismatch answer decodable.

## Review focus

1. **Cross-site WebSocket hijacking.** A page on another origin opens `ws://hub:7420/ws` from the owner's browser. Expected: the upgrade is refused (403) unless `Origin` matches the `Host` the hub was reached at. Native clients send no `Origin` and authenticate with a bearer token. → test in Task 3.3.2.
2. **Two clients use the same `CommandId`.** Expected: each client gets only its own `CommandResult`; the other replica reverts nothing. → test in Task 3.1.1.
3. **A reverse proxy on the hub machine.** Every browser then reaches the hub from `127.0.0.1`. Expected:
   - the credential guard does not treat a request as local if it carries `X-Forwarded-For`;
   - it treats `X-Forwarded-Proto: https` from a loopback peer as secure;
   - plain proxied HTTP cannot submit HA credentials.

   → test in Task 3.1.6.
4. **A stalled client** (a phone tab in the background) whose socket stops reading. Expected:
   - the core loop and the other sessions never wait for it;
   - once its queue is full, it is marked desynced and gets a fresh `Snapshot` when it drains (as in phase 1 M1);
   - after 30 s without a read it is closed.

   → test in Task 3.1.1.
5. **A token is revoked, or two clients race with one code.** Expected:
   - a revoked device's open session is closed at once and cannot reconnect;
   - a code works exactly once, and the second pairing gets "invalid code";
   - an expired code counts as a wrong attempt.

   → tests in Task 3.1.2.

## Carry-over from the phase 2 review

None. All phase 2 findings are fixed (`docs/reviews/phase-2.md`).

---

## File map (new and changed)

| Path | What |
|---|---|
| `crates/protocol/src/msg.rs` | new variants (Task 3.1.1, 3.1.2, 3.1.4–3.1.6), `Role`, pairing request/response types |
| `crates/hub/src/{fanout.rs, roles.rs, pairing.rs, store.rs}` | sans-io router, role table, codes and tokens, `devices.toml` |
| `crates/hub/src/server/{mod.rs, listener.rs, tls.rs, http.rs, web_assets.rs}` | axum glue, TLS/plain sniffing listener, certificate, pairing and asset routes (feature `server`, `web-assets`) |
| `crates/app/src/{io_thread.rs, args.rs, main.rs, config.rs, hub_client.rs, pin.rs, house_host.rs}` | roles, sessions, house ownership, settings split, client role, pinned verifier |
| `crates/core/src/replica.rs` | `house()` and `role()` from the new messages |
| `crates/ui/src/app/{mod.rs, state.rs, shell.rs, input.rs}` | moved from `app` (`state.rs`, the platform-neutral half of `shell.rs`) |
| `crates/ui/src/panels/{devices.rs, pairing.rs, hub_settings.rs}` | devices list and revoke, pairing dialog, hub settings |
| `crates/web/src/{lib.rs, transport.rs, host.rs}` | wasm entry, web-sys WebSocket, winit web host |
| `crates/hub/web/{pair.html, manifest.webmanifest, sw.js, icons/}` | pairing page, PWA files |
| `crates/testkit/src/mock_hub_client.rs` | test client that speaks the protocol over WS/TLS |
| `xtask/src/web.rs` | `web-build`, gzip pre-compression, size gates |
| `docs/guide/remote-access.md`, `docs/perf/phase-3-web.md` | P3.3.5, P3.3.4 |
| `docs/decisions/0031-…md` | addenda 9–12 |

---

## WP3.1 Hub server · branch `wp/3.1-hub`

### Task 3.1.1: Hub server and protocol endpoint (P3.1.1)

**Files:**
- Create: `crates/hub/src/{fanout.rs, roles.rs}`, `crates/hub/src/server/{mod.rs, listener.rs}`, `crates/hub/tests/fanout.rs`, `crates/hub/tests/ws.rs`, `crates/testkit/src/mock_hub_client.rs`
- Modify: `crates/protocol/src/msg.rs`, `crates/hub/Cargo.toml`, `crates/app/src/{io_thread.rs, args.rs, main.rs}`, `Cargo.toml`, `docs/decisions/0031-…md` (addendum 9: `axum`)

**Interfaces:**
- Consumes: `Core::{on_client, on_ha, welcome, snapshot}`, `ServerEnd`, `ClientEnd`, `MockHa`.
- Produces:
  - `protocol::Role { Viewer, Controller, Admin }` (ordered: `Viewer < Controller < Admin`).
  - `ServerMsg::Welcome { role: Role, house_rev: u64 }`, sent after `Hello` and before `Snapshot`.
  - `floorlight_hub::fanout::{Fanout, SessionId(u32), Lane, Routed}`:
    ```rust
    impl Fanout {
        pub fn new() -> Self;
        pub fn open(&mut self, role: Role, lane: Lane) -> SessionId; // Lane::Local(ServerEnd) | Lane::Remote(bounded queue)
        pub fn close(&mut self, s: SessionId);
        /// One client message: role check, id remap, then Core. Returns upstream work for HA.
        pub fn on_client(&mut self, core: &mut Core, s: SessionId, msg: ClientMsg) -> Option<Upstream>;
        /// Core output → sessions: broadcast deltas/state, reply results to their sender.
        pub fn deliver(&mut self, core: &Core, msgs: &mut Vec<ServerMsg>);
        pub fn take_outgoing(&mut self, s: SessionId) -> Option<ServerMsg>; // remote lanes
    }
    ```
  - Id remap: the hub assigns a global `CommandId` per command and maps it back to `(SessionId, client CommandId)` on the result. `EntityList { req }` is remapped the same way.
  - `floorlight_hub::roles::allowed(role: Role, msg: &ClientMsg) -> bool`. Viewer: `Hello` only (it receives state). Controller: plus `Command`. Admin: everything (`SaveHouse`, `ListEntities`, settings, devices, credentials).
  - `floorlight_hub::server::{serve(cfg: ServerConfig, hub: HubHandle) -> impl Future, ServerConfig { port, tls: Option<..> }}`. `HubHandle` is the channel pair between the axum tasks and the I/O loop; the I/O loop stays the only owner of `Core` and `Fanout`, so there are no locks.
  - `args::Role { Standalone, Hub, HubApp }` with `--role hub|hub+app|standalone` and `--port <n>`.
  - `testkit::MockHubClient::{connect(url, token) -> Self, send(ClientMsg), recv() -> ServerMsg}`.

- [ ] **Step 1: ADR addendum 9.**
  - `axum` `=0.8.9`, `default-features = false`, features `http1`, `tokio`, `ws`.
  - Run `cargo tree -d -p floorlight-hub`. If `ws` pulls a second `tungstenite` major next to the workspace's 0.30, drop the `ws` feature and do the upgrade with `tokio-tungstenite` 0.30 on the hyper upgrade instead. Record which one was used.
- [ ] **Step 2: Failing tests.**
  - `protocol::msg::tests::hello_layout_is_frozen`: `encode(&ServerMsg::Hello { version: 1, error: None })` equals the golden bytes `[0, 1, 0]`; `ClientMsg::Hello { version: 1 }` equals `[0, 1]`.
  - `hub/tests/fanout.rs`:
    - `results_go_to_their_sender`: sessions A and B both send `CommandId(1)`. Each gets exactly one `CommandResult` with `CommandId(1)` and its own outcome (review focus 2).
    - `deltas_reach_every_session`.
    - `viewer_cannot_command`: no `Upstream`, the reply is `CommandResult { Err { code: "forbidden" } }`.
    - `local_lane_is_admin`.
    - `full_queue_resyncs`: 300 deltas into one remote session. It is marked desynced, others are unaffected, and after draining it receives a `Snapshot` (review focus 4).
    - `version_mismatch_closes`: `Hello { version: 2 }` gives `Hello { error: Some(..) }`, then the session closes.
  - `hub/tests/ws.rs` (feature `server`, plain WS, auth stubbed to `Controller` until Task 3.1.2):
    - `toggle_from_a_reaches_b_and_c`: three `MockHubClient`s plus `MockHa`. A toggles a light; B and C see the delta. Only A gets the result.
    - `oversized_frame_closes_session`: a 2 MiB frame closes that session; the others keep working.
    - `garbage_frame_closes_session`: undecodable bytes close the session without a panic.
- [ ] **Step 3: Run** `cargo test -p floorlight-protocol -p floorlight-hub --all-features`. Expected: FAIL (missing items).
- [ ] **Step 4: Implement.**
  - `Fanout` with per-session `VecDeque` capped at `SESSION_QUEUE`; on overflow set desynced, drop the queue, then enqueue `Snapshot` + `Welcome` when there is room. Steady-state delivery allocates nothing beyond the cloned messages: reuse buffers.
  - `server::listener`: an `axum::serve::Listener` over `TcpListener`. In this task it accepts plain TCP only; Task 3.1.3 adds the TLS sniff. Close idle remote sessions after 30 s without a successful write (review focus 4).
  - I/O thread: owns `Fanout`. The local UI is `Lane::Local`. With `--role hub|hub+app` it starts `server::serve` on the same `current_thread` runtime. `hub` has no window: `main.rs` runs the I/O loop on the main thread and blocks until Ctrl-C.
- [ ] **Step 5: Run** `cargo test --workspace --all-features` and the wasm check. Expected: PASS.
- [ ] **Step 6: Commit.** `feat(hub): add the protocol endpoint and the session fan-out`

### Task 3.1.2: Pairing, tokens and roles (P3.1.2)

**Files:**
- Create: `crates/hub/src/{pairing.rs, store.rs}`, `crates/hub/src/server/http.rs`, `crates/hub/tests/pairing.rs`, `crates/ui/src/panels/devices.rs`
- Modify: `crates/protocol/src/msg.rs`, `crates/hub/src/fanout.rs`, `crates/app/src/{args.rs, main.rs, io_thread.rs}`, `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Produces:
  - `protocol::{PairRequest { code: Box<str>, name: Box<str>, fp_proof: Option<[u8; 32]> }, PairResponse { token: Box<str>, role: Role, device: DeviceId }}`. These go over `POST /pair` (postcard body for native; the browser pairing page posts a form, Task 3.3.2).
  - `ClientMsg::{ListDevices, RevokeDevice { id: DeviceId }, IssueCode { role: Role }}` (admin); `ServerMsg::{Devices(Vec<DeviceInfo>), PairCode { code: Box<str>, role: Role, expires_ms: u64 }}`. `DeviceInfo { id, name, role, paired_ms, last_seen_ms }`.
  - `hub::pairing::Pairing`:
    ```rust
    pub fn issue(&mut self, role: Role, now_ms: u64) -> Code;               // 6 digits, single use
    pub fn redeem(&mut self, req: &PairRequest, cert_fp: &[u8; 32], now_ms: u64)
        -> Result<(Token, Role), PairError>;                                 // Wrong | Expired | Locked { until_ms } | FingerprintMismatch
    ```
  - `hub::store::DeviceStore { load(path) -> Result<Self>, save(&self, path), add(name, role, token_hash) -> DeviceId, revoke(id), check(token: &str) -> Option<(DeviceId, Role)> }`. It is stored as `hub/devices.toml` (0600, refused if looser). `check` compares hashes in constant time.
  - CLI `floorlight hub pair --role viewer|controller|admin`. It talks to the running hub at `POST /local/code` on `127.0.0.1`, authenticated with the content of `hub/cli.secret` (32 random bytes hex, 0600, written at hub start). So only the hub's OS user can mint codes. It prints the code and its expiry.
  - First start (no `devices.toml`): the hub issues one admin code and prints it to stdout and the log: `pairing code 123456 (admin, valid 5 min) · certificate AB12 CD34 EF56 7890`.
  - WS auth: `Authorization: Bearer <token>` (native) or the cookie `fl_token` (web, Task 3.3.2). An unknown or revoked token gets 401 before the upgrade.

- [ ] **Step 1: Failing tests** in `hub/tests/pairing.rs` (sans-io unless noted):
  - `code_is_six_digits_and_single_use`: issue, redeem OK, redeem again → `Wrong` (review focus 5).
  - `expired_code_is_wrong_and_counts`: redeem at `now + 300_001` → `Expired`; five of those → `Locked`.
  - `five_wrong_codes_lock_for_a_minute`: the sixth attempt with the right code at `+59 s` → `Locked`; at `+60 s` → OK.
  - `store_keeps_only_hashes`: `devices.toml` does not contain the token, and `check(token)` works after reload. Also check the file mode is 0600 (unix).
  - `every_role_is_enforced` (feature `server`, WS): viewer `Command` → `forbidden`; controller `SaveHouse` → `forbidden`; admin `SaveHouse` reaches the house host (stub until Task 3.1.4).
  - `revoked_token_is_closed_and_refused` (feature `server`): an open session is closed within one loop turn; a reconnect gets 401.
  - `cli_code_needs_the_secret` (feature `server`): `POST /local/code` without or with a wrong secret → 403.
- [ ] **Step 2: Run** `cargo test -p floorlight-hub --all-features`. Expected: FAIL.
- [ ] **Step 3: Implement** `Pairing`, `DeviceStore`, the routes and the auth in the upgrade handler.
  - `Fanout` keeps `DeviceId` per session, so that `revoke` can close it.
  - `ui::panels::devices`: a list with name, role, last seen, and a revoke button with confirmation. Admin only; it uses `ListDevices`, `RevokeDevice` and `IssueCode` (shows the code large). It is reachable from the editor bar for now; P6.1.1 folds it into the settings UI.
- [ ] **Step 4: Run** `cargo test --workspace --all-features`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(hub): add pairing codes, device tokens and role checks`

### Task 3.1.3: TLS and certificate pinning (P3.1.3)

**Files:**
- Create: `crates/hub/src/server/tls.rs`, `crates/app/src/pin.rs`, `crates/hub/tests/tls.rs`
- Modify: `crates/hub/src/server/listener.rs`, `crates/hub/src/pairing.rs`, `crates/app/src/config.rs`, `Cargo.toml`, `docs/decisions/0031-…md` (addendum 10: `rcgen`, `tokio-rustls`)

**Interfaces:**
- Produces:
  - `hub::server::tls::{HubCert { load_or_create(dir) -> Result<Self>, fingerprint() -> [u8; 32], server_config() -> Arc<rustls::ServerConfig> }, user_cert(cert: &Path, key: &Path) -> Result<HubCert>}`. The self-signed certificate is ECDSA P-256 (rcgen with the `ring` backend). It is valid for 10 years, SAN = hostname + `localhost`, stored as `hub/cert.pem` and `hub/key.pem` (0600).
  - The listener peeks one byte: `0x16` → TLS accept, anything else → plain HTTP. Hub config `tls_cert` / `tls_key` switch to user files; the pinned fingerprint is then theirs.
  - `fp_proof = HMAC-SHA256(key = code, msg = fingerprint seen by the client)` (`ring::hmac`). `redeem` recomputes it with the hub's own fingerprint and refuses on mismatch (`FingerprintMismatch`, counts as a wrong attempt). A native request without a proof is refused the same way; only the browser form sends none (review M10).
  - `app::pin::PinnedVerifier(fingerprint: [u8; 32])`: a `rustls::client::danger::ServerCertVerifier` that accepts exactly the end-entity certificate with that SHA-256 and verifies the handshake signatures with the provider's algorithms.
  - The client's `credentials.toml` gains `[hub] address, token, fingerprint`.
- [ ] **Step 1: ADR addendum 10.**
  - `rcgen` (pin the current version; `default-features = false`, features `ring`, `pem`). No `aws-lc-rs`.
  - `tokio-rustls` becomes direct (same version as in the tree).
  - **Q1 answered by the owner (2026-11-29): option A.** This PR adds **ADR 0037 "Certificate pinning at pairing"**. It supersedes the pinning sentence of ADR 0009 and the matching line of ADR 0033 (CLAUDE.md gate):
    - the client shows the fingerprint (`AB12 CD34 …`) and the user compares it with the line the hub prints next to the code;
    - `fp_proof` binds the pairing to the fingerprint the client saw;
    - the code alone does not prove the fingerprint (offline guessing of 10⁶ codes), which is why the user's comparison is part of the flow.

    Mark the old sentences "superseded by 0037" and add the ADR to `docs/decisions/README.md`.
- [ ] **Step 2: Failing tests** (`hub/tests/tls.rs`):
  - `cert_is_created_once_and_reused`: the same fingerprint after a restart; `key.pem` is 0600.
  - `wrong_fingerprint_refuses_to_connect`: `PinnedVerifier` with a different fingerprint → the handshake fails; nothing is sent.
  - `right_fingerprint_connects_and_pairs`.
  - `proof_with_another_fingerprint_is_refused`: `fp_proof` computed over a MITM fingerprint → `FingerprintMismatch`.
  - `one_port_serves_tls_and_plain`: `GET /health` over plain HTTP and over TLS on the same port both answer 200.
  - `user_cert_files_are_used`: test CA + leaf (created with `openssl` at test time, as in ADR 0031 addendum 5).
- [ ] **Step 3: Run** `cargo test -p floorlight-hub -p floorlight-app --all-features`. Expected: FAIL.
- [ ] **Step 4: Implement** as in Interfaces.
- [ ] **Step 5: Run** `cargo test --workspace --all-features`. Expected: PASS.
- [ ] **Step 6: Commit.** `feat(hub): serve TLS with a pinned self-signed certificate`

### Task 3.1.4: House edits through the hub (P3.1.4)

**Files:**
- Create: `crates/app/src/house_host.rs`, `crates/hub/tests/house.rs`
- Modify: `crates/protocol/src/msg.rs`, `crates/core/src/{core.rs, replica.rs}`, `crates/app/src/{io_thread.rs, main.rs, shell.rs}` (or `ui::app` after Task 3.3.1), `crates/ui/i18n/{en,de}/main.ftl`

**Interfaces:**
- Produces:
  - `ServerMsg::House { rev: u64, doc: Box<str> }` (after `Welcome` and on every new revision). `ServerMsg::SaveResult { base_revision: u64, outcome: SaveOutcome }` with `SaveOutcome { Saved { rev }, Conflict { current: u64 }, Invalid { message } }`, sent to the sender only. `ServerMsg::HouseRevision { rev }` keeps its meaning as the broadcast to the other sessions.
  - `ClientMsg::GetHouse` (any role; viewers need the house to render).
  - `Replica::house(&self) -> Option<(u64, &str)>`.
  - `app::house_host::HouseHost { open(path) -> Result<Self>, rev() -> u64, doc() -> &str, save(base: u64, doc: &str) -> SaveOutcome }`.
    - `save` validates with `from_ron_str`, then uses the existing atomic save with backups (phase 2 Task 2.2.8).
    - `rev` starts at 1 and increments per save. It is kept in memory only; a restart starts at 1 again. Every client then reloads, because `Welcome.house_rev` changes its session anyway.
- Rulings carried in this task:
  - Standalone uses the same path: the local UI receives `House` and saves through `SaveHouse`. The UI's own `std::fs` house access (load in `main.rs`, save in the shell) moves into `HouseHost`.
  - SH3D import stays in the UI host (native, `import-sh3d`). It converts the file, then saves the result through `SaveHouse`.
- [ ] **Step 1: Failing tests** (`hub/tests/house.rs`, plus `core` unit tests for the replica):
  - `stale_revision_conflicts`: editors A and B both start at rev 1. A saves → `Saved { rev: 2 }`, and B receives `HouseRevision { rev: 2 }` + `House`. B saves with base 1 → `Conflict { current: 2 }`; the file holds A's document.
  - `invalid_doc_is_refused`: broken RON → `Invalid`; the file is unchanged.
  - `viewer_gets_the_house_but_cannot_save`.
  - `replica_holds_the_latest_house`.
  - `ui::app` (or `app::shell`) `conflict_offers_the_doc_as_export`: on `Conflict`, the unsaved document is written to `houses/<name>-conflict-<unix>.ron` (native) or offered as a download (web, Task 3.3.2). Then the house reloads, and the editor shows a notice with the path.
- [ ] **Step 2: Run** `cargo test -p floorlight-core -p floorlight-hub -p floorlight-app --all-features`. Expected: FAIL.
- [ ] **Step 3: Implement.** Keep the phase 2 save behaviour: unsaved-edits prompt, backups, `save_before_replacing`.
- [ ] **Step 4: Run** `cargo test --workspace --all-features`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(hub): route house saves through the core host with revision checks`

### Task 3.1.5: Settings split (P3.1.5)

**Files:**
- Modify: `crates/app/src/config.rs`, `crates/protocol/src/msg.rs`, `crates/app/src/io_thread.rs`
- Create: `crates/ui/src/panels/hub_settings.rs`, `crates/app/tests/settings_migration.rs`

**Interfaces:**
- Produces:
  - `app::config::{HubConfig, DeviceConfig}`.
    - `HubConfig` lives on the core host in `~/.config/floorlight/hub.toml`: `ha_url`, `house` (path), `houses_dir`, `theme`, `thresholds` (empty table for now), `port`, `tls_cert`, `tls_key`, `web` (bool).
    - `DeviceConfig` stays in `config.toml`: `role`, `hub_address`, `language`, `quality`, `marker_density`, kiosk settings, `default_view`, `touch_pin`.
  - `ClientMsg::{GetHubSettings, SetHubSettings(HubSettings)}` (admin) and `ServerMsg::HubSettings(HubSettings)`. `HubSettings` is `HubConfig` without paths that leave the hub, plus `has_token: bool` (Global constraints: the token is never sent).
  - Migration: an old `config.toml` that holds hub-wide keys is split on first start. The original is kept as `config.toml.bak-<unix>`, and nothing is lost.
- [ ] **Step 1: Failing tests.**
  - `settings_migration.rs::standalone_to_hub_keeps_everything`: an old config with `ha_url`, `house`, `language`, `touch_pin` gives `hub.toml` with `ha_url` and `house`, and `config.toml` with `language` and `touch_pin`. The `.bak` file is byte-identical to the old config. Loading both again yields the same values.
  - `settings_never_carry_the_token` (hub test): `HubSettings` encodes without any token bytes. Use a fixed fake token `"tok-SENTINEL"` and assert that the encoded bytes do not contain it.
  - `non_admin_cannot_set_settings`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** Changing `ha_url` through `SetHubSettings` restarts the HA connection in the I/O loop (`HaClient` reset + reconnect); the other settings apply on the next read.
- [ ] **Step 4: Run** `cargo test --workspace --all-features`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): split hub-wide and per-device settings`

### Task 3.1.6: Headless bootstrap and credential guard (P3.1.6)

**Files:**
- Modify: `crates/protocol/src/msg.rs`, `crates/hub/src/server/http.rs`, `crates/hub/src/fanout.rs`, `crates/app/src/{main.rs, args.rs, credentials.rs, import.rs}`
- Create: `crates/hub/tests/credentials.rs`, `crates/app/tests/import_cli.rs`

**Interfaces:**
- Produces:
  - `ClientMsg::SetHaCredentials { url: Box<str>, token: Box<str> }` (admin) → written to `credentials.toml` (0600) on the core host; the HA connection restarts. The answer is `ServerMsg::CredentialsResult { ok: bool, error: Option<Box<str>> }`.
  - `hub::server::Transport { secure: bool, local: bool }` per session:
    - `secure` = TLS on this connection, or a loopback peer with `X-Forwarded-Proto: https`.
    - `local` = a loopback peer **without** `X-Forwarded-For`.
    - `SetHaCredentials` is allowed only if `secure || local`; otherwise the reply is `CredentialsResult { ok: false, error: "insecure-transport" }`.
  - `ServerMsg::Welcome` gains nothing; the UI asks `GetHubSettings`, which includes `credentials_allowed: bool` so the panel can show the hint.
  - CLI `floorlight import <file>`:
    - `.ron` → validated and copied into `houses_dir`;
    - `.sh3` → converted;
    - `.floorlight` → a minimal bundle reader: zip with `manifest.toml` (format 1), `config.toml`, `houses/`, `themes/`, as in SPEC §10.3.

    Secrets in a bundle are ignored unless `--with-secrets` is given. The bundle export comes in P6.1.2. It works without a window and without a running hub, and refuses while a running core host (`standalone`, `hub` or `hub+app`, which own the house file) holds the lock file `hub/lock` (review N4).
  - The HA login flow through the hub waits for P6.2.1. This task covers the token path only (ruling).
- [ ] **Step 1: Failing tests.**
  - `credentials.rs::guard`, a table test:

    | Connection | Credentials |
    |---|---|
    | TLS | allowed |
    | plain from `127.0.0.1`, no headers | allowed |
    | plain from `127.0.0.1` + `X-Forwarded-For` | refused |
    | plain from `127.0.0.1` + `X-Forwarded-For` + `X-Forwarded-Proto: https` | allowed |
    | plain from `192.168.1.5` | refused |
    | plain from `192.168.1.5` + `X-Forwarded-Proto: https` | refused (headers from non-loopback peers are ignored) |

    (review focus 3)
  - `credentials_are_written_0600_and_reconnect`.
  - `import_cli.rs`: a `.ron` file is imported; an invalid `.ron` file exits non-zero with a message; a bundle with `credentials.toml` and no `--with-secrets` does not write credentials; a zip-slip entry `../x` is refused.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace --all-features`. Expected: PASS.
- [ ] **Step 5: Commit.** `feat(hub): bootstrap a headless hub and guard credentials by transport`

## WP3.2 Native client role · branch `wp/3.2-client`

### Task 3.2.1: `--connect` client (P3.2.1) · 👤

**Files:**
- Create: `crates/app/src/hub_client.rs`, `crates/ui/src/panels/pairing.rs`, `crates/app/tests/client_role.rs`
- Modify: `crates/app/src/{args.rs, main.rs, io_thread.rs, bench.rs}`, `xtask/src/bench.rs`, `budgets.toml`

**Interfaces:**
- Consumes: `PinnedVerifier`, `PairRequest`, `floorlight_ha::backoff::Backoff` (reused; it is wasm-clean).
- Produces:
  - `args::Role::Client { connect: String }` (`--role client --connect host[:port]`; the port defaults to 7420).
  - `app::hub_client::HubLink`: the I/O loop variant for the client role. There is no `Core` and no `HaClient`; it bridges WS frames ↔ the in-process `ServerEnd`.
    - On close, the UI gets `ConnectionState::Reconnecting { .. }` with the same backoff 1 s → 30 s ±20 %. This gives the same banner and greyed states as losing HA (ADR 0010).
    - A `Hello` error (major mismatch) shows a clear message and does not retry.
  - First run without a token: the UI shows `ui::panels::pairing` with the code field and the fingerprint grouped in fours (`AB12 CD34 …`), plus the hint "compare with the hub's log or screen". The client fetches the certificate over a non-verifying TLS handshake that is used **only** to read the fingerprint. Then it sends `POST /pair` over a new connection pinned to that fingerprint. Token and fingerprint go into `credentials.toml`.
  - Bench `toggle --remote`: a hub with `MockHa` and a client in one process over loopback TLS. The report gets `toggle_remote_p95_ms`, and `budgets.toml` gets `toggle_remote_p95_ms <= toggle_p95_ms + 5`. That is a relative rule, report-only on lavapipe as all lavapipe rules are (ADR 0024 addendum 1).
- [ ] **Step 1: Failing tests** (`client_role.rs`, hub + `MockHa` in-process):
  - `client_replica_matches_standalone`: the same scripted entity sequence gives the same `Replica` view on a client and on a standalone UI lane.
  - `hub_loss_backs_off_and_greys_out`: the hub stops → `Reconnecting { attempt: 1, .. }` and the UI is disabled; the hub comes back → `Connected` + `Snapshot`.
  - `major_mismatch_is_a_clear_error`: a hub stub answers `Hello { error }` → the client stops with that text, no retry loop.
  - `pairing_stores_token_and_pin`: `credentials.toml` (0600) holds `[hub]` with address, token and fingerprint; a second start connects without pairing.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace --all-features` and `cargo xtask bench --scenario toggle --remote`. Expected: PASS; the remote delta is reported.
- [ ] **Step 5: Commit.** `feat(app): add the client role with pairing and a pinned hub connection`
- [ ] **Step 6: 👤 Owner checkpoint** (PR section and "Pending owner checkpoints"):
  - start `floorlight --role hub` on the ZimaBoard and note the printed code and fingerprint;
  - start `floorlight --role client --connect <zima>` on the Mac, pair, compare the fingerprint, and toggle a light;
  - pull the network cable on the hub for 10 s and check the banner, greyed states and recovery;
  - run `cargo xtask bench --scenario toggle --remote --connect <zima>` and paste the report.

## WP3.3 Web client · branch `wp/3.3-web`

### Task 3.3.1: WASM application shell (P3.3.1)

**Files:**
- Create: `crates/ui/src/app/{mod.rs, state.rs, shell.rs, input.rs}`, `crates/web/src/{host.rs, lib.rs}`, `crates/web/index.html`
- Modify: `crates/app/src/{shell.rs, state.rs → removed, main.rs}`, `crates/ui/Cargo.toml` (feature `winit`), `crates/render/Cargo.toml` (wasm features), `crates/web/Cargo.toml`, `.github/workflows/ci.yml` (wasm check of `floorlight-web` and `floorlight-ui --features winit`), `docs/decisions/0031-…md` (addendum 11: web crates)

**Interfaces:**
- Produces:
  - `floorlight_ui::app::{AppState, Shell, Host}`. `AppState` is moved unchanged from `app::state`.
    - `Shell` holds everything in today's `app::shell` that does not need the OS: egui composition, editor, touch-lock routing, the import route logic and the frame scheduling (`next_wake_ms`).
    - The clock is injected (`now_ms: u64` on every call), so there is no `std::time::Instant` inside `ui`.
  - `trait Host` is implemented by `app` and `web`:
    ```rust
    fn send(&mut self, msg: ClientMsg);
    fn request_redraw(&self);
    fn pick_import(&mut self) -> Option<ImportRoute>;     // web: None for now (no SH3D in the browser)
    fn save_conflict(&mut self, name: &str, doc: &str) -> Option<String>; // path or download name
    fn verify_pin(&mut self, pin: &str, now_ms: u64) -> Unlock;           // web: always `Wrong` (no touch editor on the web)
    ```
  - `floorlight_ui::app::input` maps `winit::event::WindowEvent` to the shell (feature `winit`, used by both hosts).
  - `floorlight_web::start(canvas_id: &str)` (`#[wasm_bindgen(start)]` entry).
    - It creates the winit web event loop, attaches the canvas and requests the adapter: WebGPU first, then WebGL2.
    - Limits are `PI_LIMITS` capped by the adapter (WebGL2 downlevel limits).
    - Redraws only through `window.request_redraw()`, which winit maps to `requestAnimationFrame`; idle = no rAF.
- Rulings carried in this task:
  - The touch editor and the PIN pad are native-only. The web client never enters the editor's touch mode; admins on the web use the full editor.
  - Browser coverage: the implementer checks Chrome desktop with the Chrome DevTools tools (WebGPU, and WebGL2 with WebGPU disabled). Safari 26+ and Firefox desktop are checked by the owner in Task 3.3.4. Nothing is claimed as verified on them before that.
- [ ] **Step 1: ADR addendum 11.** List the new crates with pinned versions and minimal features:
  - `wasm-bindgen`
  - `web-sys` (features listed exactly: `Window`, `Document`, `HtmlCanvasElement`, `WebSocket`, `BinaryType`, `MessageEvent`, `CloseEvent`, `Location`, `console`, …)
  - `js-sys`
  - `wasm-bindgen-futures`
  - wgpu `webgpu` + `webgl` (wasm target only)

  Rejected: `console_error_panic_hook` (a ten-line panic hook does it), `eframe` (a second app framework), `web-time` (the clock is injected).
- [ ] **Step 2: Move first, test stays green.** Move `state.rs` and the OS-free half of `shell.rs` into `ui::app`, with no behaviour change. All existing `app` tests move with their code and still pass. Commit separately: `refactor(ui): move the app state and shell logic into floorlight-ui`.
- [ ] **Step 3: Failing tests.**
  - `ui::app::tests::shell_runs_without_a_window`: a `FakeHost` plus a scripted `ServerMsg` sequence. A toggle produces a `ClientMsg::Command`, and `request_redraw` is called exactly once per state change. With no input and no animation, `next_wake_ms` is `None` (idle = 0 frames).
  - `cargo check -p floorlight-web --target wasm32-unknown-unknown` and `cargo check -p floorlight-ui --features winit --target wasm32-unknown-unknown`. Expected now: FAIL (no host yet).
- [ ] **Step 4: Implement** the web host with an in-process `MockTransport` for now: a fixed scripted house + entities from `examples/houses/minimal.ron`, so the shell can be seen before Task 3.3.2.
- [ ] **Step 5: Run** the trio, the wasm checks, and the existing alloc and soak tests (they run against the moved code). Expected: PASS. Manual: `cargo xtask web-build --dev` (a minimal version lands here; it is completed in Task 3.3.3) and open it in Chrome with the DevTools tools. Check orbit, pan, pinch (emulated touch) and the wheel, with WebGPU and with WebGL2. Record the result in the PR.
- [ ] **Step 6: Commit.** `feat(web): run the shared shell in the browser on WebGPU and WebGL2`

### Task 3.3.2: Web transport and authentication (P3.3.2)

**Files:**
- Create: `crates/web/src/transport.rs`, `crates/hub/web/pair.html`, `crates/hub/tests/web_auth.rs`
- Modify: `crates/hub/src/server/http.rs`, `crates/web/src/host.rs`

**Interfaces:**
- Produces:
  - `floorlight_web::transport::WsTransport { connect(url) , try_recv() -> Option<ServerMsg>, send(ClientMsg) }`. It uses `web_sys::WebSocket` with `BinaryType::Arraybuffer`, and its callbacks push into a `RefCell<VecDeque>` that the host drains each frame. Every received message requests one redraw.
  - Reconnect uses `floorlight_ha::backoff::Backoff` with the native parameters.
  - `GET /pair` serves `pair.html`: a plain form with no wasm. `POST /pair` (form) answers with `Set-Cookie: fl_token=<token>; HttpOnly; SameSite=Strict; Path=/`, plus `Secure` when the transport is secure (Task 3.1.6), then `303 → /`.
  - `GET /` without a valid cookie redirects to `/pair`.
  - WS upgrade checks:
    - a request with an `Origin` header must match `http(s)://<Host>` exactly, otherwise 403 (review focus 1);
    - a request without `Origin` must carry a bearer token (native).
- [ ] **Step 1: Failing tests** (`web_auth.rs`, feature `server`):
  - `pair_form_sets_a_strict_http_only_cookie`: over TLS the cookie has `Secure`; over plain HTTP it does not.
  - `foreign_origin_is_refused`: `Origin: http://evil.example` with a valid cookie → 403.
  - `same_origin_with_cookie_upgrades`.
  - `no_origin_needs_bearer`: no `Origin` and only a cookie → 401.
  - `root_without_cookie_redirects_to_pair`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** The web host replaces the `MockTransport` with `WsTransport` to `ws(s)://<location.host>/ws`. A conflict export (Task 3.1.4) becomes a download through a `Blob` URL.
- [ ] **Step 4: Run** the trio and the wasm checks. Expected: PASS. Manual in Chrome against a local `--role hub+app` with `MockHa` or real HA: pair, toggle, and check that the native UI sees it in the next frame.
- [ ] **Step 5: Commit.** `feat(web): connect over WebSocket with cookie pairing`

### Task 3.3.3: Web build, embedding and PWA (P3.3.3)

**Files:**
- Create: `xtask/src/web.rs`, `crates/hub/src/server/web_assets.rs`, `crates/hub/build.rs`, `crates/hub/web/{manifest.webmanifest, sw.js, icons/icon-192.png, icons/icon-512.png}`
- Modify: `xtask/src/main.rs`, `crates/hub/Cargo.toml` (feature `web-assets`), `crates/app/Cargo.toml` (feature `web` → `floorlight-hub/web-assets`), `.github/workflows/ci.yml`, `docs/decisions/0031-…md` (addendum 12: tools)

**Interfaces:**
- Produces:
  - `cargo xtask web-build [--dev]`:
    1. builds `floorlight-web` for `wasm32-unknown-unknown` (release, `opt-level = "z"` for that crate through a profile override);
    2. runs `wasm-bindgen --target web` (the CLI pinned to the exact `wasm-bindgen` crate version; xtask checks the version and prints the install command);
    3. runs `wasm-opt -Oz` (binaryen; xtask checks that it is present);
    4. copies `index.html`, `pair.html`, the manifest, `sw.js` and the icons;
    5. writes `dist/` plus `.gz` siblings (flate2, level 9) and `dist/size.json` with `{ first_load_gz_bytes }`.
  - `cargo xtask web-size-check`: fails if `first_load_gz_bytes > 5 * 1024 * 1024`. First load = html + js + wasm + manifest.
  - Hub feature `web-assets`: `build.rs` embeds `../../dist` through generated `include_bytes!` tables. If `dist/` is missing, it fails with a message that names `cargo xtask web-build`.
  - `web_assets::serve(path, accept_encoding)` serves the `.gz` variant when `gzip` is accepted, with the right `Content-Type`, `Content-Encoding` and `Cache-Control`. Assets are hashed into file names by the build; `index.html` gets `no-cache`.
  - The service worker is registered from `index.html` only when `window.isSecureContext`.
  - CI job `web`: installs the pinned `wasm-bindgen-cli` and `binaryen`, runs `web-build` and `web-size-check`, then builds `floorlight` release with `--features web`, strips it, and fails if it is larger than 40 MB (`stat` on the binary).
- [ ] **Step 1: ADR addendum 12.** This addendum covers build tools only, with no new crates in `Cargo.lock`: `wasm-bindgen-cli` (same version as the crate) and `binaryen` `wasm-opt`.
- [ ] **Step 2: Failing tests.**
  - `hub::server::web_assets::tests::gzip_is_served_when_accepted`: `Accept-Encoding: gzip, br` → the `.gz` body with `Content-Encoding: gzip`; no header → the raw body.
  - `unknown_asset_is_404`.
  - `xtask::web::tests::size_check_fails_above_the_budget` (on a fake `size.json`).
- [ ] **Step 3: Run.** Expected: FAIL.
- [ ] **Step 4: Implement.**
- [ ] **Step 5: Run** the trio, `cargo xtask web-build`, `cargo xtask web-size-check`, and the release build size check. Expected: PASS, with the sizes noted in the PR. If either budget is missed, report the numbers to the owner and do not loosen it (CLAUDE.md).
- [ ] **Step 6: Commit.** `feat(hub): embed and serve the web client with a PWA manifest`

### Task 3.3.4: Phone test (P3.3.4) · 👤 🧪

**Files:**
- Create: `docs/perf/phase-3-web.md` (a template with the measurement table)
- Modify: `crates/web/src/host.rs`

**Interfaces:**
- Produces: `?stats=1` shows a small overlay with the frame-time p95 of the last 300 frames (`FrameStats`, zero allocations) and the backend name (WebGPU / WebGL2). This is how the owner reads the number on the phone.
- [ ] **Step 1: Failing test.** `web::host::tests::stats_flag_is_parsed` (pure function over the query string).
- [ ] **Step 2: Implement, run the trio, commit.** `feat(web): add a frame-time overlay for device tests`
- [ ] **Step 3: 👤 Owner checkpoint** (PR section and "Pending owner checkpoints"):
  - phone over HTTPS (Tailscale or Caddy, see Task 3.3.5): WebGPU, orbit p95 ≤ 33 ms (screenshot of the overlay);
  - over plain HTTP: the WebGL2 fallback is usable;
  - a toggle shows the change in the next frame;
  - text input works in the editor's name field (if not, propose pulling P6.3.1 forward);
  - Safari 26+ and Firefox desktop open and orbit.

  The owner's numbers go into `docs/perf/phase-3-web.md`.

### Task 3.3.5: Remote-access documentation (P3.3.5)

**Files:**
- Create: `docs/guide/remote-access.md`
- Modify: `README.md` (link)

- [ ] **Step 1: Write** the guide:
  - Tailscale (`tailscale serve` with HTTPS certificates to `localhost:7420`);
  - a Caddy reverse proxy example with `X-Forwarded-Proto` and `X-Forwarded-For` set (needed by the credential guard, Task 3.1.6);
  - why the hub must not be exposed directly: no rate limit beyond pairing, a LAN-grade threat model, and the self-signed certificate.

  Placeholders only (`hub.example.ts.net`, `192.0.2.10`).
- [ ] **Step 2: Check** that every command in it was run once locally. Caddy and Tailscale steps that were not run are marked "not verified" until the owner confirms them in Task 3.3.4.
- [ ] **Step 3: Commit.** `docs: add the remote-access guide`

---

## Dependencies and order

```
WP3.1:  3.1.1 → 3.1.2 → 3.1.3 → 3.1.6 ; 3.1.2 → 3.1.4 ; 3.1.1 → 3.1.5
WP3.2:  3.2.1 (needs 3.1.3)
WP3.3:  3.3.1 (needs 3.1.1, 3.1.4) → 3.3.2 (needs 3.1.2) → 3.3.3 → 3.3.4 ; 3.3.3 → 3.3.5
```

Recommended order: WP3.1 (3.1.1, 3.1.2, 3.1.3, 3.1.4, 3.1.5, 3.1.6) → WP3.2 → WP3.3. Each branch is stacked on the previous one while its PR is not merged. Task 3.3.1 step 2 (the move) is the riskiest refactor of the phase. It runs on a branch with no other open change in `app::shell`.

## Decisions taken in this plan (owner delegation, recorded in the ADR addenda named above)

| # | Decision | Alternatives | Why |
|---|---|---|---|
| D1 | `Fanout` owned by the I/O loop, axum tasks talk to it over channels | `Arc<Mutex<Core>>` shared with the handlers | no locks (CLAUDE.md), one owner of `Core` |
| D2 | Standalone uses the same session path, with the house owned by the core host for every role | keep direct file access in standalone | one code path (ADR 0004: standalone = hub+app without listener); the UI only reads the replica |
| D3 | One port, TLS sniffed from the first byte | two ports (TLS for native, plain for web) | one number to remember and forward; the proxy and Tailscale docs stay simple |
| D4 | `Hello` layout frozen; new data in new variants; `PROTOCOL_VERSION` stays 1 | bump to 2 now | the version error must stay decodable forever; no released peer exists |
| D5 | Global command-id and request-id remap in the hub | client ids namespaced by session in `Core` | `Core` stays role-agnostic and unchanged |
| D6 | The CLI mints codes through a loopback route plus a 0600 secret file | a socket file; writing into `devices.toml` directly | works on macOS and Linux the same; only the hub's OS user can mint codes |
| D7 | `AppState` and the shell logic move into `floorlight-ui::app` (winit behind a feature) | a new `floorlight-shell` crate; a separate web shell | no new crate in SPEC §8.1; "no forks" from the to-do |
| D8 | gzip only (flate2 already in the tree) | brotli (a new crate) | the to-do allows "gzip or brotli"; measured against the 5 MB budget |
| D9 | `floorlight import` reads `.ron`, `.sh3` and a minimal bundle now; export in P6.1.2 | wait for P6.1.2 | the to-do needs a headless import in this phase |
| D10 | HA login flow through the hub waits for P6.2.1; tokens only now | pull P6.2.1 forward | the login flow is its own to-do |
| D11 | A minimal Devices panel now, folded into the settings UI in P6.1.1 | no UI until P6.1.1 | P3.1.2 requires a revoke action in the UI |

## Owner decision Q1 (answered 2026-11-29: option A)

**Q1 – What does "the pairing code confirms the fingerprint" mean (ADR 0009, P3.1.3)?** A 6-digit code has only 10⁶ values. Suppose the code is mixed into a proof over the fingerprint (`fp_proof` above). An attacker who sits between client and hub on the LAN *during* pairing can then crack the proof offline in milliseconds and pair with the real hub. So the code alone does **not** cryptographically prove the fingerprint.

| Option | What it means | Cost |
|---|---|---|
| **A (chosen)** | `fp_proof` (stops a passive or careless MITM) **plus** the client shows the fingerprint (`AB12 CD34 …`), which the user compares with the line the hub prints next to the code. This is the same model as SSH's first connection. | No new crate. The ADR 0009 sentence is reworded in a superseding ADR: the user confirms the fingerprint, and the code binds the pairing to it. |
| B | A PAKE (SPAKE2) over the code: cryptographically sound even with a 6-digit code | New crates (`spake2`, `curve25519-dalek`, …) and an ADR 0031 addendum; more code to review |
| C | A longer code for native clients (for example 6 digits + 8 fingerprint characters typed by the user) | Typing effort; the web code stays 6 digits |

The owner chose A. Task 3.1.3 implements it and writes ADR 0037.
