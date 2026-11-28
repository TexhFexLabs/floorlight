# Phase 1 – Foundation and vertical slice: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a CI-checked, measured Cargo workspace. In it, tapping one lamp block in a 3D house switches a (mock or real) HA light, and the presented frame right after the tap shows it.

**Architecture:** Sans-io crates hold the domain:
- `protocol`: wire types
- `core`: cache, replica, metrics
- `ha`: HA state machine
- `house`: model and geometry

The native `app` runs:
- a winit main thread: replica, egui, wgpu renderer
- a tokio `current_thread` I/O thread: HA socket, core

The two talk through an in-process channel pair carrying `protocol` messages. The UI only ever reads the `Replica`, and it applies optimistic updates there.

**Tech stack:** Rust 2024, MSRV 1.95. Main crates:
- graphics and UI: wgpu 30, winit 0.30, egui / egui-wgpu / egui-winit 0.37, glam 0.34
- networking: tokio 1, tokio-tungstenite 0.30, rustls 0.23
- data: serde, serde_json, ron 0.12, toml 1, postcard 1
- support: earcut 0.4, etcetera 0.11, fluent-bundle 0.16, tracing, thiserror 2
- dev only: dhat, proptest, image, insta

**Spec:** [`docs/SPEC.md`](../../SPEC.md). The phase to-dos with acceptance criteria are in [`../phase-1-foundation.md`](../phase-1-foundation.md). Executors read both. Each task below maps to one to-do ID.

## Global constraints

- `edition = "2024"`, `rust-version = "1.95"`, `license = "MIT OR Apache-2.0"` in `[workspace.package]`. All crates inherit them.
- These crates must pass `cargo check --target wasm32-unknown-unknown`:
  - `floorlight-protocol`, `-core`, `-ha` (without the `tokio` feature), `-house` (without `fs`), `-render`, `-ui`, `-sources`
- No `std::fs`, no `std::time::Instant` and no tokio in those crates' default code. Time is passed in as `now_ms: u64` (monotonic milliseconds) by the caller.
- Render path, `EntityCache::apply` for a known entity, and `Replica::apply`/`tick`: zero heap allocations per frame in steady state.
- GPU: cap the limits to `pi_limits()`. Content textures ≤ 2048; window-sized targets ≤ 4096 (ADR 0035). Indices are u16 unless `DownlevelFlags::FULL_DRAW_INDEX_UINT32` is set.
- Fixed values:

  | Constant | Value |
  |---|---|
  | `COMMAND_TIMEOUT_MS` | 5000 |
  | Backoff | 1000 → 30000 ms, ×2 per step, ±20 % jitter |
  | `PING_INTERVAL_MS` | 30000 |
  | Reconnect | after 2 missed pongs |
  | `TAP_SLOP_PX` | 8.0 |
  | `LONG_PRESS_MS` | 400 |
  | Pitch | 20°–89° |
  | Inertia τ | 100 ms |
  | MSAA | 4 |
  | In-process channel capacity | 1024 |

- Every new crate not in SPEC §14 needs an ADR 0031 addendum in the same PR. Already covered for phase 1 by the ADR 0031 addendum 1: `proptest` (dev), `dhat` (dev), `pollster` (dev), `bytemuck`.
- Before every commit, run `cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings && cargo test --workspace`. Conventional Commits; the scope is the crate name without the prefix.

## Review focus

1. **HA sends a `c` diff for an entity the cache never saw** (for example, just after a resync race). Expected: it is ignored with a `warn!`, there is no panic, and the next snapshot fixes it. → test in Task 1.3.1.
2. **The user taps the lamp again while the first command is still pending.** Expected: the second tap toggles relative to the *optimistic* state, and both confirmations reconcile without flicker. → test in Task 1.3.3.
3. **The HA socket drops while a command is pending.** Expected: the pending command is reverted after the timeout or on `ConnectionState::Reconnecting`, whichever comes first. The UI never shows a state HA never had once it has resynced. → test in Task 1.4.4.
4. **The house file has a wall whose `from == to`, or a node id that doesn't exist.** Expected: `load` returns `HouseError::Invalid { id, reason }` and nothing panics. → test in Task 1.5.1.
5. **The window is resized to 0×0 (minimised), or the surface is lost or outdated.** Expected: no panic, no busy loop; drawing resumes on restore. → test in Task 1.6.1 (unit test of the `resize`/`SurfaceError` handling path).

---

## Workspace file map

```
Cargo.toml                      workspace, [workspace.dependencies], [workspace.lints]
rust-toolchain.toml  rustfmt.toml  deny.toml  budgets.toml
crates/protocol/src/{lib.rs, entity.rs, msg.rs}
crates/core/src/{lib.rs, cache.rs, replica.rs, transport.rs, metrics.rs, core.rs}
crates/ha/src/{lib.rs, wire.rs, compressed.rs, client.rs, backoff.rs}   crates/ha/src/tokio_transport.rs (feature "tokio")
crates/ha/tests/fixtures/*.json
crates/house/src/{lib.rs, model.rs, io.rs (feature "fs"), graph.rs, walls.rs, openings.rs, floors.rs, edges.rs, mesh.rs}
crates/render/src/{lib.rs, gpu.rs, limits.rs, mem.rs, camera.rs, pick.rs, scene.rs, pipelines/{blocks.rs, walls.rs, edges.rs}, shaders/*.wgsl, offscreen.rs}
crates/ui/src/{lib.rs, gesture.rs, hud.rs, i18n.rs}   i18n/{en,de}/main.ftl
crates/sources/src/lib.rs      (placeholder; phase 4)
crates/hub/src/lib.rs          (placeholder; phase 3)
crates/web/src/lib.rs          (placeholder; phase 3)
crates/app/src/{main.rs, args.rs, paths.rs, credentials.rs, io_thread.rs, state.rs, shell.rs, bench.rs, mem.rs}
crates/testkit/src/{lib.rs, mock_ha.rs, scenario.rs, noise.rs, fixtures.rs}
xtask/src/{main.rs, bench.rs, budget.rs, gen_house.rs, docker.rs}
examples/houses/{minimal.ron, bench.ron}
docker/Dockerfile.ci   .github/workflows/{ci.yml, nightly.yml, bench.yml}   .github/ISSUE_TEMPLATE/*  .github/pull_request_template.md
```

---

### Task 1.1.1: Initial commit (P1.1.1) · direct on `main`

**Files:**
- Create: `LICENSE-MIT`, `LICENSE-APACHE` (standard texts, copyright "2026 TexhFex Labs and floorlight contributors"), `README.md`, `.gitignore`, `rust-toolchain.toml`, `Cargo.toml`
- Already present: `CLAUDE.md`, `docs/`

- [ ] **Step 1: Write the files.**
  - `rust-toolchain.toml`:
    ```toml
    [toolchain]
    channel = "stable"
    components = ["rustfmt", "clippy"]
    targets = ["wasm32-unknown-unknown", "aarch64-unknown-linux-gnu"]
    ```
  - `Cargo.toml`:
    ```toml
    [workspace]
    resolver = "3"
    members = []
    ```
  - `README.md`:
    - title, plus a one-paragraph pitch taken from SPEC §1
    - the line **"⚠️ Early stage – not usable yet."**
    - licence section ("MIT OR Apache-2.0")
    - links to the spec and the plan
  - `.gitignore`:
    ```
    target/
    .env*
    credentials*.toml
    *.local.*
    /houses-private/
    .DS_Store
    /dist/
    ```
- [ ] **Step 2: Verify.**
  - Run `cargo locate-project --workspace && git status --short`. Expected: exit 0; only the intended files are listed. `cargo metadata` fails on a workspace with no members, which is expected until Task 1.1.2.
- [ ] **Step 3: Scan for secrets.**
  - Run `grep -rnE "eyJ[A-Za-z0-9_-]{20,}|access_token\s*=\s*\"[^\"<]" . --exclude-dir=target --exclude-dir=.git`. Expected: no output.
- [ ] **Step 4: Commit on `main`.**
  ```bash
  git add -A && git commit -m "chore: initial repository scaffold with spec, ADRs and plan"
  git push -u origin main
  ```

### Task 1.1.2: Workspace skeleton (P1.1.2) · branch `wp/1.1-repo-ci`

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/*/Cargo.toml`, `crates/*/src/lib.rs` (or `main.rs` for `app`), `xtask/`, `rustfmt.toml`, `deny.toml`, `.cargo/config.toml`

**Interfaces:**
- Produces:
  - package names `floorlight-protocol`, `floorlight-core`, `floorlight-ha`, `floorlight-house`, `floorlight-render`, `floorlight-ui`, `floorlight-sources`, `floorlight-hub`, `floorlight-app` (bin `floorlight`), `floorlight-web`, `floorlight-testkit`, plus `xtask`
  - the alias `cargo xtask` in `.cargo/config.toml`

- [ ] **Step 1: Write `Cargo.toml`.**
  - `[workspace.package]` holds the global constraints.
  - `[workspace.dependencies]` pins every crate from SPEC §14 with `default-features = false` where the crate allows it. Features are enabled per crate.
  - `[workspace.lints.rust] unsafe_code = "deny"`.
  - `[workspace.lints.clippy] all = { level = "warn", priority = -1 }`.
- [ ] **Step 2: Create each crate.**
  - Each crate has `lints.workspace = true` and a `lib.rs` containing only `//! <one-line purpose>`.
  - Dependency direction (enforced by Cargo):

    | Crate | Depends on |
    |---|---|
    | `protocol` | (nothing) |
    | `core` | protocol |
    | `ha` | protocol |
    | `house` | protocol |
    | `render` | house, protocol |
    | `ui` | core, render, protocol |
    | `sources` | core |
    | `hub` | core, protocol |
    | `app` | all native crates |
    | `testkit` | ha, protocol |
