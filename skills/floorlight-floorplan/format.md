# floorlight house file format (schema 2)

Source of truth: `crates/house/src/model.rs` (types and `validate`), `crates/house/src/walls.rs`
and `openings.rs` (geometry checks), `crates/house/src/presets.rs` (furniture presets),
`examples/houses/*.ron` (examples), `docs/SPEC.md` §10.1.

## Basics

- The file is **RON** (Rusty Object Notation), UTF-8 text, usually `<name>.ron`.
- **All lengths are metres** (`f32`). `units: Imperial` only changes how the app *displays*
  numbers; the file stays metric.
- **Coordinates:** `x` to the right, `y` **up** in the plan (towards the top of the drawing),
  `z` up from the floor. This is a mathematical plan: an image with its origin top-left and
  its y axis pointing down must be flipped (`y_plan = image_height_m - y_image_m`), or the
  house comes out mirrored.
- **Angles are degrees.** Object `yaw` is counter-clockwise around +Z. `north_deg` is
  clockwise from +Y (the top of the plan); 0 means the top of the plan is north.
- Write every number with a decimal point (`2.0`, not `2`).
- Optional fields are written `Some(...)` or left out; `None` is also accepted. There is no
  implicit `Some`: `entity: Entity("light.x")` is an error, `entity: Some(Entity("light.x"))`
  is right.
- Struct names (`House(`, `Floor(`, `Wall(`, ...) are written as in the examples. Comments
  `// ...` are allowed. Trailing commas are allowed.
- Ids are strings you choose. They only need to be unique (see the table at the end), but
  short readable ids (`"n1"`, `"w_north"`, `"d_entry"`, `"lamp_living"`) help the user.

## `House`

| Field | Type | Required | Meaning |
|---|---|---|---|
| `schema` | integer | yes | Always `2` (files with `1` from floorlight 1.0–1.2 still load). |
| `name` | string | yes | Shown in the app. |
| `north_deg` | number | yes | Clockwise from +Y; used for the sun position. `0.0` if unknown. |
| `units` | `Metric` / `Imperial` | no (default `Metric`) | Display only. |
| `floors` | list of `Floor` | yes | At least one floor in practice. |
| `views` | list of `View` | no | Saved camera views. |
| `triggers` | list of `Entity` | no | Scenes, scripts and buttons for the quick-access bar. |

## `Floor`

| Field | Type | Required | Meaning |
|---|---|---|---|
| `id` | string | yes | Unique among floors, e.g. `"eg"`, `"og"`, `"ground"`. |
| `name` | string | yes | e.g. `"Ground floor"`. |
| `elevation` | number | yes | Height of this floor's base above the ground floor base. Ground floor `0.0`. The editor puts a new floor at `elevation + height` of the floor below (no slab). |
| `height` | number > 0 | yes | Ceiling height; also the default height of every wall. Typical 2.4-2.7. |
| `nodes` | map `"id": (x, y)` | yes | Wall corner points. Ids are per floor. |
| `walls` | list of `Wall` | no | |
| `rooms` | list of `Room` | no | Rooms are the only thing that gets a floor surface. |
| `objects` | list of `Object` | no | |
| `measurements` | list | no | Reserved; leave out. |
| `roof` | `Some(Roof(...))` | no | Normally only on the top floor. |

`Roof(kind: Flat(thickness: 0.2), overhang: 0.3)` or
`Roof(kind: Gable(ridge_deg: 0.0, pitch_deg: 35.0), overhang: 0.4)`.
Limits: pitch 5-60, overhang 0-1.5, flat thickness 0.05-0.5. `ridge_deg` is the ridge
direction counter-clockwise from +X (`0.0` = ridge runs left-right).

## `Wall`

```ron
Wall(id: "w1", from: "n1", to: "n2", thickness: 0.3, openings: [ ... ])
```

| Field | Type | Required | Meaning |
|---|---|---|---|
| `id` | string | yes | Unique on the floor. |
| `from`, `to` | node id | yes | Both must exist; must be different points (≥ 0.1 mm apart). |
| `thickness` | number > 0 | yes | Metres; the wall is centred on the `from`-`to` line. |
| `height` | `Some(number)` | no | Only for walls lower or higher than the floor height (e.g. a half wall). |
| `openings` | list of `Opening` | no | Doors and windows in this wall. |

**The node line is the wall's centre line.** A 0.3 m wall between nodes at `y = 0` reaches
from `y = -0.15` to `y = 0.15`.

