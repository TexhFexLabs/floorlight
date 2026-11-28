# Phase 1 – Foundation and vertical slice

Goal: a buildable, measured, CI-checked workspace, where tapping one lamp block in 3D switches a real or mock HA light and the change is visible in the next frame.

Legend: size **S** ≤ ½ day · **M** ≈ 1–2 days · **L** ≈ 3–5 days of agent work · 🧪 = needs a real-hardware test · 👤 = owner checkpoint (look, feel, hardware, or an action only the owner can take)

Step-level plan: [details/phase-1-foundation-steps.md](details/phase-1-foundation-steps.md)

---

## WP1.1 Repository and CI · branch `wp/1.1-repo-ci`

### P1.1.1 Initial commit · S
- **Goal:** the bootstrap commit required by brief §7. **This is the only direct commit to `main`.**
- **Crates:** none (workspace root only).
- **Accept:**
  - The commit contains `LICENSE-MIT`, `LICENSE-APACHE`, `README.md` (says "early stage"), `.gitignore`, `rust-toolchain.toml` (channel `stable`, components `rustfmt` and `clippy`, targets `wasm32-unknown-unknown` and `aarch64-unknown-linux-gnu`), an empty-members `Cargo.toml` workspace, `docs/` (SPEC, ADRs, plan) and `CLAUDE.md`.
  - `.gitignore` covers `target/`, `.env*`, `credentials*.toml`, `*.local.*`, `/houses-private/` and `.DS_Store`.
  - `cargo locate-project --workspace` succeeds. `cargo metadata` needs at least one member, so it is checked from P1.1.2 on.
  - A `gitleaks` scan (or a grep for `eyJ`/`token`) finds no secrets.
- **Deps:** —

### P1.1.2 Workspace skeleton · S
- **Goal:** all crates from SPEC §8.1 exist with workspace-level lints and dependency pins.
- **Crates:** all (`floorlight-{core,ha,protocol,house,render,ui,sources,hub,app,web,testkit}`, plus `xtask`).
- **Accept:**
  - `cargo build --workspace` passes.
  - `cargo check -p floorlight-core -p floorlight-ha -p floorlight-protocol -p floorlight-house -p floorlight-render -p floorlight-ui -p floorlight-sources --target wasm32-unknown-unknown` passes.
  - `[workspace.lints]` sets `unsafe_code = "deny"` (overridable per crate with a justification) and clippy `all` warn.
  - `rustfmt.toml` exists, and `deny.toml` allows only MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0 and MPL-2.0.
- **Deps:** P1.1.1

### P1.1.3 GitHub Actions CI · M
- **Goal:** CI as in SPEC §13.
- **Accept:**
  - PR workflow runs: `fmt --check`, `clippy --all-targets --all-features -D warnings`, `test --workspace`, MSRV 1.95, aarch64 cross-build plus tests (`cross`), a wasm32 check, and `cargo deny check`.
  - A macOS job runs only on `push: main` and nightly.
  - rust-cache is enabled.
  - The PR run is green and takes under 15 min.
  - A README badge is present.
- **Deps:** P1.1.2