- [ ] **Step 3: Write `deny.toml`.**
  - Allowed licences: MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, MPL-2.0, CC0-1.0.
  - `bans.multiple-versions = "warn"`.
- [ ] **Step 4: Verify.**
  - Run `cargo build --workspace`. Expected: success.
  - Run `cargo check --target wasm32-unknown-unknown -p floorlight-protocol -p floorlight-core -p floorlight-ha -p floorlight-house -p floorlight-render -p floorlight-ui -p floorlight-sources`. Expected: success.
- [ ] **Step 5: Commit.** `build: add cargo workspace with all crates and lint policy`

### Task 1.1.3: CI (P1.1.3)

**Files:**
- Create: `.github/workflows/ci.yml`, `.github/workflows/nightly.yml`

- [ ] **Step 1: Write `ci.yml`.**
  - Triggers: `pull_request` and `push: main`.
  - Jobs:

    | Job | Runs |
    |---|---|
    | `fmt` | `cargo fmt --all --check` |
    | `clippy` | `-D warnings` |
    | `test` | ubuntu-latest, with `mesa-vulkan-drivers` installed and `WGPU_BACKEND=vulkan` for lavapipe |
    | `msrv` | toolchain 1.95, `cargo check --workspace --all-targets` |
    | `aarch64` | `cross test --target aarch64-unknown-linux-gnu --workspace --exclude floorlight-render --exclude floorlight-app` (GPU crates are build-only: `cross build`) |
    | `wasm` | the check command from Task 1.1.2 |
    | `deny` | `EmbarkStudios/cargo-deny-action` |

  - Use `Swatinem/rust-cache` everywhere.
  - `concurrency` cancels superseded runs.
- [ ] **Step 2: Write `nightly.yml`.**
  - Runs on `schedule` (cron `0 3 * * *`), on `push: main` and on `workflow_dispatch`.
  - Job `macos`: `macos-14`, `cargo test --workspace`.
- [ ] **Step 3: Open a draft PR to trigger CI.**
  - Run `gh pr create --draft --fill`, then `gh pr checks --watch=false`.
  - Expected: all jobs green; total wall time under 15 min.
- [ ] **Step 4: Add the badge and commit.**
  - Add a CI badge to the README.
  - Commit: `ci: add PR pipeline (fmt, clippy, test, msrv, aarch64, wasm, deny) and nightly macOS`

### Task 1.1.4: Community files (P1.1.4)

- [ ] **Step 1: Write the files.**
  - `CONTRIBUTING.md`:
    - pre-commit commands, Conventional Commits with the scope list, the ADR process (supersede rule)
    - "every new dependency needs an ADR 0031 addendum"
    - how to run Docker tests
  - `CODE_OF_CONDUCT.md`: Contributor Covenant 2.1. The contact is the maintainer email placeholder `<conduct@…>`; **ask the owner** for the real address and leave the TODO in place if there is no answer.
  - `SECURITY.md`: report privately via GitHub Security Advisories.
  - `CHANGELOG.md`: Keep a Changelog header plus `## [Unreleased]`.
  - `.github/ISSUE_TEMPLATE/{bug.yml, feature.yml, hardware-report.yml}`: the hardware report has the fields device, GPU/driver (`wgpu` adapter info), resolution, backend and bench JSON.
  - `.github/pull_request_template.md`: checklist with fmt, clippy, test, to-do IDs, CHANGELOG, ADR addendum if a dependency was added, screenshots if visual.
- [ ] **Step 2: Commit.** `docs: add contributing guide, code of conduct, security policy and templates`

### Task 1.1.5: Docker test environment (P1.1.5) · 👤

**Files:**
- Create: `docker/Dockerfile.ci`, `xtask/src/docker.rs`

- [ ] **Step 1: Write the Dockerfile.**
  - Base `rust:1-bookworm`, plus `mesa-vulkan-drivers`, `libvulkan1`, `libxkbcommon-dev`, `libwayland-dev`, `pkg-config`, `libudev-dev`.
- [ ] **Step 2: Implement `cargo xtask docker-test`.**
  - It builds the image `floorlight-ci`, then runs `fmt --check`, `clippy` and `test` inside it.
  - It mounts the repo and a named cargo-cache volume.
- [ ] **Step 3: Verify locally** (Linux or Mac). Run `cargo xtask docker-test`. Expected: exit 0.
- [ ] **Step 4: Commit and hand over.**
  - Commit: `build(xtask): add docker-test command with lavapipe image`
  - 👤 Ask the owner to run it on the M4 Pro and report the outcome.

### Task 1.3.1: Entity model and cache (P1.3.1) · branch `wp/1.3-core`

**Files:**
- Create: `crates/protocol/src/entity.rs`, `crates/core/src/cache.rs`
- Test: in-module `#[cfg(test)]`

**Interfaces:**
- Produces in `floorlight_protocol::entity`:
  ```rust
  #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, Default)] pub struct SourceId(pub u16);
  #[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)] pub struct EntityId(pub Box<str>);   // "light.kitchen"
  #[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)] pub struct EntityRef { pub source: SourceId, pub id: EntityId }
  impl EntityRef { pub fn domain(&self) -> &str }
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub enum AttrValue { Null, Bool(bool), Num(f64), Str(Box<str>), List(Vec<AttrValue>), Map(Vec<(Box<str>, AttrValue)>) }
  pub type Attributes = Vec<(Box<str>, AttrValue)>;   // sorted by key; binary search
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub struct EntityState { pub state: Box<str>, pub attributes: Attributes, pub last_changed: f64, pub last_updated: f64 }
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub enum EntityDiff {
      Add { id: EntityRef, state: EntityState },
      Change { id: EntityRef, state: Option<Box<str>>, set_attrs: Attributes, remove_attrs: Vec<Box<str>>, last_changed: Option<f64>, last_updated: Option<f64> },
      Remove { id: EntityRef },
  }
  ```
- Produces in `floorlight_core::cache`:
  ```rust
  #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] pub struct EntityKey(pub u32);
  pub struct EntityCache { .. }
  impl EntityCache {
      pub fn new() -> Self;
      pub fn apply(&mut self, diff: &EntityDiff) -> Option<EntityKey>;   // None = ignored
      pub fn replace_all(&mut self, snapshot: &[(EntityRef, EntityState)]);
      pub fn key_of(&self, id: &EntityRef) -> Option<EntityKey>;
      pub fn get(&self, key: EntityKey) -> Option<&EntityState>;
      pub fn len(&self) -> usize;
  }
  ```
  Keys are dense and stable for an id's lifetime. `Remove` frees the slot, but the key is never reused within a process (the renderer may still hold it).

- [ ] **Step 1: Write failing tests in `cache.rs`.**
  ```rust
  #[test] fn add_then_get() { /* apply Add light.a "on" → key; get(key).state == "on" */ }
  #[test] fn change_sets_state_and_attrs_and_removes_attrs() {
      // Add with attrs [brightness=255, color_mode="hs"]; Change state="off", set brightness=0, remove ["color_mode"]
      // → state "off", attrs == [("brightness", Num(0.0))]
  }
  #[test] fn change_unknown_entity_is_ignored() { assert_eq!(cache.apply(&change_for("light.ghost")), None); assert_eq!(cache.len(), 0); }
  #[test] fn remove_frees_entity_and_key_not_reused() { /* add a, remove a, add b → key(b) != key(a) */ }
  #[test] fn replace_all_drops_missing_entities() { /* add a,b; replace_all([b']) → key_of(a)==None, b updated */ }
  ```
- [ ] **Step 2: Run the tests.** `cargo test -p floorlight-core cache`. Expected: FAIL (types missing).
- [ ] **Step 3: Implement the protocol types, then `EntityCache`.**
  - Storage: `Vec<Option<EntityState>>` indexed by key, plus `HashMap<EntityRef, EntityKey>`.
  - Attribute updates merge into the sorted `Vec` in place.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Run the wasm check.** `cargo check -p floorlight-protocol -p floorlight-core --target wasm32-unknown-unknown`. Expected: success.
- [ ] **Step 6: Commit.** `feat(core): add entity model and cache with HA diff semantics`

### Task 1.3.2: Protocol messages (P1.3.2)

**Files:**
- Create: `crates/protocol/src/msg.rs`

