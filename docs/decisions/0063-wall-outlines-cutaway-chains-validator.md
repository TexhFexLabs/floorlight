# 0063. Wall outlines from the footprint union, cutaway per wall chain, house validator
- Status: Accepted (owner decisions E4 A and E5 A, 2026-12-12, "lege los"; E3 B: no preview stop)
- Date: 2026-12-12
- Decided by: Owner (clean wall outlines, cutaway per collinear chain, calmer interior walls, an editor validator, house files unchanged); Claude (mechanism, numbers)
- Supersedes: the "derive feature edges" bullet of [ADR 0013](0013-house-model-wall-graph-floors-no-roof.md) for walls and floors; the per-wall cutaway decision of [ADR 0018](0018-wall-cutaway-and-floor-views.md) and [ADR 0044](0044-floor-views-v2.md) (the drop arc of 0044 stays); the edge mesh without joint caps of P8.9.1

## Context
The owner found the 3D model "subdivided": lines that do not fit together, fake vertical lines on flat facades, partition walls that "make no sense", and walls that jump while orbiting. The audit of 1.2.3 found:

- Feature edges came from mesh creases welded only by identical endpoints. `extrude_side` splits a long face at the sill and lintel heights of its own wall, so where two collinear walls meet and only one has openings the split edges have no partner and are drawn as boundary lines (on the owner's house at two nodes). Top-cap edges along walls with openings were drawn twice; at 0.5 alpha the duplicates looked darker.
- A collinear thickness step (0.3 → 0.12 m) left the step faces out of the edge mesh (they are joints), so the hole showed a busy set of boundary lines.
- Floor outlines followed the room polygons on the wall centre lines, with a stray line across every doorway; a terrace polygon overlapping a bedroom z-fought with its slab.
- The cutaway decided per wall segment, so one facade stood half high, half low; interior walls fell back to the floor's node centroid and jumped while orbiting.
- Nothing warned about crossing walls, a node lying inside a wall without a split, or an outdoor polygon overlapping a room (the owner's house has the last two).

## Decision
- [U] **Wall outlines from the merged outline (E4 A).** The wall meshes stay per wall (picking, cutaway, room light); the edges are built separately:
  - [C] every directed footprint edge goes onto its 2D support line; shared edges of neighbouring footprints run opposite and cancel (signed 1-D coverage per elementary interval), so the rest is the boundary of the footprint union, with thickness steps and T stems closing cleanly. No polygon library: footprints never overlap by construction; overlapping walls are a data error the validator reports. `i_overlay` (pre-approved by E12) is therefore not added.
  - [C] Per boundary piece: a bottom line (broken where a door reaches the floor) and a top line at its wall's height; a vertical at every boundary corner turning more than 30°, carrying both walls (`edge_tags2`), so it stays while either wall is high; a step where wall heights differ; the jambs, sills, lintels and reveal corners of each opening.
  - [C] Everything is merged per 3D support line and wall chain (`outline::merge_segments`, 1-D interval union, proptest), so no line is drawn twice and collinear pieces never leave a seam.
- [C] **Floor outlines** are the room polygons minus what lies in a wall footprint: no line along a wall (that is the wall's bottom line) and none across a doorway. Outdoor outlines also leave out what lies in an indoor room.
- [C] **Terrace z-fight:** outdoor slabs sit 2 cm below the floor elevation (`OUTDOOR_DROP_M`); where a terrace polygon overlaps a room the room's slab wins.
- [U] **Cutaway per collinear wall chain (E5 A).** [C] `wall_chains`: at every node each wall continues into its most opposite partner when the two deviate from straight by less than 15° (the two walls of a straight degree-2 node, the through pair of a T). One decision per chain, from its length-weighted centre and the outward normal of its longest wall.
- [C] **No jumping:** a high chain drops above dot −0.1 (the arc of ADR 0044, unchanged); a low chain rises only below −0.26 (hysteresis 0.16).
- [U] **Calmer interior walls (E5 A).** [C] A chain with indoor rooms on both sides stays high in Auto unless the sight line from the eye to the camera focus crosses it below its top (margin 0.1 m at its ends, 0.4 m while low), or the mode is "all low".
- [U] **Validator, house files unchanged (E5 A).** [C] `floorlight_house::validate_house` returns structured findings with ids and a point: `CrossingWalls`, `NodeOnWall`, `OverlappingRooms`, `ZeroLengthWall`, `DuplicateWall`, `UnknownNode` (problems) and `CollinearMerge` (a suggestion). No schema change; the editor shows them (UI strand).
- [C] Door swings and window glazing are drawn as outline symbols too ([ADR 0064](0064-lines-and-lamp-look.md)).

## Consequences
- Flat facades show one line per edge; the reported fake verticals are gone (checked locally on the owner's house: the only verticals at collinear nodes are the two real 0.3 → 0.12 m steps). The bench house draws noticeably fewer lines.
- On the owner's house the validator reports one node on a wall and one terrace overlapping a room; the terrace no longer z-fights.
- A wall chain lowers as a whole, so a long facade with a corner far away now drops or stays in one piece; interior walls stay up in top-down views and drop only when they hide the focus.
- Snapshots changed on purpose (Metal locally; lavapipe regenerated in a Linux container).
