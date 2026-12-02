# 0051. Outdoor areas (terrace)
- Status: Accepted (owner decision, 2026-12-02: option A, a room marked outdoors; the details delegated to Claude)
- Date: 2026-12-02
- Decided by: Owner (option A); Claude (O1–O6, mechanism)
- Extends: [0013](0013-house-model-wall-graph-floors-no-roof.md) (house model) and [0041](0041-themes-v2.md) (theme colours). Bumps the wire protocol of [0047](0047-media-bar-and-quick-access.md) addendum 1 to 3.

## Context
A terrace or a balcony belongs to the flat: lamps, sensors and furniture stand on it, and its temperature is worth a tag. Until 1.0.x a house had only rooms, each with a ceiling (the shadow slab) and, on the top floor, a roof over it. A terrace drawn as a room got a roof; left out, its objects had no room.

## Options considered
- [U] **A: a room marked `outdoor`** (chosen).
- [U] B: a separate `areas` list next to `rooms`. Every room feature (tags, climate, heatmap, list, search) would need a second path.
- [U] C: objects outside every room, no area at all. No floor, no tag, no heatmap.

## Decision
- [C] **O1** `Room.outdoor: bool`, `#[serde(default, skip_serializing_if = "is_false")]`: every existing house file loads unchanged and is written byte-identical. The schema stays 1; the house travels as RON text.
- [C] **O2** An outdoor room is a room in every other respect: objects are placed in it, `climate` and `occupancy` bind as before, its tag shows its values and the heatmap covers it. The heatmap's legend leaves outdoor areas out: no dot, and they do not count as a source (owner feedback F1, 2026-12-02). Like any room it needs at least 3 nodes; it needs no walls.
- [U] **O3** Look: the floor slab of an outdoor room uses the theme colour `outdoor_floor`: every built-in theme sets one (a greener ground tone next to its `floor`, lighter on dark themes); a theme file without it derives it from its `floor` (themes v2 rule). Outdoor rooms get no roof and no ceiling: the roof and ceiling outlines leave out the walls that only fence outdoor rooms. Each wall side is probed just off its face (half the thickness + 5 cm); a side is indoor when it lies in an indoor room or in a closed wall face that is not an outdoor room (an unroomed space still counts as house). A wall is left out only when neither side is indoor and one side is in an outdoor room (a parapet, wherever the terrace outline runs along it); the house wall to the terrace stays (review I1, I2). **Limit (review M1):** a courtyard enclosed by indoor rooms on every side is roofed with the house in 1.1: every wall around it has an indoor side, and the roof is built from the outer outline only.
- [U] **O4** The title line counts rooms and outdoor areas apart ("4 rooms · 1 outdoor area"); the list page shows the outdoor areas under **Outdoors** after the rooms; the editor's floor numbers count them apart.
- [U] **O5** Editor: the **area tool** clicks corners (snapping like the wall tool; Esc cancels; a click on the first corner or Enter closes it with 3 corners or more) and adds an outdoor room without walls (`EditCommand::AddArea`). The room inspector has an **Outdoors** switch for every room (`EditCommand::SetOutdoor`). Both are one undo step each. Icon: Lucide `trees`.
- [C] **O6** The Sweet Home 3D import is unchanged: every imported room is indoor.
- [C] The theme palette is on the wire (postcard, positional), so `outdoor_floor` changes `ServerMsg::Theme`: `PROTOCOL_VERSION` goes from 2 to 3. A 1.0.x app and a 1.1 hub refuse each other with the "update both" message.
- [C] **Extra colours (review recommendation, 2026-12-02):** while protocol 3 changes the palette anyway, `ThemePalette` ends with `extra: Vec<(name, colour)>`, an open list of named colours. A palette colour added after 1.1 goes into this list instead of a new field, so it needs no further protocol bump: a client ignores names it does not know and derives the missing ones from the core colours. `outdoor_floor` stays a field (the renderer, the derivation and the theme parser use it directly; moving it would only add a name lookup), and the list is empty in 1.1.

## Rationale
- One flag reuses every room path (tags, climate, heatmap, search, list) and keeps old files unchanged.
- Dropping the parapet walls from the outlines, not the room polygon from a roof shape, keeps the roof built from walls as before (P7.6.1): a house without outdoor rooms builds exactly the same geometry.
- A derived `outdoor_floor` keeps every user theme valid without edits.

## Consequences
- Material 2 in the wall/floor shader draws the outdoor slab; the colours uniform appends `outdoor_floor`. No per-frame cost.
- Mixed 1.0.x / 1.1 installs must update the app and the hub together (protocol 3).
- Tests: house `old_files_round_trip_without_outdoor`, `outdoor_flag_roundtrips`, `outdoor_room_without_walls_builds_geometry`, `outdoor_rooms_get_no_roof_and_no_ceiling`, `outdoor_floor_slab_is_tagged`, `add_area_*`, `set_outdoor_switches_a_room`; protocol `outdoor_floor_is_derived_from_the_floor`; render `outdoor_slab_uses_the_outdoor_material`, snapshot `outdoor_terrace`; UI `outdoor.rs`, `area_tool.rs` (flow: draw four corners, close, toggle Outdoors, undo).