**Interfaces:**
- Produces:
  ```rust
  pub const PROTOCOL_VERSION: u16 = 1;
  #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)] pub struct CommandId(pub u32);
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub enum Command { CallService { domain: Box<str>, service: Box<str>, target: EntityRef, data: Attributes, optimistic: Option<OptimisticPatch> } }
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub struct OptimisticPatch { pub state: Option<Box<str>>, pub set_attrs: Attributes }
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)] pub enum CommandOutcome { Ok, Err { code: Box<str>, message: Box<str> } }
  #[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
  pub enum ConnectionState { Connecting, Connected, Reconnecting { attempt: u32, retry_in_ms: u32 }, AuthFailed, Disconnected }
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub enum ServerMsg { Hello { version: u16, error: Option<Box<str>> }, Snapshot { entities: Vec<(EntityRef, EntityState)> },
                       EntityDelta(Vec<EntityDiff>), CommandResult { id: CommandId, outcome: CommandOutcome },
                       ConnectionState(ConnectionState), HouseRevision { rev: u64 } }
  #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
  pub enum ClientMsg { Hello { version: u16 }, Command { id: CommandId, cmd: Command }, SaveHouse { base_revision: u64, doc: Box<str> } }
  pub fn encode<T: Serialize>(msg: &T) -> Vec<u8>;              // postcard
  pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, DecodeError>;
  ```
- [ ] **Step 1: Write a failing test.** `roundtrip_all_variants`: build one value of every `ServerMsg` and `ClientMsg` variant and assert `decode(&encode(&m)) == m`.
- [ ] **Step 2: Run it.** Expected: FAIL.
- [ ] **Step 3: Implement.** postcard with `alloc` and without `std` features.
- [ ] **Step 4: Run it and the wasm check.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(protocol): add versioned hub/client message types with postcard codec`

### Task 1.3.3: Replica and optimistic commands (P1.3.3)

**Files:**
- Create: `crates/core/src/replica.rs`

**Interfaces:**
- Consumes: `EntityCache`, `ServerMsg`, `ClientMsg`, `Command`.
- Produces:
  ```rust
  pub const COMMAND_TIMEOUT_MS: u64 = 5_000;
  pub struct Replica { .. }
  impl Replica {
      pub fn new() -> Self;
      pub fn apply(&mut self, msg: &ServerMsg, now_ms: u64);
      pub fn command(&mut self, cmd: Command, now_ms: u64) -> ClientMsg;    // applies cmd.optimistic immediately
      pub fn tick(&mut self, now_ms: u64);                                   // timeouts
      pub fn view(&self, id: &EntityRef) -> Option<&EntityState>;            // optimistic overlay if pending, else confirmed
      pub fn connection(&self) -> ConnectionState;
      pub fn drain_dirty(&mut self, out: &mut Vec<EntityKey>);               // keys whose view changed since last drain
      pub fn key_of(&self, id: &EntityRef) -> Option<EntityKey>;
      pub fn view_by_key(&self, key: EntityKey) -> Option<&EntityState>;
  }
  pub fn toggle_light(replica: &Replica, id: &EntityRef) -> Option<Command>; // light.turn_on/turn_off with optimistic "on"/"off" from current view
  ```
- **Rules:**
  - Each entity has at most one optimistic overlay; a newer command replaces it.
  - **Confirm:** a delta whose resulting state equals the overlay state drops the overlay; the view is unchanged, so the entity is not marked dirty.
  - **Take over:** a delta with a different state drops the overlay and marks the entity dirty.
  - **Revert:** `CommandResult::Err`, a timeout, or `ConnectionState` ≠ `Connected` drops the overlay and marks the entity dirty.

- [ ] **Step 1: Write failing tests.**
  ```rust
  #[test] fn optimistic_applies_immediately() { /* view(light.a)=="off"; command(toggle) → view=="on"; drain_dirty contains key */ }
  #[test] fn confirm_keeps_view_and_not_dirty() { /* after command, apply EntityDelta state "on" → view "on"; drain_dirty empty */ }
  #[test] fn error_reverts() { /* CommandResult Err → view "off", dirty */ }
  #[test] fn timeout_reverts_after_5000ms() { /* tick(now+4999) still "on"; tick(now+5000) → "off" */ }
  #[test] fn foreign_change_takes_over() { /* pending "on", delta "unavailable" → view "unavailable", no pending */ }
  #[test] fn double_tap_toggles_from_optimistic_state() { /* toggle twice → second cmd is turn_off with optimistic "off" */ }
  #[test] fn disconnect_reverts_pending() { /* ConnectionState(Reconnecting) → view back to confirmed */ }
  ```
  And a dhat test, `apply_known_entity_does_not_allocate`. It goes in `crates/core/tests/alloc.rs` with a `#[global_allocator] dhat::Alloc`: warm up, then apply 1000 `Change` deltas that only change the state between two values already interned, and assert `stats.total_blocks` did not increase.

  For this to hold, the `Change` path must reuse the boxed string when the value is equal, and `drain_dirty` must reuse the caller's Vec. If equal-value reuse is impossible because the strings differ, restrict the assertion to the replica's own bookkeeping and document that in the test.
- [ ] **Step 2: Run the tests.** `cargo test -p floorlight-core replica && cargo test -p floorlight-core --test alloc`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Pending table: `HashMap<EntityKey, Pending { cmd_id, patch_state, deadline_ms }>`.
  - Dirty set: a bitset `Vec<u64>` indexed by key.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(core): add client replica with optimistic commands, confirm, revert and timeout`

### Task 1.3.4: In-process transport and wake hook (P1.3.4)

**Files:**
- Create: `crates/core/src/transport.rs`

**Interfaces:**
- Produces:
  ```rust
  pub trait Waker: Send + Sync + 'static { fn wake(&self); }
  pub struct ServerEnd { .. }  // held by the I/O side
  pub struct ClientEnd { .. }  // held by the UI side
  pub fn in_proc_pair(server_waker: Arc<dyn Waker>, client_waker: Arc<dyn Waker>, capacity: usize) -> (ServerEnd, ClientEnd);
  impl ServerEnd { pub fn send(&self, msg: ServerMsg) -> Result<(), Full>; pub fn try_recv(&self) -> Option<ClientMsg>; }
  impl ClientEnd { pub fn send(&self, msg: ClientMsg) -> Result<(), Full>; pub fn try_recv(&self) -> Option<ServerMsg>; }
  #[derive(Debug, PartialEq)] pub struct Full;
  ```
- **Behaviour:**
  - Built on `std::sync::mpsc::sync_channel` with `try_send`.
  - Each direction has an `AtomicBool armed`. The sender calls the peer waker only when it flips `armed` from false to true.
  - The receiver re-arms when `try_recv` returns `None`.

- [ ] **Step 1: Write failing tests.**
  - `fifo_order`
  - `full_returns_err_without_blocking`: capacity 2, third send → `Err(Full)`
  - `wake_once_per_batch`: counting waker; send 3, then drain to `None`, then send 1 → the count is 2
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(core): add bounded in-process transport with batched wake-ups`

### Task 1.4.1: HA protocol types (P1.4.1) · branch `wp/1.4-ha`

**Files:**
- Create: `crates/ha/src/wire.rs`, `crates/ha/src/compressed.rs`, `crates/ha/tests/fixtures/{auth_required.json, auth_ok.json, auth_invalid.json, result_ok.json, result_err.json, get_config_result.json, subscribe_entities_add.json, subscribe_entities_change.json, subscribe_entities_remove.json, pong.json}`

**Interfaces:**
- Produces:
  ```rust
  pub enum Incoming { AuthRequired { ha_version: Box<str> }, AuthOk { ha_version: Box<str> }, AuthInvalid { message: Box<str> },
                      Result { id: u32, success: bool, result: Option<serde_json::Value>, error: Option<HaError> },
                      Event { id: u32, event: serde_json::Value }, Pong { id: u32 }, Other }
  pub struct HaError { pub code: Box<str>, pub message: Box<str> }
  pub fn parse_incoming(text: &str) -> Result<Incoming, serde_json::Error>;
  pub fn auth(token: &str) -> String;
  pub fn subscribe_entities(id: u32) -> String;
  pub fn get_config(id: u32) -> String;
  pub fn ping(id: u32) -> String;
  pub fn call_service(id: u32, domain: &str, service: &str, entity_id: &str, data: &Attributes) -> String;
  pub struct HaCoreConfig { pub latitude: f64, pub longitude: f64, pub elevation: f64, pub time_zone: Box<str>, pub version: Box<str> }
  pub fn decode_compressed(event: &serde_json::Value, source: SourceId, out: &mut Vec<EntityDiff>);
  ```
- **Compressed format:**
  - `a`: map id → `{s, a?, c?, lc, lu?}`; `lu` defaults to `lc`.
  - `c`: map id → `{"+": {s?, a?, lc?, lu?}, "-": {a: [keys]}}`.
  - `r`: list of ids.
  - Unknown keys are ignored.
  - JSON numbers become `AttrValue::Num`; objects become `Map`, with keys sorted.

