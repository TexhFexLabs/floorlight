# 0074. RoomPlan import
- Status: Accepted (owner decision E8 A, 2026-12-12; P7.2.2 deferred "with the iOS app", 2026-11-30)
- Date: 2026-12-12
- Decided by: Owner (RoomPlan capture in the iOS app); Claude (format, mapping, tolerances)
- Extends: [0016](0016-importers-sweet-home-3d-v1-roomplan-later.md) (the RoomPlan importer it deferred) and [0027](0027-extensibility-compile-time-only.md) (a compile-time importer behind a feature)
- Supersedes: the RoomPlan bullets of 0016: the JSON path only (no `openusd`, no MSRV raise), and fixtures from Apple's schema first, real scans as an owner checkpoint afterwards; unlike 0016's importers this one is sans-io and builds for wasm32

## Context
iPhones and iPads with LiDAR scan rooms with Apple's RoomPlan. The result, `CapturedRoom` (one room) or `CapturedStructure` (several rooms and stories, iOS 17), is `Codable`. USDZ export needs OpenUSD, which floorlight does not want to carry; the JSON from `JSONEncoder` has everything a floor plan needs.

## Decision
- [C] **The iOS app** shows `RoomCaptureView`, merges the processed `CapturedRoom` into a `CapturedStructure` (`StructureBuilder`, iOS 17; the single room if that fails), encodes it with `JSONEncoder` and hands the bytes to Rust (`fl_app_scanned`, `FL_SCAN_ROOM`). The capture sheet has Cancel (an empty result) and reports failures through `fl_app_scan_failed` (phase-13 review I5). "Import …" in the shell opens the scan on iOS (`Host::pick_import`). On a device without LiDAR (`RoomCaptureSession.isSupported` is false) it opens the Files picker for a RoomPlan export (JSON, ≤ 16 MiB) instead, whose bytes take the same `fl_app_scanned` path; a cancel ends the import like a cancelled scan (owner decision E11, 2026-12-13). The result goes through the normal import preview and is saved with the revision-checked house save, so the hub's admin rule applies as for every import.
- [C] **The importer** `floorlight_house::import::roomplan` (feature `import-roomplan`, sans-io, `serde_json`) reads both shapes; `import_bytes` picks it for `.roomplan` and `.json`. It accepts Swift's enum forms (`"wall"` and `{"wall": {}}`) and both matrix forms (16 numbers column-major, or 4 columns), and ignores unknown fields, so newer RoomPlan versions still import.
- [C] **Mapping** (ARKit world, metres, y up → plan x = x, plan y = −z):
  - walls: the centre line from the transform's x axis ± width/2; ends within 15 cm share a node; thickness 12 cm (RoomPlan walls are planes); a height that differs from the floor's by more than 5 cm is kept per wall; curved walls are straightened (counted in the report); a wall that two rooms of a structure both report is kept once
  - doors, windows, openings: onto their parent wall (`parentIdentifier`, iOS 17) or the nearest parallel wall within 35 cm; offset along the wall, sill from the floor; an opening without a leaf becomes a door (floorlight has no passage kind; counted)
  - rooms: one per floor surface (its `polygonCorners`, else its rectangle); without any floor, the wall loop; corners snap to wall nodes within 30 cm; section labels (`livingRoom`, `bedroom`, `bathroom`, `kitchen`, `diningRoom`) name the room they lie in
  - objects: catalogue presets where obvious (bed → single/double by width, sofa → 2/3-seater by width, table, chair, storage → wardrobe, refrigerator, stove → hob, sink, toilet, bathtub, television), else a box (washer-dryer, oven, dishwasher, fireplace, stairs; counted); yaw from the transform, size from the dimensions
  - stories: RoomPlan's `story` (iOS 17, on the surface or its room) decides the floor when every wall has one, and the floor sits at the median bottom of its walls, so a stairwell wall does not chain two storeys (phase-13 review M7d); without it, wall bottoms more than 1.5 m apart start a new floor; elevation relative to the lowest floor, height the median wall height
- [C] **Limits:** 16 MiB of JSON, 5,000 surfaces and objects (a structure's merged surfaces and its rooms' copies count once); coordinates beyond 10 km are refused, floor corners and section centres included. Openings or walls whose geometry does not build are dropped and counted, like the Sweet Home 3D importer (shared `repair_floor`).
- [C] **Tests** use fixtures written from Apple's documented schema (`crates/house/tests/fixtures/roomplan/`): one room with a door, a window and furniture; a two-room structure with a shared wall and an opening; two stories without floor surfaces. No owner scans are needed or committed.

## Consequences
- 👤 Owner checkpoint: scan a room with a LiDAR iPhone, import it, check walls, openings and furniture orientation. Preset "front" directions may need a fixed rotation once a real scan shows them.
- A scan has no Home Assistant bindings; the user binds devices in the editor afterwards.
