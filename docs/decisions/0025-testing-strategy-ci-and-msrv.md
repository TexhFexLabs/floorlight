# 0025. Testing strategy, CI and MSRV
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Owner, Claude (see bullets)

## Context
- There is no Pi or touch hardware.
- The repo is private until V1, which limits GitHub Actions minutes, and macOS runners count 10×.
- Rendering and HA behaviour must still be tested automatically.

## Options considered
- [C] **Mock HA WebSocket server crate** (chosen) vs testing against a live HA: deterministic, with scripted faults.
- [C] **Headless render snapshots via lavapipe with a tolerance** (chosen).
- [C] ZimaBoard runner only on `main` (Round 9) vs **also on PRs from in-repo branches** (chosen, Consistency pass): the repo is private, so there are no forks yet. It **never** runs fork PRs, for security.

## Decision
- Unit tests per crate. [C] Property tests (`proptest`) cover wall extrusion, openings and room detection.
- [C] Mock HA integration tests cover:
  - auth success and failure
  - subscribe diffs
  - `call_service` success, error and timeout
  - disconnect and resync
  - optimistic revert
- Hub tests with mock clients cover pairing, roles and revision conflicts.
- [C] Render snapshots use `image`, with `insta` for metadata.
- [C] A dhat test asserts zero allocations per frame in a steady orbit for the render path, core and replica. A 10-minute soak test checks that the egui heap doesn't grow (see 0006).
- [U] MSRV 1.95 (the egui floor). It is raised deliberately and recorded in the CHANGELOG. CI tests MSRV and stable.
- CI matrix:
  - Linux x86_64 (full)
  - aarch64 (cross-build + tests under QEMU or cross)
  - macOS (on `main` and nightly only, for minute cost)
  - wasm32 build
  - ZimaBoard self-hosted runner: absolute budgets and heavy Linux jobs, on pushes to `main`, on PRs from in-repo branches and on manual dispatch
- [C] `cargo deny` checks licences and advisories.

## Rationale
- The mocks and lavapipe make CI independent of real HA and GPUs.
- The runner restrictions protect self-hosted hardware.

## Consequences
- `openusd` (MSRV 1.96) needs an MSRV raise when RoomPlan lands (see 0016).
- Owner checkpoints cover what CI can't: optics, interaction, touch, Pi performance.
- Once the repo is public, fork PRs get only GitHub-hosted jobs.
