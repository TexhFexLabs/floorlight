# 0020. Camera and gestures
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Claude (lead dev, open to objection); touch/mouse equivalence by Owner

## Context
Touch comes first, but mouse and keyboard must be fully equivalent [U]. Camera motion must feel smooth on a Pi.

## Options considered
- [C] **Standard orbit-camera mapping** (chosen). No alternatives are recorded in the sources.

## Decision
- [C] Gestures:

  | Action | Touch | Mouse |
  |---|---|---|
  | Orbit | 1 finger | left button drag |
  | Pan | 2 fingers | right or middle button drag |
  | Zoom | pinch | wheel |

- [C] Tilt is clamped to 20°–89°, and zoom is clamped to the house bounds.
- [C] Inertia uses exponential damping (~300 ms). It counts as a running animation for render on demand.
- [C] A double tap on a room floor runs an animated focus on that room. A double tap outside returns to the floor view.
- [C] Saved views are stored in the house file: a home view per floor plus named views.

## Rationale
The clamps prevent disorienting views, and inertia makes touch feel natural.

## Consequences
- Orbit frame time is measured with `--bench orbit` (see 0024).
- Gestures stay unproven until touch hardware exists (owner checkpoint).
- Kiosk idle returns to the home view (see 0029).