- [ ] **Step 1: Write failing tests.** Load each fixture and assert:
  - `parse_incoming(auth_required) == AuthRequired { ha_version: "2026.11.0" }`
  - `decode_compressed(add)` yields `Add { light.kitchen, state "on", attrs contain ("brightness", Num(255.0)) }`
  - `change` yields `Change { state: Some("off"), remove_attrs: ["brightness"] }`
  - `remove` yields `Remove`
  - `call_service(7, "light", "turn_on", "light.kitchen", &[])` equals the JSON `{"id":7,"type":"call_service","domain":"light","service":"turn_on","target":{"entity_id":"light.kitchen"},"service_data":{}}`, compared as `serde_json::Value`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ha): add websocket message types and compressed state decoding`
- [ ] **Step 6 (optional, 👤):** ask the owner to capture one real `subscribe_entities` frame (redacted) to add as a fixture.

### Task 1.4.2: Sans-io HA client (P1.4.2)

**Files:**
- Create: `crates/ha/src/client.rs`, `crates/ha/src/backoff.rs`

**Interfaces:**
- Consumes: `wire`, `compressed`, `Command`, `CommandId`.
- Produces:
  ```rust
  pub struct HaClientConfig { pub token: Token, pub source: SourceId, pub jitter_seed: u64 }
  pub struct Token(Box<str>);  impl Debug for Token { /* prints "Token(***)" */ }
  pub enum Input<'a> { Opened { now_ms: u64 }, Text { text: &'a str, now_ms: u64 }, Closed { now_ms: u64 },
                       Tick { now_ms: u64 }, Command { id: CommandId, cmd: &'a Command, now_ms: u64 } }
  #[derive(Default)] pub struct Outputs { pub send: Vec<String>, pub diffs: Vec<EntityDiff>, pub snapshot_complete: bool,
                       pub results: Vec<(CommandId, CommandOutcome)>, pub state: Option<ConnectionState>,
                       pub open_socket_at_ms: Option<u64>, pub close_socket: bool, pub core_config: Option<HaCoreConfig> }
  impl Outputs { pub fn clear(&mut self); }
  pub struct HaClient { .. }
  impl HaClient { pub fn new(cfg: HaClientConfig) -> Self; pub fn start(&mut self, now_ms: u64, out: &mut Outputs); pub fn handle(&mut self, input: Input<'_>, out: &mut Outputs); }
  pub struct Backoff { .. } impl Backoff { pub fn new(seed: u64) -> Self; pub fn next_delay_ms(&mut self) -> u64; pub fn reset(&mut self); }
  ```
- **Flow:**
  1. `start` → `open_socket_at_ms = now`.
  2. `Opened` → state `Connecting`.
  3. `AuthRequired` → send `auth`.
  4. `AuthOk` → send `subscribe_entities` (id 1 of this session) and `get_config`; state `Connected`; backoff reset.
  5. The first event on the subscription is a full `a` map. Before it, a session-local `resync = true` makes the client emit a synthetic replacement: the core treats `snapshot_complete` as "replace everything with what was added".
  6. `Command` while not `Connected` → an immediate `CommandOutcome::Err { code: "not_connected" }`.
  7. `AuthInvalid` → state `AuthFailed`, no reconnect.
  8. `Closed` → state `Reconnecting { attempt, retry_in_ms }`, `open_socket_at_ms = now + delay`; every pending command resolves to `Err { code: "disconnected" }`.
  9. `Tick` → a ping every 30 s; 2 unanswered pings → `close_socket = true`.

- [ ] **Step 1: Write failing table-driven tests.**
  - `happy_path_auth_subscribe_config`
  - `auth_invalid_no_reconnect`
  - `close_triggers_backoff_1s_2s_4s_capped_30s`: seeded jitter; assert each delay is within ±20 % of 1000, 2000, 4000 … 30000
  - `backoff_resets_after_auth_ok`
  - `command_while_disconnected_errors`
  - `pending_commands_fail_on_close`
  - `missed_pongs_close_socket`
  - `first_event_marks_snapshot_complete`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.** Jitter uses a tiny xorshift seeded from `jitter_seed`; no `rand` dependency.
- [ ] **Step 4: Run them, plus the wasm check for `floorlight-ha`.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ha): add sans-io client state machine with reconnect backoff and keepalive`

### Task 1.4.3: Mock HA server (P1.4.3)

**Files:**
- Create: `crates/testkit/src/{mock_ha.rs, scenario.rs, noise.rs}`

**Interfaces:**
- Produces:
  ```rust
  pub struct Scenario { pub token: String, pub ha_version: String, pub entities: Vec<MockEntity>, pub faults: Faults, pub noise: Option<NoiseTraffic> }
  pub struct MockEntity { pub entity_id: String, pub state: String, pub attributes: serde_json::Map<String, serde_json::Value> }
  #[derive(Default)] pub struct Faults { pub bad_auth: bool, pub drop_after_frames: Option<u32>, pub delay_ms: u64, pub reject_services: Vec<String> /* domains */ }
  pub struct NoiseTraffic { pub changes_per_sec: u32, pub entity_prefix: String /* e.g. "sensor.noise_" */, pub entity_count: u32 }
  pub struct MockHa;  impl MockHa { pub fn start(s: Scenario) -> MockHaHandle; }
  pub struct MockHaHandle { pub url: String /* ws://127.0.0.1:<port>/api/websocket */ }
  impl MockHaHandle { pub fn set_state(&self, entity_id: &str, state: &str); pub fn service_calls(&self) -> Vec<ServiceCall>; pub fn kick_clients(&self); }
  impl Drop for MockHaHandle { /* shuts down its thread */ }
  pub struct ServiceCall { pub domain: String, pub service: String, pub entity_id: String, pub data: serde_json::Value }
  ```
- **Behaviour:**
  - The handle owns its own thread with a tokio runtime, so tests stay synchronous.
  - `light.turn_on` / `turn_off` / `toggle` and `switch.*` mutate the state, then emit a `c` diff.
  - Rejected domains get `result success=false code="home_assistant_error"`.

- [ ] **Step 1: Write failing tests** in `crates/testkit/tests/mock_ha.rs`, using raw `tungstenite` as the client:
  - `auth_and_subscribe_returns_entities`
  - `turn_on_mutates_and_emits_change`
  - `bad_auth_sends_auth_invalid`
  - `reject_service_returns_error`
  - `drop_after_closes_socket`
  - `noise_emits_roughly_n_per_second`: 50/s over 2 s → between 80 and 120 events
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `test(testkit): add scriptable mock Home Assistant websocket server`

### Task 1.4.4: Native I/O thread and HA transport (P1.4.4)

**Files:**
- Create: `crates/ha/src/tokio_transport.rs` (feature `tokio`), `crates/core/src/core.rs`, `crates/app/src/io_thread.rs`
- Test: `crates/app/tests/ha_integration.rs`

**Interfaces:**
- Produces in `floorlight_core::core`:
  ```rust
  pub struct Core { .. }  // owns EntityCache (authoritative) + list of client sinks
  impl Core { pub fn new() -> Self;
      pub fn on_ha(&mut self, out: &floorlight_ha::Outputs) -> Vec<ServerMsg>;   // Snapshot on snapshot_complete, else EntityDelta; ConnectionState; CommandResult
      pub fn on_client(&mut self, msg: ClientMsg) -> Option<(CommandId, Command)>; }  // to forward into HaClient
  ```
  **Note:** `core` must not depend on `ha`. So `on_ha` takes a protocol-level struct `HaEvents { diffs, snapshot_complete, results, state }`, and the I/O thread converts `ha::Outputs` into it. Make this adjustment in the implementation and keep the signature otherwise.
- Produces in `floorlight_app::io_thread`:
  ```rust
  pub struct IoConfig { pub ha_url: String, pub token: Token, pub ca_file: Option<PathBuf> }
  pub fn spawn_io_thread(cfg: IoConfig, server: ServerEnd) -> std::thread::JoinHandle<()>;
  ```
  The thread runs a tokio `current_thread` runtime with a `select!` over:
  - socket frames
  - a `Notify` for UI messages (its `Waker` impl calls `notify_one`)
  - a tick interval of 1 s
  - the reconnect timer

  TLS: `rustls` plus `rustls-platform-verifier`. If a `ca_file` is given, a root store with that CA is added.

- [ ] **Step 1: Write failing integration tests against `MockHa`.**
  - `connects_and_receives_snapshot`: the client end sees `ConnectionState(Connected)`, then a `Snapshot` with 3 entities, within 2 s.
  - `toggle_roundtrip_confirms`: send a `Command` for `light.demo` via the `ClientEnd`; the mock records the service call; a `CommandResult Ok` and an `EntityDelta` with "on" arrive.
  - `drop_then_resync`: `kick_clients()` → `Reconnecting` → `Connected` → a new `Snapshot`.
  - `bad_auth_reports_auth_failed_once`: exactly one `AuthFailed`, and no reconnect attempt within 3 s (the mock counts connections ≤ 1).
  - Review focus 3, `pending_command_reverted_on_disconnect`: a replica driven by the client end, command pending, `kick_clients()` → `replica.view` returns to the confirmed state on `Reconnecting`.
- [ ] **Step 2: Run them.** `cargo test -p floorlight-app --test ha_integration`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): run HA client on tokio I/O thread wired to core via in-process transport`

### Task 1.4.5: Paths and credentials (P1.4.5)

**Files:**
- Create: `crates/app/src/{paths.rs, credentials.rs}`

**Interfaces:**
- Produces:
  ```rust
  pub struct Paths { pub config_dir: PathBuf, pub houses_dir: PathBuf, pub cache_dir: PathBuf, pub backups_dir: PathBuf }
  impl Paths { pub fn resolve() -> Result<Self, PathsError>; pub fn with_root(root: &Path) -> Self /* tests */; }
  pub struct Credentials { pub ha_token: Token }
  pub fn load_credentials(path: &Path) -> Result<Credentials, CredentialsError>;
  pub enum CredentialsError { Missing(PathBuf), InsecurePermissions { path: PathBuf, mode: u32 }, Parse(String) }
  ```
  `InsecurePermissions` displays: "credentials file {path} has mode {mode:o}; run `chmod 600 {path}`".
- [ ] **Step 1: Write failing tests.**
  - `rejects_0644`
  - `accepts_0600_and_parses_token`
  - `missing_file_error_names_path`
  - `with_root_layout`: subdirectories `floorlight/houses`, …
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.** `etcetera::choose_app_strategy` with app name `floorlight`; mode checks under `#[cfg(unix)]`.
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): add XDG path resolution and 0600-enforced credentials loading`

### Task 1.5.1: House schema v1 (P1.5.1) · branch `wp/1.5-house`

**Files:**
- Create: `crates/house/src/{model.rs, io.rs}`, `examples/houses/minimal.ron`, `xtask/src/gen_house.rs`

**Interfaces:**
- Produces: the types from SPEC §10.1, plus these id and helper types:
  ```rust
  pub struct NodeId(pub Box<str>);  pub struct WallId(pub Box<str>);  pub struct OpeningId(pub Box<str>);
  pub struct RoomId(pub Box<str>);  pub struct ObjectId(pub Box<str>);  pub struct FloorId(pub Box<str>);
  pub enum OpeningKind { Door, Window }  pub enum Hinge { Left, Right }  pub enum Swing { Inward, Outward }
  pub enum ObjectKind { Box, Cylinder, Preset(Box<str>), Lamp(LampKind), Sensor(SensorKind), Server }
  pub enum LampKind { Ceiling, Pendant, FloorLamp, TableLamp, Spot, LedStrip, Generic }
  pub enum SensorKind { Climate, Contact, Presence, Generic }
  pub struct Fov { pub h_deg: f32, pub range_m: f32 }
  pub enum Units { Metric, Imperial }
  pub const SCHEMA_VERSION: u32 = 1;
  pub fn from_ron_str(s: &str) -> Result<House, HouseError>;   // parse + validate + migrate
  pub fn to_ron_string(h: &House) -> String;                  // ron::ser::PrettyConfig, stable field order
  #[cfg(feature = "fs")] pub fn load(path: &Path) -> Result<House, HouseError>;
  #[cfg(feature = "fs")] pub fn save(path: &Path, h: &House) -> Result<(), HouseError>;  // temp + rename
  pub enum HouseError { Parse(String), UnsupportedSchema { found: u32 }, Invalid { id: Box<str>, reason: Box<str> }, Io(String) }
  ```
  Entity references in the file use `Entity("light.x")`, which maps to `EntityRef { source: SourceId(0), .. }`.
- [ ] **Step 1: Write failing tests.**
  - `minimal_roundtrip_is_byte_stable`: `to_ron_string(from_ron_str(f)) == to_ron_string(from_ron_str(to_ron_string(...)))`
  - `unknown_schema_errors`: `schema: 99` → `UnsupportedSchema { found: 99 }`
  - Review focus 4: `degenerate_wall_errors`: `from == to` → `Invalid { id: "w1", .. }`
  - `missing_node_errors`
  - `save_is_atomic`: a pre-existing file is preserved if serialisation is forced to fail through a test hook
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement the model, validation and io.**
- [ ] **Step 4: Implement `cargo xtask gen-bench-house`.**
  - Seed 42; 2 floors; 10×8 grid of rooms (3–5 m); about 200 walls; 300 objects (40 lamps, 60 sensors, 200 furniture); 150 unique entity ids (`light.bench_N`, `sensor.bench_N`).
  - It writes `examples/houses/bench.ron`, and the generated file is committed.
  - Run `cargo xtask gen-bench-house && git diff --stat`. Expected: the file is created; a second run gives no diff (deterministic).
- [ ] **Step 5: Run the tests and the wasm check (without `fs`).** Expected: PASS.
- [ ] **Step 6: Commit.** `feat(house): add RON house schema v1 with validation, atomic save and bench fixture`

### Task 1.5.2: Wall extrusion with mitered joins (P1.5.2)

**Files:**
- Create: `crates/house/src/{graph.rs, walls.rs, mesh.rs}`

**Interfaces:**
- Produces:
  ```rust
  pub struct Mesh { pub positions: Vec<[f32; 3]>, pub normals: Vec<[f32; 3]>, pub wall_index: Vec<u32>, pub indices: Vec<u32> }
  pub struct WallMesh { pub mesh: Mesh, pub walls: Vec<(WallId, std::ops::Range<u32> /* index range */)> }
  pub fn wall_footprints(floor: &Floor) -> Result<Vec<(WallId, Vec<glam::Vec2>)>, GeometryError>;  // CCW polygons, non-overlapping
  pub fn build_wall_mesh(floor: &Floor) -> Result<WallMesh, GeometryError>;
  pub enum GeometryError { InvalidOpening { id: Box<str> }, DegenerateWall { id: Box<str> } }
  ```
- **Miter algorithm:**
  - For each node, sort the incident walls by angle.
  - For each pair of angularly adjacent walls, intersect the left offset line of one with the right offset line of the next, which gives the shared corner point.
  - Special cases:
    - a node with one wall: square end cap
    - two walls that are nearly collinear (< 1°): use the perpendicular
    - a miter longer than 3× thickness: bevel instead
  - Each wall footprint consists of the two end corners at each end, plus the node centre when the node has ≥ 3 walls, so that no hole remains.
  - The wall height defaults to the floor height. Extrude to side quads plus a top cap.
  - Every vertex carries `wall_index`, which the cutaway in phase 2 uses.

- [ ] **Step 1: Write failing tests.**
  - `single_wall_is_box`: 8 corners, area = len × thickness
  - `l_corner_has_no_gap_or_overlap`: the union area of the footprints equals the sum of their areas (no overlap), within 1e-4; the outer corner is at the expected point
  - `t_and_cross_junctions_cover_center`
  - `proptest_random_orthogonal_graphs`: no NaN; every footprint is CCW and simple; Σ area within 1 % of Σ(len × t) − Σ junction corrections (computed by the test as the polygon union area via a simple grid rasterisation at 1 cm)
  - `bench_house_builds_fast`: `#[ignore]`d timing test, run in the bench job; asserts < 50 ms in release
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): extrude walls with mitered junction footprints`

### Task 1.5.3: Openings (P1.5.3)

**Files:**
- Create: `crates/house/src/openings.rs`
- Modify: `walls.rs`, so that openings split the wall's side quads

**Interfaces:**
- Produces:
  ```rust
  pub struct OpeningPivot { pub id: OpeningId, pub hinge_pos: glam::Vec3, pub axis: glam::Vec3, pub width: f32, pub height: f32, pub sill: f32, pub kind: OpeningKind, pub swing: Swing }
  pub fn opening_pivots(floor: &Floor) -> Result<Vec<OpeningPivot>, GeometryError>;
  ```
- **Wall split:** along the wall axis the wall is cut into segments `[0, o1.start]`, `[o1.start, o1.end]` and so on. Each opening segment emits:
  - a sill part (0 → sill)
  - a lintel part (sill + height → wall height)
  - the reveal faces

- [ ] **Step 1: Write failing tests.**
  - `window_creates_hole_with_sill_and_lintel`: a ray through the hole's centre hits nothing; above and below it hits
  - `two_openings_on_one_wall`
  - `opening_wider_than_wall_errors`
  - `overlapping_openings_error`
  - `pivot_left_inward_door`: hinge position at the wall's start side; axis +Z
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): cut door and window openings and expose hinge pivots`