### P1.1.4 Community files · S
- **Accept:**
  - `CONTRIBUTING.md` (covers commit rules, pre-commit commands and the ADR process), `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1), `SECURITY.md`, and `CHANGELOG.md` (Keep a Changelog, `[Unreleased]`) exist.
  - Issue templates exist for bug, feature, and hardware report (fields: device, GPU/driver, resolution, bench JSON).
  - A PR template has a checklist.
- **Deps:** P1.1.1

### P1.1.5 Local Docker test environment · S · 👤
- **Goal:** the owner runs the Linux CI suite on the Mac.
- **Accept:**
  - `docker/Dockerfile.ci` is Debian stable with Rust and `mesa-vulkan-drivers` (lavapipe).
  - `cargo xtask docker-test` runs fmt, clippy and test inside the container.
  - The README documents it.
  - 👤 The owner runs it once on the M4 Pro and reports the result.
- **Deps:** P1.1.3

### P1.1.6 ZimaBoard self-hosted runner · M · 👤 🧪
- **Goal:** real-GPU budget runs.
- **Accept:**
  - `docs/dev/zimaboard-runner.md` contains the setup steps (runner as a dedicated user, no sudo, labels `self-hosted, linux, x64, gpu-intel`).
  - `.github/workflows/bench.yml` triggers on `push: main`, on `pull_request` only when `github.event.pull_request.head.repo.full_name == github.repository`, and on `workflow_dispatch`.
  - The bench job uploads its JSON report as an artifact.
  - 👤 The owner installs the runner, and one manual dispatch is green.
- **Deps:** P1.1.3, P1.2.3

## WP1.2 Measurement tooling · branch `wp/1.2-metrics`

### P1.2.1 Frame and latency metrics · S
- **Crates:** core.
- **Accept:**
  - `FrameStats` keeps a fixed-bucket histogram (0.25 ms buckets up to 100 ms, plus overflow) and reports p50, p95 and p99 with no allocation after construction.
  - `LatencyProbe` records input→present and ws-receive→present samples.
  - `StartupMarks` stores process start, first frame and first state.
  - Unit tests cover percentiles on known distributions.
- **Deps:** P1.1.2

### P1.2.2 Memory measurement · S
- **Crates:** app (RSS; needs OS access, so not in sans-io core), render (GPU tracker).
- **Accept:**
  - `rss_bytes()` works on Linux (`/proc/self/statm`) and macOS (`mach_task_basic_info`), and returns `None` elsewhere.
  - `GpuMemTracker` sums the sizes of every buffer and texture created through the render crate's wrappers.
  - Tests check that the tracker sums create and drop events.
- **Deps:** P1.1.2

### P1.2.3 Bench runner and budget checker · M
- **Crates:** xtask, app (`--bench <scenario>` flag).
- **Accept:**
  - `cargo xtask bench --scenario {idle,orbit,toggle,startup} --venue <name>` launches the app against the mock HA and writes `target/bench/<scenario>.json`.
  - `budgets.toml` holds the SPEC §7 values per venue.
  - `cargo xtask budget-check` exits non-zero if any value exceeds its budget.
  - On lavapipe it runs in "relative" mode: it fails only on a regression of more than 20 % against the stored baseline.
- **Deps:** P1.2.1, P1.2.2, P1.4.3, P1.6.1

## WP1.3 Sans-io core and protocol · branch `wp/1.3-core`

### P1.3.1 Entity model and cache · M
- **Crates:** protocol (wire types `EntityRef`, `EntityState`, `AttrValue`, `EntityDiff`), core (`EntityCache`).
- **Accept:**
  - `EntityRef { source: SourceId, entity_id: EntityId }`.
  - `EntityCache::apply(EntityDiff)` handles add, change (`+`/`-`) and remove exactly as HA `subscribe_entities` defines them, and returns the set of changed refs.
  - The cache stores state, attributes, `last_changed` and `last_updated`.
  - Tests cover add, partial change, attribute removal, remove, and changes to unknown entities (ignored, with a warning).
- **Deps:** P1.1.2

### P1.3.2 Protocol messages · S
- **Crates:** protocol.
- **Accept:**
  - `PROTOCOL_VERSION: u16 = 1`.
  - `ServerMsg` has `Hello`, `Snapshot`, `EntityDelta`, `CommandResult`, `ConnectionState` and `HouseRevision`.
  - `ClientMsg` has `Hello`, `Command` and `SaveHouse`.
  - Postcard round-trip tests cover every variant.
  - The crate builds for wasm32.
- **Deps:** P1.3.1

### P1.3.3 Replica and optimistic commands · M
- **Crates:** core.
- **Accept:**
  - `Replica` applies `ServerMsg`. `Replica::command(Command, now)` returns a `CommandId`, applies the optimistic state at once, and marks the entity dirty.
  - A pending command is confirmed by a matching delta, or reverted by an error result or a 5 s timeout (`tick(now)`).
  - A foreign state change during pending is taken over and the pending command dropped.
  - Tests cover all four paths.
  - Zero allocations in `apply` for a known entity: a dhat test.
- **Deps:** P1.3.1, P1.3.2

### P1.3.4 In-process transport and wake hook · S
- **Crates:** core.
- **Accept:**
  - `trait Waker: Send + Sync { fn wake(&self); }`.
  - `InProcTransport` provides a bounded channel pair (capacity 1024).
  - A full UI→core queue returns `Err(Full)` and never blocks.
  - Tests check FIFO order and that a wake fires once per non-empty batch.
- **Deps:** P1.3.2

## WP1.4 Home Assistant client and mock · branch `wp/1.4-ha`

### P1.4.1 HA protocol types · M
- **Crates:** ha.
- **Accept:**
  - Serde types cover `auth_required`, `auth`, `auth_ok` and `auth_invalid`, plus `result`, `event`, `subscribe_entities` (compressed: `a`/`c`/`r`; fields `s`/`a`/`c`/`lc`/`lu`), `get_config`, `call_service` and `ping`/`pong`.
  - Fixture JSON files live in `crates/ha/tests/fixtures/` and decode losslessly.
  - Unknown fields are tolerated.
- **Deps:** P1.1.2

### P1.4.2 Sans-io HA client state machine · M
- **Crates:** ha.
- **Accept:**
  - `HaClient::handle_input(Input) -> Outputs` covers socket open, text frame, socket closed and tick. `Outputs` holds frames to send, `EntityDiff`s, `CommandResult`s and connection state.
  - Id allocation is monotonic.
  - The client subscribes after `auth_ok`, then sends `get_config`.
  - Reconnect backoff runs 1 s, 2 s, 4 s … up to 30 s with ±20 % jitter (seeded for tests).
  - After a reconnect it does a full resync (the snapshot replaces the cache).
  - Pings go out every 30 s; 2 missed pings mean a reconnect.
  - Tests are table-driven.
- **Deps:** P1.4.1, P1.3.1

### P1.4.3 Mock HA server · M
- **Crates:** testkit.
- **Accept:**
  - `MockHa::start(Scenario) -> MockHaHandle` gives a local `ws://127.0.0.1:<port>/api/websocket` with token auth and a scripted entity set.
  - `call_service light.turn_on/turn_off/toggle` and `switch.*` mutate state and emit diffs.
  - Faults: `drop_after(n)`, `delay(ms)`, `reject_service(domain)`, `bad_auth`.
  - `NoiseTraffic` replays N changes per second on unbound entities.
  - Integration tests use it.
