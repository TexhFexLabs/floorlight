# 0044. Floor views v2: lifted floors, faded hidden markers, earlier cutaway, wall end caps
- Status: Accepted (owner decision, 2026-12-01, after preview 4)
- Date: 2026-12-01
- Decided by: Owner (lifted floors and faded markers, cutaway angle tuned at a preview); Claude (numbers, mechanism)
- Supersedes: the "all floors, unchanged" part of [0018](0018-wall-cutaway-and-floor-views.md) and its cutaway threshold. The rest of 0018 stays.

## Context
In "All floors" every floor is drawn at its real elevation. The upper floor's slab sits directly on the walls of the floor below, so the eye cannot see into the lower floor. Lamp markers and callouts of every floor are drawn at full strength, so the user cannot tell whether a lamp is upstairs or downstairs.

The owner also wants the automatic cutaway to lower more walls ("140° instead of 120°"). In Auto mode, where a lowered wall meets a high one at a mitred corner, the user sees into the open mitre and through the wall.

## Decision
- [U] **Lifted floors in "All":** in `FloorView::Normal { active: None }`, floor *i* gets `z_offset = i × ALL_FLOORS_GAP_M` (start value 0.5 m, tuned at the preview). The change from and to "All" animates with the floor switch (300 ms). The exploded view is unchanged.
- [U] **Hidden markers fade:** in "All" (and in the exploded view), a marker or callout whose anchor is under a visible slab of a higher floor, seen from the camera, is drawn at `HIDDEN_ALPHA` (start value 0.35) and 85 % size. Its drop line and halo fade with it. Hover, selection and an open panel bring it back to full strength.
  - [C] The test is a CPU ray from the eye to the anchor against the room polygons of the higher floors, at their lifted z. It runs only when the camera, the view or the house changes, never per frame, and its results go into a reused buffer. It lives in `floorlight-render/src/views.rs` (pure maths, wasm-clean).
- [U] **Earlier cutaway:** `CUTAWAY_DOT` moves from 0.2 (a wall drops inside about ±78° of its outward normal) to about −0.1 (about ±96°). The exact value is set at preview 6 against the owner's house.
- [C] **Wall end caps:** the wall mesh gets an end-cap quad on every mitre and every free end, on the wall's own slot. When both walls of a corner are high, the caps lie inside the solid and cannot be seen. When one wall is lowered, the high wall's cap closes the cut. The feature-edge pass gets the cap's outline, so the cut reads as a clean line.

## Rationale
- A small gap shows the layering with no transparency (design U8).
- Fading by occlusion answers "upstairs or downstairs" without extra labels.
- Caps fix the see-through corner at the source. They cost a few triangles per wall, and the mesh still rebuilds only on an edit.

## Consequences
- Tests:
  - `views.rs`: `all_floors_are_lifted`, `marker_under_upper_slab_is_hidden`, `marker_beside_upper_slab_is_not`, `cutaway_dot_lowers_wider_arc`
  - `house` mesh: `mitre_has_end_cap`, `free_end_has_end_cap`
  - render snapshots (Metal and lavapipe)
- The overlay layer gets an alpha and scale per marker from the view (no new pipeline).
- The orbit budget must still hold (the occlusion test runs only on camera change and is bounded by markers × rooms on upper floors).
