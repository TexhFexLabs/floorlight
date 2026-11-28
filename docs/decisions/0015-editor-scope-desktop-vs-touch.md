# 0015. Editor scope: desktop vs touch
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
- [P] floorlight has its own floor-plan editor.
- Precise drawing needs a mouse, but a wall tablet sometimes needs small fixes.

## Options considered
- [U] **Full editor on desktop/Mac with a mouse, and a limited touch mode** (chosen): precision where it is practical, quick fixes on the wall.
- A full editor on touch: not chosen by the owner.

## Decision
- [U] On the desktop, the editor does the following:
  - draws walls with a thickness and clean joins
  - creates a room on a double tap inside a closed region
  - places openings with a hinge side and opening direction
  - manages floors
- [U] On touch and kiosk, editing is limited to moving objects and assigning entities, and it is PIN-protected.
- [C] Grid 10 cm (adjustable). Snapping goes to endpoints, walls and 15° angles, preferring right angles. Lengths are shown live and can be entered numerically.
- [C] The object library has primitives (box, cylinder) and multi-box presets: sofa, bed, table, kitchen, cabinet, TV, speaker, soundbar. Lamps and sensors are their own object kinds. Objects rotate, scale and move in 1 cm steps.
- [C] Entities are assigned through search by name, id or domain. Undo and redo are supported.
- [C] Editing rights: house edits need the `admin` role (see 0033). The touch-editor PIN is an extra local lock on top, so a wall kiosk that may edit is paired as `admin` and protected by a PIN.

## Rationale
Matching each editor mode to its input device keeps the touch mode safe and simple.

## Consequences
- Phase 7+ editor comfort: a roof (flat or gable), a wall view and a visual type designer.
- A PIN alone never grants edit rights to a `viewer` or `controller` device.