- **Deps:** P1.4.1

### P1.4.4 Native I/O runtime and HA transport · M
- **Crates:** app, ha (feature `tokio`).
- **Accept:**
  - An I/O thread runs a tokio `current_thread` runtime with tokio-tungstenite, rustls, system roots and an optional `ca_file`.
  - It wires `HaClient` ↔ core ↔ `InProcTransport` ↔ UI waker.
  - Integration test against `MockHa`: connect, snapshot, toggle round trip, `drop_after` → reconnect → resync, `bad_auth` → `ConnectionState::AuthFailed` (no retry storm).
- **Deps:** P1.4.2, P1.4.3, P1.3.4

### P1.4.5 Paths and credentials · S
- **Crates:** app.
- **Accept:**
  - `Paths::resolve()` uses `etcetera` (XDG on Linux, native on macOS) for config, houses, cache and backups.
  - `Credentials::load(path)` refuses mode ≠ 0600 on Unix with an error naming the fix (`chmod 600 …`).
  - The TOML schema is `[home_assistant] token = "…"`.
  - Tests use tempdirs.
- **Deps:** P1.1.2

## WP1.5 House model and geometry · branch `wp/1.5-house`

### P1.5.1 House RON schema v1 · M
- **Crates:** house.
- **Accept:**
  - Types follow SPEC §10.1 (`House`, `Floor`, `Wall`, `Opening`, `Room`, `Object`, `View`; sensor `fov`).
  - `from_ron_str` / `to_ron_string` are always available.