Joins are automatic: walls that share a node are mitred. Rules that the geometry builder
enforces (otherwise the error `wall `<id>` is too short or overlaps another wall`):

- Walls meet **only at shared nodes**. Where one wall ends in the middle of another
  (a T-junction), split the long wall into two walls at that node.
- Two walls must not leave the same node in the same direction (overlapping walls).
- Walls must not cross each other without a shared node (not detected by a check, but it
  renders as overlapping solids; split them at a node instead).

**Wall direction matters for doors:** the "inward" side of a wall is its **left side seen
from `from` to `to`**. If the outer walls run **counter-clockwise** around the house (with
y up), their left side is the inside, so `swing: Inward` opens into the house.

## `Opening` (door or window)

```ron
Opening(id: "d1", kind: Door, offset: 0.6, width: 0.9, sill: 0.0, height: 2.1, hinge: Left, swing: Inward)
```

| Field | Type | Required | Meaning |
|---|---|---|---|
| `id` | string | yes | Unique on the floor (across all walls). |
| `kind` | `Door` / `Window` / `DoubleWindow` | yes | `DoubleWindow` (floorlight 1.1+): a double casement window, a centre post and two sashes hinged at the outer edges that open left and right (to the `swing` side; `hinge` does not apply). |
| `offset` | number ≥ 0 | yes | Distance along the wall centre line from the `from` node to the near edge of the opening. |
| `width` | number > 0 | yes | |
| `sill` | number ≥ 0 | yes | Height of the bottom edge above the floor. Doors `0.0`. |
| `height` | number > 0 | yes | Height of the opening itself (not of its top edge). |
| `hinge` | `Left` / `Right` | no (default `Left`) | `Left` = the hinge is at the end nearer `from` (at `offset`); `Right` = at `offset + width`. |
| `swing` | `Inward` / `Outward` | no (default `Inward`) | `Inward` = towards the wall's left side seen from `from` to `to`. |
| `contact` | `Some(Entity("binary_sensor..."))` | no | A door/window contact; the leaf swings open in 3D when it reports open. On a `DoubleWindow`, opens both sashes when `contact_right` is omitted, or only the left sash when `contact_right` is set. |
| `contact_right` | `Some(Entity("binary_sensor..."))` | no | Optional second contact sensor for the right sash of a `DoubleWindow` (floorlight 1.1+). |

Geometry rules (error: `opening `<id>` does not fit into its wall`):

- The opening must lie in the wall's **clear span**: the part of the wall outside the
  junctions. At a corner or T-junction the clear span starts about half the thickness of
  the adjoining wall from the node; at a free wall end it starts at the node. Safe rule:
  `offset ≥ adjoining thickness / 2 + 0.05` and
  `offset + width ≤ wall length - (adjoining thickness at the other end) / 2 - 0.05`.
- Openings in one wall must not overlap.
- `sill + height ≤ wall height` (the floor height unless the wall sets its own).

Typical sizes: interior door 0.8 × 2.0-2.1; entrance door 0.9-1.0 × 2.1; window sill 0.8-1.0,
height 1.2-1.4; floor-to-ceiling window or balcony door sill 0.0, height 2.1-2.2 (as `Door`
if it opens like a door, else `Window`). A wide window with two sashes and a centre post is a
`DoubleWindow` (typically 1.2-1.8 wide).

## `Room`

```ron
Room(id: "r1", name: "Living", boundary: ["n1", "n2", "n5", "n6"])
```

| Field | Type | Required | Meaning |
|---|---|---|---|
| `id` | string | yes | Unique on the floor. |
| `name` | string | yes | Shown as the room label. |
| `boundary` | list of node ids | yes | At least 3, every one must exist on this floor, in order around the room (do not repeat the first node at the end). Counter-clockwise preferred, like the editor. |
| `climate` | `Some(RoomClimate(...))` | no | `RoomClimate(temperature: Some(Entity("sensor.x")), humidity: Some(Entity("sensor.y")), co2: Some(Entity(...)), values: [Entity(...), ...])`, every field optional. |
| `occupancy` | `Some(Entity("binary_sensor..."))` | no | Someone is in the room. |
| `outdoor` | bool | no | `true` for a terrace or a balcony (1.1.0): no roof or ceiling over it, its own floor colour, counted apart from the rooms. Default `false` (left out of the file). |

