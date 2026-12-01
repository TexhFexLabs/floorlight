# 0046. Object shape kit and catalogue
- Status: Accepted (owner decision, 2026-12-01)
- Date: 2026-12-01
- Decided by: Owner (procedural shapes in code, "soft minimal" style, a full catalogue of about 45 objects, an early design preview, neutral names); Claude (mechanism, schema)
- Extends: [0013](0013-house-model-wall-graph-floors-no-roof.md) (objects) and the presets of P2.2.6. The blueprint style of SPEC §1 stays.

## Context
Furniture and devices are drawn as one to five boxes or cylinders (`house/src/presets.rs`, `house/src/parts.rs`). The owner wants detailed outlines in a clean, minimal look: L and U sofas, beds, a kitchen, many lamps (oriented on Hue), speakers oriented on Sonos, and cleaner sensors.

## Decision
- [U] **A shape kit in code, no model files:** `floorlight-house/src/shapes.rs` (wasm-clean) builds meshes from three generators:
  - `RoundedBox { size, radius, segments }`: a box with a bevel on its edges (2–3 segments)
  - `Lathe { profile: &[[f32; 2]], segments }`: a profile revolved around z, for lamps, round speakers, sensors and plants
  - `Extrude { outline: &[[f32; 2]], height, bevel }`: a 2D outline extruded, for L/U sofas, kitchen runs, worktops and rugs
- [U] **Style "Soft Minimal":** small bevels, flat theme colours, feature edges only on outlines and seams (cushion joints, doors and drawers as seam lines), no textures.
- [U] **Neutral names:** "inspired by" shapes with generic names (e.g. "Speaker compact", "Speaker tall", "Soundbar", "Light bar", "Table globe"). No brand names, logos or 1:1 copies of a product design. Product names may appear only in documentation as a compatibility hint, e.g. "fits Sonos speakers".
- [C] **Rendering:**
  - Every catalogue shape is built once at start into a shared static mesh atlas, one vertex and index range per shape and LOD.
  - Objects draw as instances of their shape, so there is still one draw per shape, not per object.
  - Two LODs: full and low (fewer segments). Quality Low and the Pi use the low LOD.
  - u16 indices per range.
  - Feature edges come from the same crease-angle pass as the walls.
- [C] **Schema:**
  - `ObjectKind::Preset(id)` keeps working.
  - New ids are added to the catalogue, and old ids (`sofa`, `bed`, …) map to their nearest new shape.
  - Furniture variants are new preset ids (`sofa_l_left`, `sofa_u`, …), not size or shape parameters in the file.
  - Lamps, sensors and the server keep their kind (`ObjectKind::Lamp(LampKind)`, `Sensor(SensorKind)`, `Server`), because the kind drives behaviour: light emission, markers, picking, heatmap sources. They gain an optional appearance field `Object.look: Option<Box<str>>` (a catalogue id such as `table_globe`, `light_bar`, `smoke`). `None` means the default look of the kind. A look must belong to the kind's group (a lamp look on a lamp, a sensor look on a sensor). The editor offers only those.
  - A smoke detector is `Sensor(Generic)` with `look = "smoke"`. No new enum variant, so older builds still read the file (the house model does not deny unknown fields, and `look` is `#[serde(default)]`).
  - House schema stays 1.
- [U] **Process:** the kit and 2–3 drafts per group come first, in an object gallery (`--gallery`, tab "Objects"). The owner picks at an early 👁 preview, and only then is the full catalogue built.

## Rationale
- Generators keep the binary and web bundle small and the style uniform.
- They add no dependency (no glTF loader), and the LOD switch keeps the Pi path cheap.

## Consequences
- Budgets: orbit and `alloc_orbit` must still hold with the full demo house furnished. The atlas is built at start (allocation at start is fine) and never per frame.
- Tests:
  - `rounded_box_is_closed_and_bounded`, `lathe_profile_revolves`, `extrude_l_outline`
  - `look_must_match_kind`, `missing_look_uses_kind_default`, `old_build_ignores_look` (a house file with `look` loads in a model without the field)
  - `every_catalogue_id_builds_within_u16`, `old_preset_ids_map`
  - `low_lod_has_fewer_triangles`
  - gallery snapshot per group
