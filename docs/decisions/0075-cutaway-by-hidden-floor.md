# 0075. Cutaway: facades by the side they face, inside walls by the floor they hide
- Status: Accepted (owner request 2026-12-13 after testing 1.3.0-rc.2 on his flat: "some walls stay up although I look at them from the front, some go down although I look at them from behind; research how it is done perfectly")
- Date: 2026-12-13
- Decided by: Owner (the walls must follow the view); Claude (cause, rule, numbers)
- Supersedes: in [ADR 0063](0063-wall-outlines-cutaway-chains-validator.md) the chain rule "one decision per collinear chain" where a chain mixes facades and inside walls, and the rule "an inside chain stays high in Auto unless it blocks the sight line to the focus"; the facing test, its arc and hysteresis (0044, 0063) stay

## Context
On the owner's flat (1.3.0-rc.2) the cutaway was wrong in two ways, both visible in the wall data:

1. **Mixed chains.** `wall_chains` joins collinear walls through a T node. A line that is a facade on one part and an inside wall on the other (the bedroom's south wall continuing as the living room's north facade; the hall's west facade continuing as the bathroom/hall wall) became one chain. The whole chain then took the facade's decision with the outward normal of its longest wall: seen from the north the bedroom's back wall dropped ("open although seen from behind"), seen from the west the hall/living wall stayed up and hid the living room.
2. **Facades on a terrace.** The outward side came from "a point just off the wall lies in no room"; a terrace polygon (outdoor or not) on the outside made both sides "in a room", and the node-centroid fallback picked the wrong side. In the owner's file the terrace had also lost its `outdoor` flag (an old build saved it without), so those facades counted as inside walls.
3. **Inside walls stayed up** unless the single sight line from the eye to the camera focus crossed them, so an inside wall across the view hid the room behind it whenever the focus was elsewhere ("closed although seen from the front").

How others do it: dollhouse viewers and life-sim games cut the walls between the camera and the rooms it looks into and keep the walls behind and the walls seen edge-on. What decides is how much of a room's floor a wall hides, not which way it faces.

## Decision
- [C] **Outward side:** the side without an indoor room is outside; only if neither or both sides have an indoor room do outdoor rooms decide, then the node centroid. A facade on a terrace faces the terrace.
- [C] **Chains by kind:** each collinear chain is split into its inside walls (one chain) and its facades (one chain per outward side). Facades along one line still drop as one piece (ADR 0063).
- [C] **Inside walls by hidden floor:** a wall of height H seen from an eye at height E above its floor and at distance d from its line hides the floor behind it up to d · H / (E − H) across the wall (infinite when the eye is not above the wall). An inside chain drops when that depth exceeds **1.0 m** and rises again below **0.7 m** (hysteresis), or when it blocks the sight line to the focus as before. Seen edge-on (small d) or from high above (large E) inside walls stay up and keep the rooms readable; seen across at an orbit angle they drop.
- [C] Facades keep the facing test of ADR 0044/0063 unchanged.
- [C] Allocation-free as before (the chain sums gain the longest wall's height and base).

## Consequences
- On the owner's flat, with the terrace marked "Outdoor" in the editor, every wall line has one kind; the rules above give back walls up, front walls down, and inside walls down only when they hide part of a room.
- With the terrace not marked outdoor, its two facades count as inside walls: they drop by the hidden-floor rule instead of the facing test. The owner is asked to switch the terrace to "Outdoor".
- Top-down views look as before; low orbit angles open more inside walls than 1.3.0-rc.2.
- Tests: `a_facade_on_a_terrace_faces_the_terrace`, `facade_and_inside_wall_never_share_a_chain`, `inside_walls_drop_when_they_hide_the_room_behind`, `inside_walls_do_not_flicker`.