The boundary should follow the wall **nodes** that enclose the room (the room floor is drawn
on the node polygon; the walls cover its edges). Include every node on the way, also T-junction
nodes, so the room polygon matches the walls. Every space that should have a visible floor
(including hallways, bathrooms, storage) needs a room.

An **outdoor room** (terrace, balcony) needs no walls: its boundary may use the house wall's
nodes on one side and its own nodes elsewhere. A wall that only fences the terrace (a parapet)
gets no roof over it; the house wall to the terrace stays a normal wall, so a door or a
floor-to-ceiling window in it leads outside. A courtyard surrounded by indoor rooms on every
side is still roofed in 1.1. Example, a 3 × 2.5 m terrace north of the
bedroom's wall `d → e` in the worked example below (add the nodes `t1`, `t2` to `nodes`):

```ron
"t1": (7.0, 7.5),
"t2": (4.0, 7.5),
// ...
Room(id: "r_terrace", name: "Terrace", boundary: ["e", "d", "t1", "t2"], outdoor: true),
```

The whole house with the terrace is [`example-terrace.ron`](example-terrace.ron) (a test checks
that it loads and that these lines match it).

## `Object`

```ron
Object(id: "lamp1", kind: Lamp(Ceiling), pos: (2.0, 2.5, 2.5), yaw: 0.0, size: (0.4, 0.4, 0.1), entity: Some(Entity("light.example")))
```