- `load(path)` and `save(path)` sit behind the feature `fs` (wasm rule) and use an atomic write (temp file plus rename).
  - `schema` is checked, with a migration hook (`migrate(from, value)`).
  - Fixtures: `examples/houses/minimal.ron` (1 room, 1 lamp) and `bench.ron` (2 floors, ~200 walls, ~300 objects, ~150 entities; generated by `cargo xtask gen-bench-house`, deterministic seed).
  - Tests: round trip is byte-stable; an unknown schema gives a clear error.
- **Deps:** P1.3.1

### P1.5.2 Wall extrusion with joins · L
- **Crates:** house.
- **Accept:**
  - `build_wall_mesh(&Floor) -> WallMesh` (positions, normals, u16 or u32 indices, per-wall ranges).
  - Junctions with 2, 3 or 4 walls are joined without gaps or overlaps. A per-node miter algorithm gives each wall its own non-overlapping footprint, so per-wall ranges survive for cutaway and picking.
  - `i_overlay` is added only if this proves insufficient.
  - Proptest over random orthogonal and 45° graphs: no NaN, closed footprint, and footprint area ≈ Σ length × thickness − the overlap correction within 1 %.
  - `bench.ron` builds in under 50 ms on the M4 Pro.
- **Deps:** P1.5.1

### P1.5.3 Openings · M
- **Crates:** house.
- **Accept:**
  - Doors and windows cut rectangular holes through walls, with sill and lintel faces.
  - Overlapping or out-of-range openings return `GeometryError::InvalidOpening { id }`, which the editor shows.
  - Each opening reports its own pivot (hinge side and swing) for the animation in P2.1.3.
  - Tests cover a hole at the boundary, two openings on one wall, and an opening wider than the wall (error).
- **Deps:** P1.5.2

### P1.5.4 Floors, ceilings and edges · M
- **Crates:** house.
- **Accept:**
  - Room floors are triangulated with `earcut`.
  - A ceiling slab per floor is flagged `shadow_only`.
  - `feature_edges(mesh, angle_deg = 30.0)` extracts line segments for the outline pass.
  - Tests: a concave L-room triangulates with correct area; a cube gives 12 edges.
- **Deps:** P1.5.2

## WP1.6 Renderer and app shell · branch `wp/1.6-render`

### P1.6.1 App shell and render on demand · M
- **Crates:** app.
- **Accept:**
  - winit 0.30 `ApplicationHandler`.
  - `EventLoopProxy` user event `Wake` is triggered by the I/O thread's `Waker`.
  - A redraw is requested only when the replica or UI is dirty, on input, or while an animation is active.
  - The `--bench idle` scenario shows **0 frames over 60 s** and CPU under 2 % on the ZimaBoard (🧪) and the Mac.
  - CLI: a hand-rolled parser (no new dependency) for `--house <path>`, `--bench <scenario>` and `--role standalone` (the only value for now).
- **Deps:** P1.3.4, P1.4.4

### P1.6.2 GPU device setup with Pi limits · M
- **Crates:** render.
- **Accept:**
  - `GpuContext::new(surface_target, Options)` picks an adapter (prefers a discrete or integrated GPU, then GL fallback) and caps limits to `PI_LIMITS` (max 2048 texture, ≤ 15 inter-stage variables, …).
  - Index format is u16 unless `DownlevelFlags::FULL_DRAW_INDEX_UINT32` is present.
  - MSAA 4× with a fallback to 1 if unsupported.
  - Unit test: limit capping is the minimum of the adapter and Pi limits.
  - It runs headless on lavapipe in CI.
- **Deps:** P1.1.2

