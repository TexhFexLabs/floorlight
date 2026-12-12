# Your first house

A house is one RON file in `~/.config/floorlight/houses/`. You can draw it in the built-in editor, import a Sweet Home 3D file, scan it with an iPhone or iPad with LiDAR, or start from `examples/houses/minimal.ron`.

## Import from Sweet Home 3D

- In the app: the **Import …** button (top left), pick a `.sh3` file. The report lists walls, doors and windows, rooms and objects, and what was skipped. Save with Ctrl/Cmd+S.
- From the command line: `floorlight import my-home.sh3` writes a new house file.
- On a kiosk, the import browser lists `.sh3` files on USB sticks under `/media`.

## Scan it with RoomPlan (iPhone, iPad)

In the [iOS app](ios.md) on a device with LiDAR, **Import …** opens Apple's room scan. Walk through the room; when you tap **Done**, floorlight turns the scan into walls, doors, windows, a room and furniture boxes (beds, sofas, tables and the like become catalogue shapes) and shows the import report. Save it like any import; saving to a hub needs the `admin` role. A scan saved as JSON (`.roomplan` or `.json`) imports the same way. Details: [ADR 0074](../decisions/0074-roomplan-import.md).

## Draw it in the editor

Press **E** to open the editor (on a touch kiosk: the edit button, protected by the touch PIN; see [kiosk.md](kiosk.md)). Editing needs the `admin` role when you are connected to a hub.

| Key | Action |
|---|---|
| E | open / close the editor (closing saves) |
| Tab | switch between plan and 3D preview |
| W | wall tool |
| Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z | undo, redo |
| Ctrl/Cmd+S | save |

1. **Floors:** the floors panel adds floors with name, elevation and height. Below the list it offers a roof for the top floor: none, flat (thickness, overhang), gable (pitch, ridge direction, overhang), hip (four slopes, pitch, overhang) or shed (one slope, the direction it rises towards, pitch, overhang).
   - **Floor plan underlay:** in the same panel, **Import floor plan …** lays a PNG or JPEG of the floor's plan under the edited floor (a scan, a photo, an estate agent's drawing). The hub stores it (grey, at most 2048 px), so every client sees it. **Calibrate**: click two points on the plan whose real distance you know (the length of a wall, say) and type the distance; the plan scales around the first point. Set its opacity and rotation, then **Locked** keeps it from changing by mistake. Trace the walls over it; **Remove** takes it away again (the stored image stays for undo).
2. **Walls:** the wall tool draws connected walls; ends snap to existing nodes and to right angles. Thickness is set per wall.
3. **Rooms** are found automatically from closed wall loops. Click a room to name it and bind its climate sensors (temperature, humidity, CO₂).
4. **Doors and windows:** the door and window tools place an opening on a wall; set width, height, sill, hinge side and swing. Bind a contact sensor and the door swings in 3D.
5. **Outdoor areas:** a terrace or a balcony is a room marked **Outdoors**. Draw it with the area tool (trees icon): click its corners (they snap like wall ends), then click the first corner again or press Enter; Esc cancels. It needs no walls, gets no roof or ceiling, and its floor has its own colour. Any room can be switched with the **Outdoors** switch in its inspector. Lamps, sensors and furniture go on it as in a room, its climate sensors give it a tag and it shows in the heatmap; the title line counts it apart from the rooms ("4 rooms · 1 outdoor area").
6. **Objects:** pick from the library (lamps, blocks, sensors, servers, media, and since 1.3 stairs, cameras, a robot vacuum, washer, dryer, dishwasher and oven), place, move and rotate them. Stairs fill their box with solid steps of at most 19 cm.
   - **Floor openings:** the opening tool cuts a hole into a room's floor slab, a stairwell or an atrium: click its corners inside one room, then the first corner again or Enter.
7. **Entities:** select an object and pick its Home Assistant entity. The **List** page (tab **Devices**) lists every HA entity, unplaced ones first, to help you find what is still missing.

Every save makes a backup first ([backups.md](backups.md)).

## Views

- **Views** (top left) saves the current camera as a named view and sets the home view per floor.
- Double-tap a room floor to focus it; double-tap outside to go back.
- The floor switcher (bottom left) shows one floor, all floors, or the **exploded** view.
- The wall toggle (top right) switches between cutaway, all walls high and all walls low. The cutaway lowers a straight run of walls (through straight nodes and the through pair of a T) as one piece; inner walls between two rooms stay up unless they hide the spot you look at.
- Hung lamps (ceiling lamps, pendants, spots) show a plan symbol on the floor and a line down to it, and stay visible faintly through walls; doors show their swing on the floor.
- The roof shows only with all walls high, so the cutaway, all walls low and the exploded view always let you look inside; **Roof** next to the markers menu hides it altogether on this device.

What the 1.3 features read from the house file (room scenes, cameras, people, power, appliances, the vacuum, heatmap measuring points): [house-features.md](house-features.md).

## The file format

The schema is in `crates/house/src/model.rs` (`House`, `Floor`, `Wall`, `Room`, `Object`); `examples/houses/` has small and large examples. Files carry `schema: 2` (1.3); older schemas (1.0–1.2 wrote `schema: 1`) are migrated on load after a backup.
