# 0016. Importers: Sweet Home 3D in V1, RoomPlan later
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
- [P] Importing RoomPlan and Sweet Home 3D is an add-on to the own editor.
- The owner has a LiDAR iPhone/iPad.

## Options considered
- [U] **Sweet Home 3D in V1; RoomPlan after V1** (chosen).
- RoomPlan via USDZ with `openusd` 0.9: pure Rust, but untested on RoomPlan output, and it raises the MSRV to 1.96.
- RoomPlan via CapturedRoom JSON with `serde`: the lower-risk path (crate research).

## Decision
- [U] V1 imports Sweet Home 3D `.sh3`: walls, doors, windows, rooms, and furniture as boxes. It reads `Home.xml` with `zip` and `roxmltree` 0.21, behind the `import-sh3d` feature.
- [U] RoomPlan import comes in phase 7+. It starts with a spike on real scans, then implements USDZ via `openusd` plus CapturedRoom JSON.
- [U] The owner supplies real RoomPlan scans for testing.
- Importers implement the `Importer` trait (see 0027) and are native-only (not wasm32).

## Rationale
SH3D is an XML document in a zip, so it is low risk for V1. RoomPlan support in the Rust ecosystem is unproven.

## Consequences
- Adopting `openusd` requires a deliberate MSRV raise (see 0025).
- The spike decides between the USDZ and the JSON path, or both, before committing to `openusd`.