### Task 1.5.4: Floors, ceilings, edges (P1.5.4)

**Files:**
- Create: `crates/house/src/{floors.rs, edges.rs}`

**Interfaces:**
- Produces:
  ```rust
  pub struct FloorMeshes { pub floor: Mesh, pub ceiling_shadow_only: Mesh }
  pub fn build_floor_meshes(floor: &Floor) -> FloorMeshes;   // earcut per room boundary; ceiling = union outline of walls' outer footprint at floor.height
  pub fn feature_edges(mesh: &Mesh, angle_deg: f32) -> Vec<[glam::Vec3; 2]>;
  pub struct HouseGeometry { pub floors: Vec<(FloorId, WallMesh, FloorMeshes, Vec<[glam::Vec3; 2]>)>, pub pivots: Vec<OpeningPivot> }
  pub fn build_geometry(house: &House) -> Result<HouseGeometry, GeometryError>;
  ```
- [ ] **Step 1: Write failing tests.**
  - `l_room_area`: an L-shaped room of 6×4 with a 2×2 cut → the triangle area sum is 20 ± 1e-4
  - `cube_has_12_feature_edges`
  - `coplanar_split_faces_produce_no_edge`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.** Use `earcut` 0.4; the edge welding tolerance is 1e-4 m.
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(house): triangulate room floors, add shadow-only ceilings and feature edges`

### Task 1.2.1: Frame and latency metrics (P1.2.1) · branch `wp/1.2-metrics`

**Files:**
- Create: `crates/core/src/metrics.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct FrameStats { /* [u32; 401]: 0.25 ms buckets 0..100 ms + overflow */ }
  impl FrameStats { pub fn new() -> Self; pub fn record_ms(&mut self, ms: f32); pub fn percentile(&self, p: f32) -> f32; pub fn count(&self) -> u64; pub fn reset(&mut self); }
  pub struct LatencyProbe { pub input_to_present: FrameStats, pub ws_to_present: FrameStats }
  impl LatencyProbe { pub fn mark_input(&mut self, now_us: u64); pub fn mark_ws(&mut self, now_us: u64); pub fn on_present(&mut self, now_us: u64); }  // earliest pending mark wins, cleared on present
  pub struct StartupMarks { pub process_start_us: u64, pub first_frame_us: Option<u64>, pub first_state_us: Option<u64> }
  ```
- [ ] **Step 1: Write failing tests.**
  - `p95_of_uniform_1_to_100`: 1..=100 ms → p95 within ±0.25 of 95
  - `overflow_counts`
  - `latency_uses_earliest_mark_and_clears`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(core): add allocation-free frame histogram and latency probes`

