# 0006. Sans-io core, client replica and threading
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
- The same core must run in-process (standalone, hub+app), behind a hub, and partly in wasm32.
- A tap must show its result in the next frame, and idle must draw 0 frames (see 0024).
- HA can deliver a steady stream of small changes, for example power readings.

## Options considered
- [U] **Embedded core with the hub as a role** (Approach A, Round 13), with a client replica fed by protocol messages (chosen).
- The UI talking to HA directly: ruled out ("The UI never talks to HA directly").

## Decision
- [P] Local entity cache, optimistic UI.
- [C] The domain logic is sans-io:
  - `floorlight-core`: house model, entity cache, mapping, optimistic state machine, history ring buffers
  - `floorlight-ha`: the HA protocol state machine, with transports behind features
- [C] The UI holds a **client replica**. It consumes `protocol::ServerMsg` deltas and emits `protocol::ClientMsg` commands, over an in-process channel or over WebSocket.
- [C] Native threads:
  - **main thread**: winit, egui and render, with no locks in the render path
  - **I/O thread**: tokio `current_thread` runtime running the HA WebSocket, the hub server, and `ureq` in `spawn_blocking`
- [C] Channels:
  - I/O → UI: lock-free, with an `EventLoopProxy` wake-up
  - UI → I/O: non-blocking `try_send`
- [C] On the web, everything runs on one thread.
- [C] **Allocation rule:**
  - the 3D render path, the core and the replica make zero heap allocations per frame in a steady orbit (dhat test)
  - egui may allocate per frame, but the steady-state heap must not grow (10-minute soak test)
- [C] **Redraw policy under live HA traffic:**
  - an entity change redraws only if it is bound to something visible: the current floor, a visible overlay, an open panel or the open dashboard page
  - all changes that arrive before a frame are coalesced into that frame
  - continuously changing numeric values (power, signal strength) refresh at most once per second
  - state flips (on/off, open/closed, playing/paused) are never throttled, so the next-frame rule applies to them

## Rationale
- Sans-io keeps the core portable to wasm32 and testable against mocks.
- Scoping the zero-allocation rule to the code paths we control keeps it enforceable with egui.
- Coalescing and throttling keep idle near zero without delaying visible state flips.

## Consequences
- Only the core holds HA credentials. Hub clients never see the HA token (see 0008).
- All crates are prefixed `floorlight-` [C].
- The idle benchmark runs with realistic recorded noise traffic (see 0024).