| Field | Type | Required | Meaning |
|---|---|---|---|
| `id` | string | yes | Unique in the **whole house** (all floors). |
| `kind` | see below | yes | |
| `pos` | `(x, y, z)` | yes | Centre of the object's **base** (bottom face), in floor coordinates; `z` is above this floor's base. |
| `yaw` | number | yes | Degrees counter-clockwise around +Z. |
| `size` | `(width, depth, height)` all > 0 | yes | Width along the object's local x, depth along local y, height along z. |
| `entity` | `Some(Entity("domain.object_id"))` | no | The Home Assistant entity it shows and controls. |
| `device` | `Some("kind")` | no | Forces a device kind (`"onoff"`, `"switch"`, ...); normally left out (chosen from the entity's domain). |
| `look` | `Some("preset_id")` | no | For `Lamp`, `Sensor` and `Server` kinds: a catalogue look from the same group (lamp looks for lamps, sensor looks for sensors). |
| `points` | list of `(x, y)` | no | LED strip polyline in floor coordinates (`Lamp(LedStrip)` only); its height is `pos.2`. |
| `overlay` | `Some(OverlayPrefs(visibility: Always / WhenActive / Never))` | no | When the object's marker is shown. |
| `remote` | `Some(Entity("remote..."))` | no | A media player's remote (Apple TV). |
| `fov` | `Some(Fov(h_deg: 120.0, range_m: 6.0))` | no | Presence sensor field of view. |
| `station`, `server`, `targets` | | no | Advanced bindings (weather stations, dashboard servers, presence radar). Leave out when building from a plan. |

### `kind` values

- `Box`, `Cylinder`: plain shapes (any entity; good for a switch, a plug, a placeholder).
- `Preset("<id>")`: a furniture or device preset, see [presets.md](presets.md). An unknown id
  renders as a plain box (no error), so spell ids exactly.
- `Lamp(Ceiling)`, `Lamp(Pendant)`, `Lamp(FloorLamp)`, `Lamp(TableLamp)`, `Lamp(Spot)`,
  `Lamp(LedStrip)`, `Lamp(Generic)`: lights (bind a `light.*` entity).
- `Sensor(Climate)`, `Sensor(Contact)`, `Sensor(Presence)`, `Sensor(Generic)`,
  `Sensor(Station)`: sensors.
- `Server`: a server rack.

### Default sizes and heights (what the editor uses)

| Kind | `size` | `pos.2` (z) |
|---|---|---|
| `Lamp(Ceiling)` | (0.4, 0.4, 0.1) | floor height - 0.1 |
| `Lamp(Pendant)` | (0.4, 0.4, 0.8) | floor height - 0.8 |
| `Lamp(FloorLamp)` | (0.35, 0.35, 1.6) | 0.0 |
| `Lamp(TableLamp)` | (0.3, 0.3, 0.5) | 0.75 (on a table) |
| `Lamp(Spot)` | (0.12, 0.12, 0.12) | floor height - 0.12 |
| `Lamp(LedStrip)` | (0.03, 0.03, 0.02) + `points` | floor height - 0.3 |
| `Lamp(Generic)` | (0.3, 0.3, 0.3) | 0.0 |
| `Sensor(...)` | (0.08, 0.08, 0.08) | 1.5 |
| `Box` | (0.5, 0.5, 0.5) | 0.0 |
| `Cylinder` | (0.4, 0.4, 0.6) | 0.0 |
| `Preset(id)` / `Server` | the preset's default size ([presets.md](presets.md)) | 0.0 |

### Orientation of presets

Presets are modelled with their **front towards -Y and their back towards +Y** at `yaw: 0.0`
(a sofa's backrest is on the +Y side, its seat faces -Y). To turn the back towards a wall:

| Back against the wall at the | `yaw` |
|---|---|
| top of the plan (+Y) | `0.0` |
| left (-X) | `90.0` |
| bottom (-Y) | `180.0` |
| right (+X) | `270.0` |

Leave a 3-5 cm gap between an object and the inner wall face (`node line ± thickness / 2`).

## `View` (optional)

```ron
View(name: "Home", floor: "eg", target: (3.5, 2.5, 0.0), yaw: 45.0, pitch: 55.0, dist: 11.0, home: true)
```

`floor` must exist; `target` is the point the camera looks at; `yaw`/`pitch` in degrees,
`dist` in metres (about 1.5 × the larger house dimension works). At most one view per floor
has `home: true`. Without views the app uses its default camera.

## Entities

`Entity("light.kitchen")` refers to the primary Home Assistant. `Entity("2:sensor.cpu")`
refers to source 2 (another HA instance or a data source in `hub.toml`). Unknown entity ids
are not an error: the object just shows no live state until it is bound to an existing
entity (in the app: select the object in the editor and pick the entity).

## Uniqueness and references (checked on load)

| Thing | Must be unique within | References that must exist |
|---|---|---|
| floor `id` | the house | `View.floor` |
| node id | its floor (map keys) | `Wall.from`, `Wall.to`, `Room.boundary` |
| wall `id` | its floor | |
| opening `id` | its floor | |
| room `id` | its floor | |
| object `id` | the **whole house** | |
| `home: true` view | one per floor | |

Every number must be finite; floor height, wall thickness, opening width/height and object
sizes must be positive; offsets and sills not negative.

## Errors you may see (and what they mean)

From the parser / `validate` (`house file is invalid at `<id>`: <reason>`):

| Reason | Fix |
|---|---|
| `house file cannot be parsed: ...` | RON syntax: missing comma or bracket, `Some(...)` missing, integer instead of float, wrong enum spelling. |
| `house file has schema N ...` | Use `schema: 2` (or update floorlight). |
| `duplicate floor/wall/opening/room/object id` | Rename one. |
| `wall references a node that does not exist` | Add the node or fix the id. |
| `wall has zero length (from == to)` | Two nodes at the same point; merge them. |
| `wall thickness must be positive` / `floor height must be a positive number` | |
| `opening dimensions must be positive` | |
| `room boundary needs at least 3 nodes` / `... references a node that does not exist` | |
| `object position and size must be finite, size positive` | |
| `a floor has more than one home view` / `view references a floor that does not exist` | |
| `roof pitch must be 5–60°, overhang 0–1.5 m, thickness 0.05–0.5 m` | |

From the geometry builder (`build_geometry`, run by the hub's `PUT /api/house` and by the app
when it loads a house):

| Message | Fix |
|---|---|
| `opening `<id>` does not fit into its wall` | Opening reaches into a corner/junction, past the wall end, overlaps another opening, or `sill + height` exceeds the wall height. |
| `wall `<id>` is too short or overlaps another wall` | Wall shorter than its joins, two walls leaving a node in the same direction, or a missing node. |

## Worked example: a two-room flat

7.0 × 5.0 m (outer walls' centre lines), 0.3 m outer walls, a 0.12 m partition at x = 4.0.
Living room on the left (with the entrance door and a north window), bedroom on the right
(east window), a door between them, a ceiling lamp bound to `light.example` and a
three-seat sofa against the west wall.

```
 y
 5  f ---------- e -------- d        north (top of the plan)
    |  window    |          |
    |            |          | window
    |  Living    d2  Bed    |
    |            |          |
 0  a --d1------ b -------- c
    0            4          7  x
```

The same file is [`example.ron`](example.ron) (a test checks that it loads).

```ron
House(
    schema: 2,
    name: "Two-room flat",
    north_deg: 0.0,
    units: Metric,
    floors: [
        Floor(
            id: "eg",
            name: "Ground floor",
            elevation: 0.0,
            height: 2.6,
            nodes: {
                "a": (0.0, 0.0),
                "b": (4.0, 0.0),
                "c": (7.0, 0.0),
                "d": (7.0, 5.0),
                "e": (4.0, 5.0),
                "f": (0.0, 5.0),
            },
            walls: [
                // outer walls run counter-clockwise, so their left side (Inward) is inside
                Wall(id: "w_s1", from: "a", to: "b", thickness: 0.3, openings: [
                    // entrance: 0.6 m from corner a, hinge at the a side, opens into the flat
                    Opening(id: "d_entry", kind: Door, offset: 0.6, width: 0.9, sill: 0.0, height: 2.1, hinge: Left, swing: Inward),
                ]),
                // split at b, because the partition meets the outer wall there
                Wall(id: "w_s2", from: "b", to: "c", thickness: 0.3, openings: []),
                Wall(id: "w_e", from: "c", to: "d", thickness: 0.3, openings: [
                    Opening(id: "win_bed", kind: Window, offset: 1.8, width: 1.4, sill: 0.9, height: 1.3),
                ]),
                Wall(id: "w_n1", from: "d", to: "e", thickness: 0.3, openings: []),
                Wall(id: "w_n2", from: "e", to: "f", thickness: 0.3, openings: [
                    // measured from e (x = 4.0): spans x = 2.8 … 1.2; two sashes with a centre post
                    Opening(id: "win_living", kind: DoubleWindow, offset: 1.2, width: 1.6, sill: 0.9, height: 1.3),
                ]),
                Wall(id: "w_w", from: "f", to: "a", thickness: 0.3, openings: []),
                // partition b → e; its left side is the living room, so Outward opens into the bedroom
                Wall(id: "w_mid", from: "b", to: "e", thickness: 0.12, openings: [
                    Opening(id: "d_bed", kind: Door, offset: 2.0, width: 0.8, sill: 0.0, height: 2.0, hinge: Left, swing: Outward),
                ]),
            ],
            rooms: [
                Room(id: "r_living", name: "Living", boundary: ["a", "b", "e", "f"]),
                Room(id: "r_bed", name: "Bedroom", boundary: ["b", "c", "d", "e"]),
            ],
            objects: [
                // ceiling lamp: z = floor height - lamp height
                Object(id: "lamp_living", kind: Lamp(Ceiling), pos: (2.0, 2.5, 2.5), yaw: 0.0, size: (0.4, 0.4, 0.1),
                       entity: Some(Entity("light.example"))),
                // sofa, back against the west wall: inner face at x = 0.15, depth 0.95, 5 cm gap
                // → x = 0.15 + 0.05 + 0.475 ≈ 0.68; yaw 90 turns the back (+Y) to -X
                Object(id: "sofa_living", kind: Preset("sofa_3"), pos: (0.68, 2.6, 0.0), yaw: 90.0, size: (2.3, 0.95, 0.82)),
            ],
        ),
    ],
    views: [
        View(name: "Home", floor: "eg", target: (3.5, 2.5, 0.0), yaw: 45.0, pitch: 55.0, dist: 11.0, home: true),
    ],
)
```

Checks for this example:

- Nodes: 6, all referenced; walls `w_s1` + `w_s2` and `w_n1` + `w_n2` are split at the
  partition's nodes `b` and `e`.
- `d_entry`: 0.6 ≥ 0.15 + 0.05 at corner `a`; ends at 1.5, far from `b` (4.0 - 0.06).
- `d_bed`: 2.0 … 2.8 on a 5.0 m wall, clear of both ends (0.15 each). Height 2.0 ≤ 2.6.
- `win_bed`: 1.8 … 3.2 on 5.0 m; `win_living`: 1.2 … 2.8 on 4.0 m (from `e`, junction
  half-thickness 0.06; to `f`, corner 0.15). `0.9 + 1.3 = 2.2 ≤ 2.6`.
- Rooms: both counter-clockwise, 4 existing nodes each.
- Object ids unique; the sofa spans y = 1.45 … 3.75, clear of the entrance door's swing
  (x 0.6 … 1.5, y 0 … 0.9).
