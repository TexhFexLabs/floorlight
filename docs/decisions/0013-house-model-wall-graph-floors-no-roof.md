# 0013. House model: wall graph, floors, no roof
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Owner, Claude (see bullets)

## Context
The house file has to describe any home generically. It also drives mesh generation, room detection, sun shadows and entity mapping.

## Options considered
- [U] **The house file owns rooms and floors** (chosen) vs auto-syncing from HA areas and floors: the owner chose to ignore HA areas.
- [U] **No roof**, with an invisible per-floor ceiling slab as a shadow caster only (chosen) vs a modelled roof: the roof moves to phase 7+ editor comfort (flat or gable).

## Decision
- [U] Walls are drawn as polylines, with a thickness and clean joins. A double tap inside a closed region creates a room.
- [C] Walls are stored as a graph of named nodes per floor, so junctions stay shared. Each wall references a `from` and a `to` node and has a thickness, an optional height and openings.
- [U] Openings (doors, windows) carry a hinge side and an opening direction, and optionally a contact entity, for the swing animation (see 0011).
- [C] V1 supports multiple floors, each with an elevation and a ceiling height.
- [C] Default wall thickness is 24 cm exterior and 11.5 cm interior, editable per wall.
- [C] Storage is always in metres. Display is metric or imperial.
- [C] The house stores its north angle (clockwise from +Y) for the sun.
- [C] Saved views are stored in the house file: a home view per floor plus named views.
- [C] Measurement points are their own layer, reserved for the WiFi map.
- [C] Sensor objects carry a pose (position + yaw) and an optional FOV (`Fov(h_deg, range_m)`), reserved for presence in phase 7+ (see 0034).
- [U] HA areas and floors are ignored, and entities are assigned manually.

## Rationale
- A generic graph handles clean joins and room detection.
- The ceiling slab lets sunlight enter only through windows, without roof modelling.
- Owning rooms locally avoids depending on how each user models HA areas.

## Consequences
- Mesh generation does the following:
  - extrude walls
  - cut openings
  - triangulate floors (`earcut`)
  - derive feature edges
- Property tests cover extrusion, openings and room detection (see 0025).
- The editor converts drawn polylines into shared nodes, and must merge endpoints that snap together.

## Addendum 1 (2026-11-28, phase 2 plan) [C]
Three optional fields are added to schema 1. They have serde defaults and are not written when unset, so every existing file loads and saves unchanged; no schema bump and no migration are needed.
- `Object.device: Option<String>`: an explicit device kind id (`"light"`, `"switch"`, `"onoff"`, `"contact"`, `"generic"`). `None` means the first kind that matches the entity (ADR 0011, SPEC §8.7).
- `Object.points: Vec<(f32, f32)>`: the polyline of an LED strip in floor coordinates; its height comes from `pos.2`.
- `View.home: bool`: marks the home view of its floor (at most one per floor).