### Task 1.2.2: Memory measurement (P1.2.2)

**Files:**
- Create: `crates/app/src/mem.rs`, `crates/render/src/mem.rs`

**Interfaces:**
- Produces:
  - `pub fn rss_bytes() -> Option<u64>` (app). Linux: `/proc/self/statm` field 2 × page size (4096 assumed; read `getconf PAGESIZE` once at startup via `std::process::Command`, or just use 4096 on x86_64/aarch64). macOS: `ps -o rss= -p <pid>` × 1024, called at most once per second (no libc dependency).
  - `pub struct GpuMemTracker` (render): `fn on_create(&self, bytes: u64)`, `fn on_drop(&self, bytes: u64)`, `fn total(&self) -> u64` on an `AtomicU64`. Plus wrappers `TrackedBuffer` / `TrackedTexture` that report on creation and on `Drop`.
- [ ] **Step 1: Write failing tests.**
  - `rss_is_some_on_supported_os`, with `#[cfg(any(target_os = "linux", target_os = "macos"))]`
  - `tracker_sums_and_subtracts`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app,render): add RSS reader and GPU allocation tracker`

### Task 1.6.2: GPU context with Pi limits (P1.6.2) · branch `wp/1.6-render`

**Files:**
- Create: `crates/render/src/{gpu.rs, limits.rs}`

**Interfaces:**
- Produces:
  ```rust
  pub fn pi_limits() -> wgpu::Limits;          // downlevel_defaults() with max_texture_dimension_2d = 2048, max_inter_stage_shader_variables = 15 (field name per wgpu 30)
  pub fn cap_limits(adapter: &wgpu::Limits) -> wgpu::Limits;   // field-wise min(adapter, pi_limits()) for every "max_*", max(...) for every "min_*_alignment"
  pub struct GpuOptions { pub backends: wgpu::Backends, pub msaa: u32 /* 4 */, pub force_fallback: bool }
  pub struct GpuContext { pub instance: wgpu::Instance, pub adapter: wgpu::Adapter, pub device: wgpu::Device, pub queue: wgpu::Queue,
                          pub index_u32: bool, pub msaa: u32, pub mem: std::sync::Arc<GpuMemTracker>, pub info: wgpu::AdapterInfo }
  impl GpuContext { pub async fn new(opts: GpuOptions, compatible_surface: Option<&wgpu::Surface<'_>>) -> Result<Self, GpuError>;
                    pub async fn headless(opts: GpuOptions) -> Result<Self, GpuError>; }
  ```
  - `msaa` is lowered to 1 when the adapter's format features don't allow 4× for the surface format.
  - Backend preference: the `WGPU_BACKEND` env var if set. Otherwise the primary backends, falling back to GL when adapter or device creation fails.
- [ ] **Step 1: Write failing tests.**
  - `cap_limits_takes_minimum`: synthetic adapter limits 8192 → 2048; 1024 → 1024
  - `headless_context_on_ci`: `pollster::block_on(GpuContext::headless(..))` is ok; `info.backend` logged. `pollster` is a dev-dependency only, covered by addendum 1.
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.** Check the exact `wgpu::Limits` field names against the wgpu 30 docs.
- [ ] **Step 4: Run them on lavapipe.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(render): add GPU context with Pi-capped limits, index and MSAA detection`

### Task 1.6.3: Pipelines (P1.6.3)

**Files:**
- Create: `crates/render/src/{scene.rs, pipelines/{blocks.rs, walls.rs, edges.rs}, shaders/{blocks.wgsl, walls.wgsl, edges.wgsl}}`, `crates/render/src/lib.rs` (`Renderer`)

**Interfaces:**
- Consumes: `HouseGeometry` (Task 1.5.4), `GpuContext`.
- Produces:
  ```rust
  #[repr(C)] #[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
  pub struct BlockInstance { pub model: [[f32; 4]; 4], pub color: [f32; 4], pub emissive: [f32; 4] }   // bytemuck is already a wgpu dep
  pub struct Palette { pub background: [f32; 4], pub wall: [f32; 4], pub floor: [f32; 4], pub block: [f32; 4], pub edge: [f32; 4], pub emissive_off: [f32; 4] }
  impl Palette { pub fn blueprint_dark_placeholder() -> Self; }
  pub struct CameraUniform { pub view_proj: [[f32; 4]; 4], pub eye: [f32; 4] }
  pub struct SceneHandles { pub instance_of: std::collections::HashMap<ObjectId, u32> }
  pub struct Renderer { .. }
  impl Renderer {
      pub fn new(gpu: &GpuContext, color_format: wgpu::TextureFormat, size: (u32, u32), palette: Palette) -> Self;
      pub fn resize(&mut self, gpu: &GpuContext, size: (u32, u32));       // 0×0 → no-op, stays valid
      pub fn set_house(&mut self, gpu: &GpuContext, geo: &HouseGeometry, objects: &[(ObjectId, BlockInstance)]) -> SceneHandles;
      pub fn update_instances(&mut self, gpu: &GpuContext, changes: &[(u32, BlockInstance)]);   // queue.write_buffer per contiguous run, no alloc
      pub fn render(&mut self, gpu: &GpuContext, target: &wgpu::TextureView, camera: &CameraUniform) -> wgpu::CommandBuffer;
      pub fn draw_calls_last_frame(&self) -> u32;
  }
  ```
- **Shading:** `color.rgb * (0.55 + 0.45 * max(dot(n, key), 0))` with key = normalize(0.4, 0.3, 0.86), plus `emissive.rgb * emissive.a`.
- **Edges:** screen-space quads, 1.5 px wide, two triangles per segment expanded in the vertex shader, using instancing over a segment buffer.
- **Index handling:** when `!gpu.index_u32`, convert to u16. If a mesh has more than 65 535 vertices, split it into chunks at wall-range boundaries.

- [ ] **Step 1: Write a failing test.** `bench_house_draw_calls_at_most_8`, headless, renders one frame of `bench.ron`; asserts `draw_calls_last_frame() <= 8`.
- [ ] **Step 2: Run it.** Expected: FAIL.
- [ ] **Step 3: Implement the pipelines and shaders.**
- [ ] **Step 4: Run it.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(render): add instanced block, wall and edge pipelines with flat blueprint shading`

### Task 1.6.4: Headless snapshots (P1.6.4)

**Files:**
- Create: `crates/render/src/offscreen.rs`, `crates/render/tests/snapshots.rs`, `crates/render/tests/snapshots/*.png`

**Interfaces:**
- Produces: `pub fn render_offscreen(gpu: &GpuContext, renderer: &mut Renderer, camera: &CameraUniform, size: (u32, u32)) -> image::RgbaImage;` (`image` is a dev-dependency of render, behind the feature `offscreen`).
- **Compare rule:** a pixel differs if any channel differs by more than 8. The test fails if more than 2 % of pixels differ. On failure it writes `target/snapshots/<name>.{actual,diff}.png`. `UPDATE_SNAPSHOTS=1` overwrites the stored PNGs.
- [ ] **Step 1: Write the failing tests.** `minimal_iso_800x600` and `bench_iso_800x600`. The camera is fixed: yaw 45°, pitch 55°, framing the house bounds.
- [ ] **Step 2: Run them.** Expected: FAIL (no reference images).
- [ ] **Step 3: Implement, then create the references.**
  - Generate the references with `UPDATE_SNAPSHOTS=1` **inside Docker/lavapipe**, so the CI references match.
  - Inspect the PNGs visually and attach them to the PR for 👤.
- [ ] **Step 4: Run without the env var.** Expected: PASS.
- [ ] **Step 5: Commit.** `test(render): add headless lavapipe snapshot tests`

### Task 1.6.5: Camera and gestures (P1.6.5) · 👤

**Files:**
- Create: `crates/render/src/camera.rs`, `crates/ui/src/gesture.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct Aabb { pub min: glam::Vec3, pub max: glam::Vec3 }
  pub struct Ray { pub origin: glam::Vec3, pub dir: glam::Vec3 }
  pub struct OrbitCamera { pub target: glam::Vec3, pub yaw_deg: f32, pub pitch_deg: f32, pub distance: f32, bounds: Aabb, /* velocities */ }
  impl OrbitCamera {
      pub const PITCH_MIN_DEG: f32 = 20.0; pub const PITCH_MAX_DEG: f32 = 89.0; pub const INERTIA_TAU_MS: f32 = 100.0;
      pub fn framing(bounds: Aabb) -> Self;
      pub fn orbit(&mut self, dx_px: f32, dy_px: f32);   pub fn pan(&mut self, dx_px: f32, dy_px: f32, viewport: glam::Vec2);
      pub fn zoom(&mut self, factor: f32, focus_px: glam::Vec2, viewport: glam::Vec2);
      pub fn release(&mut self);                           // start inertia from last velocity
      pub fn update(&mut self, dt_ms: f32) -> bool;       // true while still moving (> 0.01 px/frame equivalent)
      pub fn uniform(&self, aspect: f32) -> CameraUniform; pub fn ray(&self, px: glam::Vec2, viewport: glam::Vec2) -> Ray;
  }
  pub enum Gesture { Tap(glam::Vec2), LongPress(glam::Vec2), DoubleTap(glam::Vec2), Orbit(glam::Vec2), Pan(glam::Vec2), Zoom { factor: f32, center: glam::Vec2 }, Release }
  pub struct GestureRecognizer { .. }
  impl GestureRecognizer { pub const TAP_SLOP_PX: f32 = 8.0; pub const LONG_PRESS_MS: u64 = 400;
      pub fn on_pointer(&mut self, ev: PointerEvent, now_ms: u64, out: &mut Vec<Gesture>);
      pub fn poll(&mut self, now_ms: u64, out: &mut Vec<Gesture>); }  // emits LongPress on timeout
  pub enum PointerEvent { Down { id: u64, pos: glam::Vec2, button: PointerButton }, Move { id: u64, pos: glam::Vec2 }, Up { id: u64, pos: glam::Vec2 }, Wheel { delta: f32, pos: glam::Vec2 }, Cancel { id: u64 } }
  pub enum PointerButton { Primary, Secondary, Middle, Touch }
  ```
  - **Mapping:**
    - 1 pointer, primary or touch: drag = Orbit
    - secondary or middle, or 2 touches: drag = Pan
    - 2-touch distance change = Zoom
    - wheel = Zoom(1.1^delta)
  - The app shell converts winit events into `PointerEvent`; that is not part of the `ui` tests.
- [ ] **Step 1: Write failing tests.**
  - `pitch_clamped`
  - `zoom_clamped_to_bounds`
  - `inertia_settles_within_400ms`: after `release`, `update(16)` returns false by 400 ms
  - `small_move_is_tap`: move 7 px → Tap
  - `move_9px_is_orbit_not_tap`
  - `hold_400ms_is_long_press`
  - `two_touches_pinch_is_zoom`
  - `right_drag_is_pan`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(render,ui): add orbit camera with inertia and pointer gesture recognizer`
