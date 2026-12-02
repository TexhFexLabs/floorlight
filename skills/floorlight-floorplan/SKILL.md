---
name: floorlight-floorplan
description: Turn a floor-plan image, photo, sketch or PDF page into a floorlight house file (.ron) - walls, doors, windows, rooms, lamps and furniture - and deliver it as a file to import or upload it to a floorlight hub through its REST API (PUT /api/house). Use when a floorlight user shares a floor plan and wants their home in floorlight, asks to "draw/build/recreate my flat/house in floorlight", or wants to change an existing floorlight .ron house file by hand. Not for general floorlight setup questions (use floorlight-help).
---

# Build a floorlight house from a floor plan

floorlight shows a home as a 3D model. A house is one RON text file. Your job: read the
user's plan, produce a **valid** house file that matches it, and deliver it.

Reference files (read them before writing the file):

| File | Contents |
|---|---|
| [format.md](format.md) | Every field, units, coordinate system, validation and geometry rules, error messages, a complete worked example |
| [presets.md](presets.md) | The furniture and device presets with default sizes, lamp/sensor looks |
| [delivery.md](delivery.md) | Import as a file, or upload via `PUT /api/house` (pairing, backup, status codes) |

Key facts to keep in mind: **metres everywhere**, **y points up** in the plan (flip image
coordinates), walls are **centre lines between nodes**, openings are placed by **offset along
the wall from its `from` node**, object ids are unique **in the whole house**.

## Method

1. **Collect inputs.** The image, the floor(s) it shows, and any known dimension. If the
   plan has no dimension text and the user gave none, **ask for one known length** (the
   longest outer wall is best). Only if the user cannot give one, estimate the scale from
   doors (interior door ≈ 0.8-0.9 m, entrance ≈ 0.9-1.0 m) and say that the scale is an
   estimate. Also ask for the ceiling height if it matters (default 2.6 m) and, if they want
   live devices, which Home Assistant entity ids go where.

2. **Set up the frame.** Pick the bottom-left outer corner as `(0, 0)`, x to the right,
   y up (towards the top of the image). Compute metres per pixel from the known length.
   Snap coordinates to 0.05 m (or to the dimension text). Most plans are orthogonal: keep
   walls exactly horizontal or vertical unless the plan clearly shows an angle.

3. **Nodes and walls.** Trace wall centre lines. Dimension text on plans usually measures
   inner faces or outer faces; convert to centre lines (± half the thickness). Put a node at
   every corner, every wall end and **every T-junction**; split walls at junction nodes so
   walls only meet at shared nodes. Thickness: as drawn, else outer 0.3-0.4 m (load-bearing
   / insulated), inner 0.1-0.15 m. Run outer walls **counter-clockwise** so `swing: Inward`
   means into the house.

4. **Openings.** For each door or window: which wall, `offset` from that wall's `from` node
   to the near edge, `width`, `sill`, `height`. Keep them clear of corners (format.md,
   "Opening" geometry rules). Door swing arcs on the plan tell you `hinge` and `swing`.

5. **Rooms.** One `Room` per enclosed space, `boundary` = the nodes around it in order
   (counter-clockwise), including junction nodes along its edges. Use the names from the
   plan (translate only if the user wants).

6. **Objects** (only if the user wants furniture or devices): presets from presets.md for
   furniture drawn on the plan, `Lamp(...)` for lights, `Sensor(...)` for sensors. Position
   = centre of the base; mind `yaw` (preset fronts face -Y at yaw 0) and keep 3-5 cm from
   the inner wall faces.

7. **Entities.** Bind only entity ids the user named. Otherwise leave `entity` out or use an
   obvious placeholder such as `Entity("light.living_ceiling")` and tell the user to rebind
   them in the app (editor: select the object, pick the entity). For media players, bind the
   real player (for example the Sonos integration's `media_player`), not a voice-assistant
   twin such as Alexa's. Doors/windows can take `contact`, rooms `climate`/`occupancy`.

8. **Add a home view** (optional): `View(name: "Home", floor: "<id>", target: (centre x,
   centre y, 0.0), yaw: 45.0, pitch: 55.0, dist: <≈1.5 × the larger dimension>, home: true)`.

9. **Self-check before delivering** (go through it explicitly):
   - `schema: 1`; every number has a decimal point; optional values wrapped in `Some(...)`.
   - Every `from`/`to`/`boundary` node exists on its floor; no two nodes at the same point.
   - Ids unique: walls, openings, rooms, nodes per floor; objects across the house.
   - No wall crosses another without a shared node; no two walls overlap.
   - Every opening: `offset ≥ 0`, inside the clear span, not overlapping its neighbours,
     `sill + height ≤ wall height`.
   - Every room boundary has ≥ 3 nodes and its polygon matches the walls around it.
   - Overall size and room areas plausible against the plan (compute one or two areas and
     compare with the area numbers printed on the plan, if any).
   - Floors: `elevation` of an upper floor = elevation + height of the floor below (add the
     slab thickness if known).

10. **Deliver** as described in [delivery.md](delivery.md): a `.ron` file to import, or an
    upload through `PUT /api/house` after a `GET` backup. If the hub answers 400, read the
    error (it names the offending id), fix it, and try again.

11. **Tell the user** what you assumed (scale, wall thicknesses, heights, which openings
    were unclear) and that they can refine everything in the editor (**E** opens it).

## Multi-storey houses

One `Floor` per storey, each with its own nodes (ids may repeat across floors, but distinct
ids help). Use the same origin for every floor so the storeys line up. Stairs are not a
separate element; a `Box` or nothing is fine. A roof goes on the top floor only.

## Editing an existing house

When the user gives you their current `.ron` (or you `GET` it), keep all ids and entity
bindings that still apply, change only what was asked, and run the same self-check.