### P1.6.3 Block, wall and edge pipelines · L
- **Crates:** render.
- **Accept:**
  - The instanced box pipeline takes per-instance transform, colour and emissive values.
  - The wall mesh pipeline uses the same flat shading (a Lambert term from a fixed key light plus ambient).
  - The edge line pipeline draws lines 1.5 px wide (quads expanded in the vertex shader).
  - The placeholder palette lives in one `Palette` struct.
  - The bench house is drawn in at most 8 draw calls.
- **Deps:** P1.6.2, P1.5.4

### P1.6.4 Headless snapshot tests · M
- **Crates:** render, testkit.
- **Accept:**
  - `render_offscreen(scene, camera, size) -> RgbaImage`.
  - Snapshots of `minimal.ron` and `bench.ron` are compared per pixel, failing above a ΔE tolerance of 2 % of pixels.
  - Diffs are written to `target/snapshots/`.
  - The test runs in CI on lavapipe.
  - The update path is `UPDATE_SNAPSHOTS=1`.
- **Deps:** P1.6.3

### P1.6.5 Camera and gestures · M · 👤
- **Crates:** ui (input mapping), render (camera math).
- **Accept:**
  - `OrbitCamera` handles orbit, pan and zoom; tilt is clamped to 20°–89° and zoom to the house bounds.
  - Inertia uses exponential damping with τ ≈ 100 ms (settles in about 300 ms).
  - Input mapping: 1 finger or LMB = orbit, 2 fingers or RMB/MMB = pan, pinch or wheel = zoom.
  - A tap/drag threshold of 8 logical px.
  - Tests cover the clamps and that the damping converges.
  - 👤 The owner checks the feel on the Mac (trackpad and mouse).
- **Deps:** P1.6.3

### P1.6.6 Picking · S
- **Crates:** render.
- **Accept:**
  - `pick(ray, &PickSet) -> Option<ObjectId>` uses CPU ray–OBB tests and returns the nearest hit.
  - Tests cover a rotated box, nested boxes, and a miss.
- **Deps:** P1.6.3

### P1.6.7 egui integration, HUD and i18n foundation · S
- **Crates:** ui, app.
- **Accept:**
  - egui-wgpu and egui-winit 0.37 render after the 3D pass.
  - A connection banner reads `ConnectionState`.
  - A debug overlay (toggle F3) shows FPS, p95, RSS and GPU MB.
  - `fluent-bundle` is wired with `i18n/en/main.ftl` and `i18n/de/main.ftl`, plus a `t!("key")` macro.
  - A CI test fails when a key exists in only one language.
- **Deps:** P1.6.1, P1.2.1

## WP1.7 Vertical slice · branch `wp/1.7-slice`

### P1.7.1 Tap a lamp, see it in the next frame · M · 👤 🧪
- **Crates:** app, ui, render, core.
- **Accept:**
  - `minimal.ron` lamp bound to `light.demo`.
  - A tap with no drag picks the lamp, calls `Replica::command(Toggle)`, the replica updates and a redraw is requested. **The frame presented right after the input shows the new emissive state** (asserted by frame counter in an integration test with the mock).
  - The `call_service` round trip confirms the state; `reject_service` reverts it within 1 frame of the error.
  - Tap→present latency ≤ 20 ms p95 on the ZimaBoard (🧪 bench `toggle`).
  - 👤 The owner tries it against their real HA with a long-lived token.
- **Deps:** P1.6.5, P1.6.6, P1.6.7, P1.4.4

### P1.7.2 Allocation and soak checks · S
- **Crates:** render, app.
- **Accept:**
  - A dhat test: a steady orbit of 300 frames makes zero allocations in the render path, core and replica.
  - A 10-minute soak with egui overlays shows heap growth under 1 MB.
- **Deps:** P1.7.1

### P1.7.3 Phase 1 budget report · S · 👤 🧪
- **Accept:**
  - `docs/perf/phase-1.md` has tables for Docker/lavapipe (relative), the Mac and the ZimaBoard (absolute): idle, orbit, toggle, startup, RAM, binary size.
  - Each budget is marked pass or fail, and every failure has a stated plan.
  - 👤 The owner reviews it.
- **Deps:** P1.7.2, P1.1.6