- [ ] **Step 6 (👤):** after Task 1.6.1 exists, ask the owner to judge the feel on the Mac trackpad and mouse. Tune the constants only on their feedback.

### Task 1.6.6: Picking (P1.6.6)

**Files:**
- Create: `crates/render/src/pick.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct PickSet { .. }
  impl PickSet { pub fn new() -> Self; pub fn set(&mut self, items: &[(ObjectId, glam::Mat4 /* unit cube → world */)]); pub fn pick(&self, ray: &Ray) -> Option<(ObjectId, f32)>; }
  ```
  Ray–OBB test by transforming the ray with the inverse model matrix, then a slab test against the unit cube.
- [ ] **Step 1: Write failing tests.**
  - `hits_rotated_box`
  - `nearest_of_two`
  - `miss_returns_none`
  - `ray_inside_box_hits_at_zero`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(render): add CPU ray-OBB picking`

### Task 1.6.1: App shell and render on demand (P1.6.1)

**Files:**
- Create: `crates/app/src/{main.rs, args.rs, state.rs, shell.rs}`

**Interfaces:**
- Consumes: `Replica`, `ClientEnd`, `Renderer`, `OrbitCamera`, `GestureRecognizer`, `PickSet`, `spawn_io_thread`, `load_credentials`, `house::load`.
- Produces:
  ```rust
  pub struct Args { pub house: Option<PathBuf>, pub bench: Option<BenchScenario>, pub role: Role, pub ha_url: Option<String> }
  pub fn parse_args(it: impl Iterator<Item = String>) -> Result<Args, String>;   // --house, --bench idle|orbit|toggle|startup, --role standalone, --ha-url
  pub enum Role { Standalone }
  /// Platform-independent app logic, testable without winit/GPU:
  pub struct AppState { pub replica: Replica, pub camera: OrbitCamera, pub picks: PickSet, .. }
  impl AppState {
      pub fn on_server_msgs(&mut self, end: &ClientEnd, now_ms: u64) -> bool;          // drained ≥1 → true if anything visible became dirty
      pub fn on_gesture(&mut self, g: Gesture, viewport: glam::Vec2, end: &ClientEnd, now_ms: u64) -> bool;
      pub fn frame(&mut self, now_ms: u64, dt_ms: f32, changes: &mut Vec<(u32, BlockInstance)>) -> FrameNeeds;  // ticks replica, camera, builds instance changes for dirty keys
  }
  pub struct FrameNeeds { pub keep_animating: bool }
  ```
  - `shell.rs` implements `winit::application::ApplicationHandler<UserEvent>` with `enum UserEvent { Wake }`.
  - The I/O `Waker` wraps an `EventLoopProxy<UserEvent>`.
  - `request_redraw` is called only when:
    - `on_server_msgs` or `on_gesture` returns true
    - the previous frame returned `keep_animating`
    - a resize happens
  - The surface is configured with `PresentMode::AutoVsync`.
  - On `SurfaceError::Lost` or `Outdated`: reconfigure and request one redraw. On `Timeout`: skip the frame. On a 0×0 size: do nothing until restored.
- [ ] **Step 1: Write failing tests** (in `state.rs`, no GPU):
  - `no_messages_no_redraw`: `on_server_msgs` with an empty channel → false
  - `idle_frame_does_not_request_more`: after inertia has settled, `frame().keep_animating == false`
  - `parse_args_rejects_unknown_flag`
  - Review focus 5, `zero_size_resize_is_noop`: `Shell::handle_resize((0, 0))` returns without touching the surface. Extract it as a pure function `fn surface_action(size, last) -> SurfaceAction`.
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them, then a manual check.**
  - `cargo run -p floorlight-app -- --house examples/houses/minimal.ron --ha-url ws://127.0.0.1:8123/api/websocket`: a window shows the house.
  - The CPU in Activity Monitor or top stays near 0 when idle.
- [ ] **Step 5: Commit.** `feat(app): add winit shell with render-on-demand loop and platform-free app state`

### Task 1.6.7: egui, HUD and i18n (P1.6.7)

**Files:**
- Create: `crates/ui/src/{hud.rs, i18n.rs}`, `crates/ui/i18n/en/main.ftl`, `crates/ui/i18n/de/main.ftl`

**Interfaces:**
- Produces:
  ```rust
  pub struct I18n { .. }  impl I18n { pub fn new(lang: &str) -> Self /* "de" | "en", fallback en */; pub fn t(&self, key: &str) -> std::borrow::Cow<'_, str>; }
  pub fn connection_banner(ui: &egui::Context, i18n: &I18n, state: ConnectionState);
  pub struct DebugHud { pub visible: bool } impl DebugHud { pub fn show(&self, ctx: &egui::Context, stats: &FrameStats, rss: Option<u64>, gpu_bytes: u64); }
  ```
  - FTL keys: `conn-connecting`, `conn-reconnecting = Reconnecting (attempt { $attempt }) …`, `conn-auth-failed`, `conn-disconnected`, `hud-fps`, `hud-p95`, `hud-ram`, `hud-gpu`.
  - The `.ftl` files are embedded with `include_str!`.
