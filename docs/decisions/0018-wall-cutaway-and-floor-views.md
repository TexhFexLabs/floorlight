# 0018. Wall cutaway and floor views
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (cutaway, floor modes, exploded view); Claude (exploded-view details)

## Context
Walls block the view into rooms, and multi-floor houses hide the lower floors. The user must see devices without fighting the geometry.

## Options considered
- [U] **Cutaway**: walls facing the camera drop to a ~30 cm plinth, with a short animation (chosen). Toggles force all walls high or all walls low.
- [U] **Active floor mode**: floors above are hidden and floors below are dimmed (chosen).
- [U] **Exploded view** that stacks all floors: the owner added this on top of the active-floor mode.

## Decision
- [U] Cutaway is the default wall behaviour, with an all-high / all-low toggle.
- [U] The active floor is shown, floors above are hidden, and floors below appear as a dimmed silhouette.
- [U] An exploded view stacks all floors.
- [C] In the exploded view, walls are forced low and only "important" overlays show.

## Rationale
The plinth keeps the room outlines visible without hiding devices. The exploded view gives a whole-house overview.

## Consequences
- Cutaway and floor switches are animations. They count as "running" for render on demand (see 0003).
- Overlay density interacts with the exploded view (see 0021).
