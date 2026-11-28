# 0036. Scope of the per-frame allocation rule
- Status: Accepted by Claude under the owner's delegation (2026-11-28); open to objection
- Date: 2026-11-28
- Decided by: Claude [C]
- Refines: SPEC §8.3 "Allocation rule" (no other ADR changes)

## Context
SPEC §8.3 says the 3D render path, the core and the replica make zero heap allocations per frame in a steady orbit, checked by a dhat test. The P1.7.2 dhat test (`crates/app/tests/alloc_orbit.rs`) measures two scopes over 300 steady orbit frames of the reference scene:

| Scope | Allocations (MacBook M4 Pro, Metal) |
|---|---|
| floorlight code: input → `AppState` (camera, replica tick, instance changes) → camera uniform → instance upload | **0** |
| the same plus recording and submitting the wgpu frame (`create_command_encoder`, render pass, `submit`, `poll`) | 21 300 (≈ 71 per frame) |

The remaining allocations happen inside wgpu (command encoder and pass bookkeeping, resource tracking). floorlight cannot remove them without patching wgpu.

## Options considered
- **Rule covers floorlight's code; wgpu's internals are measured and bounded by the soak test** (chosen).
- Keep the literal rule: impossible with wgpu 30 on any backend.
- Pool command encoders: wgpu has no API for reusing an encoder or pass.

## Decision
- The zero-allocation rule applies to floorlight's own per-frame code: the render path up to the wgpu calls (instance changes, uniforms, draw-list decisions), the core and the replica. `alloc_orbit.rs` asserts exactly 0 for this scope.
- Allocations inside wgpu are printed by the same test, so a jump is visible in the log. They must not accumulate: the 10-minute soak (`soak.rs`, egui on, orbit plus a toggle every 2 s) asserts live-heap growth below 1 MiB.
- wgpu allocations are short-lived and freed every frame; they are not a lock and do not touch the render path's determinism.

## Consequences
- SPEC §8.3 now reads "floorlight's render path" for the zero-allocation rule (ADR 0036).
- On a wgpu upgrade (P7.8.1), compare the printed per-frame count with this ADR.