- [ ] **Step 1: Write failing tests.**
  - `de_and_en_have_same_keys`: parse both resources and compare their key sets
  - `missing_key_falls_back_to_key_name`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.** Wire egui-wgpu and egui-winit into the shell: the egui pass runs after the 3D pass, and F3 toggles the HUD.
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(ui): add egui HUD, connection banner and Fluent localisation foundation`

### Task 1.2.3: Bench runner and budget checker (P1.2.3)

**Files:**
- Create: `crates/app/src/bench.rs`, `xtask/src/{bench.rs, budget.rs}`, `budgets.toml`, `target`-ignored `bench-baseline/` (stored as a CI artifact)

**Interfaces:**
- Produces:
  ```rust
  // app: --bench <scenario> drives synthetic PointerEvents and writes JSON to $FLOORLIGHT_BENCH_OUT then exits
  #[derive(Serialize, Deserialize)] pub struct BenchReport { pub scenario: String, pub venue: String, pub backend: String, pub resolution: (u32, u32),
      pub frames: u64, pub frame_p50_ms: f32, pub frame_p95_ms: f32, pub frame_p99_ms: f32,
      pub input_to_present_p95_ms: Option<f32>, pub ws_to_present_p95_ms: Option<f32>,
      pub idle_frames: Option<u64>, pub cpu_percent: Option<f32>, pub rss_mb: f32, pub gpu_mb: f32, pub startup_ms: Option<f32> }
  ```
  - **Scenarios:**
    - `idle`: 60 s with no input, using mock noise traffic on unbound entities
    - `orbit`: 10 s of continuous orbit at 1 px/ms
    - `toggle`: 100 taps on the lamp, 300 ms apart
    - `startup`: exit after the first frame
  - **`cargo xtask bench --scenario <s> --venue <v> [--house examples/houses/bench.ron] [--size 1920x1080]`:**
    - starts `MockHa` in-process with the bench entity set
    - spawns the release `floorlight` binary with `FLOORLIGHT_HA_URL`, a token and a temp credentials file
    - measures child CPU time via `/proc/<pid>/stat` (Linux) or `ps -o time=` (macOS)
    - merges the result into the report
  - **`cargo xtask budget-check --venue <v> [--baseline <dir>]`:**
    - reads `budgets.toml` and the reports
    - in `mode = "relative"` venues, compares against the baseline (fail on > 20 % regression)
    - prints a table; non-zero exit on failure

  `budgets.toml` (SPEC §7):
  ```toml
  [venue.zimaboard]   # absolute
  tap_to_present_p95_ms = 20.0
  ws_to_present_p95_ms = 20.0
  orbit_frame_p95_ms = 16.7     # at 1920x1080
  idle_frames = 0
  idle_cpu_percent = 2.0
  rss_mb = 250
  startup_ms = 2000
  [venue.pi5]  # unverified until hardware
  tap_to_present_p95_ms = 33.0
  ws_to_present_p95_ms = 33.0
  orbit_frame_p95_ms = 33.0
  idle_frames = 0
  idle_cpu_percent = 2.0
  rss_mb = 250
  startup_ms = 3000
  [venue.pi4]
  tap_to_present_p95_ms = 50.0
  ws_to_present_p95_ms = 50.0
  orbit_frame_p95_ms = 33.0     # at 1280x720
  idle_frames = 0
  idle_cpu_percent = 2.0
  rss_mb = 250
  startup_ms = 6000
  [venue.lavapipe]
  mode = "relative"
  regression_pct = 20
  [venue.mac]
  mode = "report-only"
  [global]
  rss_max_mb = 500
  binary_mb = 40
  ```
  For the `idle` scenario, `idle_frames = 0` assumes the noise targets only unbound entities. The bound-sensor variant comes in P4.1.2.
- [ ] **Step 1: Write failing tests.**
  - `budget_check_fails_on_exceeded_value`: unit test with a synthetic report
  - `relative_mode_allows_19pct_fails_21pct`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them, then end to end.**
  - `cargo xtask bench --scenario idle --venue mac && cargo xtask budget-check --venue mac`: a report is printed.
- [ ] **Step 5: Wire CI.**
  - Add a `lavapipe` bench job to `ci.yml`. It runs the `orbit` and `idle` scenarios at 800×600 and stores the baseline from `main` as an artifact (`actions/upload-artifact`, retrieved with `dawidd6/action-download-artifact`).
  - Add a binary-size check: release `strip`ped `floorlight` ≤ 40 MB.
- [ ] **Step 6: Commit.** `feat(xtask): add bench scenarios, budget checker and CI regression gate`

### Task 1.1.6: ZimaBoard runner (P1.1.6) · 👤 🧪

**Files:**
- Create: `docs/dev/zimaboard-runner.md`, `.github/workflows/bench.yml`

- [ ] **Step 1: Write the runner guide.**
  - Create a dedicated `gh-runner` user (no sudo).
  - Install `mesa-vulkan-drivers` and `intel-media-va-driver`.
  - Register the runner with labels `self-hosted,linux,x64,gpu-intel` and run it as a service.
  - Benchmarks need a display: either a headless GPU device used for offscreen rendering at 1920×1080, or `cage` on a dummy HDMI plug. Document both; the default is offscreen.
- [ ] **Step 2: Write `bench.yml`.**
  - The `if:` guard is exactly `github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository`.
  - `runs-on: [self-hosted, linux, gpu-intel]`.
  - Runs all four scenarios with `--venue zimaboard`, then `budget-check --venue zimaboard`, and uploads the reports.
- [ ] **Step 3: Commit.** `ci: add ZimaBoard self-hosted GPU benchmark workflow`
- [ ] **Step 4 (👤):** the owner installs the runner and triggers `workflow_dispatch`. Expected: the job runs; budgets may still fail before the slice is done.

### Task 1.7.1: Vertical slice (P1.7.1) · branch `wp/1.7-slice` · 👤 🧪

**Files:**
- Modify: `crates/app/src/state.rs`, `examples/houses/minimal.ron` (lamp object `lamp1`, `Lamp(FloorLamp)`, `entity: Some(Entity("light.demo"))`)
- Test: `crates/app/tests/slice.rs`

**Interfaces:**
- Consumes: everything above.
- Adds to `AppState`:
  - `object_entity: HashMap<ObjectId, EntityRef>`
  - `instance_of: HashMap<ObjectId, u32>`
  - on `Gesture::Tap`: ray → pick → entity → `toggle_light` → `ClientEnd::send(replica.command(..))` → return true
  - in `frame()`: `replica.drain_dirty` → for each key, map back to its instances and push `BlockInstance` with `emissive = light_emissive(view)`
- `pub fn light_emissive(state: &EntityState) -> [f32; 4]`:
  - "on": rgb from `rgb_color` if present, else warm white (1.0, 0.82, 0.48); alpha = brightness / 255, or 1.0
  - otherwise `[0, 0, 0, 0]`

- [ ] **Step 1: Write failing tests** (with `MockHa`, `AppState`, and the offscreen renderer on lavapipe):
  ```rust
  #[test] fn tap_shows_lamp_on_in_next_frame() {
      // mock: light.demo "off", delay_ms = 200 (HA confirmation arrives late)
      // tap at lamp's projected centre → frame() → render_offscreen → pixel at lamp centre has emissive tint (R > G > B, brightness > off-pixel + 40)
      // assert mock has not yet confirmed (service_calls().len() == 1 but replica pending) → proves optimistic
  }
  #[test] fn confirmation_does_not_flicker() { /* after 300 ms drain server msgs; frame(); pixel unchanged (± tolerance); drain_dirty empty */ }
  #[test] fn rejected_service_reverts_within_one_frame() { /* reject_services = ["light"] → after CommandResult Err drained, next frame pixel back to off */ }
  #[test] fn drag_does_not_toggle() { /* pointer down, move 20 px, up → no service call */ }
  ```
- [ ] **Step 2: Run them.** `cargo test -p floorlight-app --test slice`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them.** Expected: PASS.
- [ ] **Step 5: Run the bench.**
  - `cargo xtask bench --scenario toggle --venue mac`: report `input_to_present_p95_ms`.
  - On the ZimaBoard via `bench.yml`: ≤ 20 ms (🧪).
- [ ] **Step 6: Commit.** `feat(app): vertical slice – tap a lamp, optimistic next-frame update, HA reconciliation`
- [ ] **Step 7 (👤):** hand over these instructions to the owner:
  1. Create `~/.config/floorlight/credentials.toml` (0600) with a long-lived token.
  2. Run `cargo run --release -p floorlight-app -- --house <their copy of minimal.ron with a real light id> --ha-url ws(s)://…`.
  3. Tap the lamp and report back.

### Task 1.7.2: Allocation and soak checks (P1.7.2)

**Files:**
- Create: `crates/app/tests/alloc_orbit.rs` (dhat), `crates/app/tests/soak.rs` (`#[ignore]`, run in nightly)

- [ ] **Step 1: Write the tests.**
  - `steady_orbit_render_path_zero_alloc`:
    - headless `AppState` and `Renderer`
    - 60 warm-up frames of `Orbit`
    - then a dhat snapshot, 300 more frames, and the assertion `total_blocks_delta == 0`, with egui disabled (`hud.visible = false`, no overlays yet)
  - `soak_10min_heap_growth_below_1mb`:
    - egui on, continuous orbit and toggles every 2 s
    - sample the dhat `curr_bytes` every 30 s
    - assert last − first < 1 MiB
- [ ] **Step 2: Run them.** `cargo test -p floorlight-app --test alloc_orbit` (soak: `-- --ignored`). Expected: PASS. If they fail, fix the allocations; do not relax the test.
- [ ] **Step 3: Add the soak to `nightly.yml` and commit.** `test(app): enforce zero render-path allocations and bounded heap in soak`

### Task 1.7.3: Phase 1 budget report (P1.7.3) · 👤 🧪

- [ ] **Step 1: Collect the reports.**
  - Docker/lavapipe: `cargo xtask docker-test` plus `bench`
  - Mac: `bench --venue mac`
  - ZimaBoard: the latest `bench.yml` artifacts
- [ ] **Step 2: Write `docs/perf/phase-1.md`.**
  - One table per venue: scenario × metric, budget, value, ✅/❌.
  - Binary size.
  - For every ❌: the cause hypothesis and a plan.
  - Pi columns say "unverified – no hardware".
- [ ] **Step 3: Commit and hand over.**
  - Commit: `docs(perf): add phase 1 budget report`
  - 👤 The owner reviews it, and the phase 1 PRs are merged.

---

## Execution order (dependencies)

```
1.1.1 → 1.1.2 → {1.1.3, 1.1.4} → 1.1.5
1.1.2 → 1.3.1 → 1.3.2 → {1.3.3, 1.3.4}
1.3.1 → 1.4.1 → {1.4.2, 1.4.3} → 1.4.4 ;  1.1.2 → 1.4.5
1.3.1 → 1.5.1 → 1.5.2 → {1.5.3, 1.5.4}
1.1.2 → 1.2.1, 1.2.2
1.1.2 → 1.6.2 → 1.6.3 (needs 1.5.4) → {1.6.4, 1.6.5, 1.6.6}
{1.3.4, 1.4.4, 1.6.5, 1.6.6} → 1.6.1 → 1.6.7 → 1.2.3 → 1.1.6
→ 1.7.1 → 1.7.2 → 1.7.3
```
