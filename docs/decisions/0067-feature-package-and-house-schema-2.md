# 0067. Feature package 1.3 and house schema 2
- Status: Accepted (owner decisions E10 and E12, 2026-12-12: features that show everything in the home in detail, fast and clean, and allow quick control through the 3D view; no HA-domain features)
- Date: 2026-12-12
- Decided by: Owner (scope: room control, direct manipulation, cameras, people, energy, appliances, vacuum, editor underlay, stairs and roofs, heatmap sources, kiosk screensaver); Claude (data model, schema, mechanism)
- Extends: [0013](0013-house-model-wall-graph-floors-no-roof.md) (house model), [0011](0011-device-scope-v1.md) (device scope), [0021](0021-overlays-markers-and-heatmap.md) (overlays, heatmap), [0034](0034-future-proofing-presence-wifi-multi-instance.md) (presence, measurement points), [0046](0046-object-shape-kit.md) (object kinds). Wire format: [0068](0068-protocol-6.md).

## Context
1.3 adds a package of features in the spirit of the functional reference (SPEC §1): a room's
devices at once, dimming and blinds by dragging in the 3D view, camera snapshots, people in
their rooms, power and energy, appliances, a vacuum, a floor-plan underlay, stairs and floor
openings, two more roof shapes, any numeric sensor on the heatmap, and a slow screensaver
turn on a kiosk. Several of them need new house data: new object kinds, new enum variants
(roof shapes) and new optional fields.

A 1.2 build that reads a house with an unknown enum variant fails with a RON parse error
("unknown variant `Camera`"), which says nothing useful to the user.

## Decision
- [C] **Schema 2.** `SCHEMA_VERSION` goes from 1 to 2. Schema 2 is a strict superset of
  schema 1: it only adds optional fields (`serde(default)`, not written when unset) and enum
  variants. The 1 → 2 migration is therefore the identity: a schema-1 file is read as it is
  and gets `schema: 2`. A 1.2 build refuses a schema-2 file with its existing clear message
  ("house file has schema 2, this version of floorlight reads schema 1 to 1").
- [C] **Backup before migration** (SPEC §10.1) is unchanged: `io::load_with_backup` copies
  a schema-1 file to `backups/<stem>.migrate-<ms>.ron` before it is read; loading never
  writes the file; the next save writes `schema: 2`.
- [C] The example houses and the demo house move to `schema: 2`. The 1.0.2 fixtures stay
  at schema 1 and test the migration.
- [C] **Scope stays outside HA domains** (E10): no alarm panels, no automation editor, HA
  areas stay ignored (SPEC §5, §9). Every feature reads entities the user binds in the house
  file; nothing is discovered from HA areas.

- [C] **Floor-plan underlay.** `Floor.underlay: Option<Underlay { asset, px, origin,
  m_per_px, rotation_deg, opacity, locked }>` refers to an image in the hub's asset store by
  its content id (ADR 0068), so web clients see it too. Image pixels run right and down from
  `origin` (the top-left corner on the floor), the image turns counter-clockwise around it.
  The two-point calibration sets `m_per_px` from two image points and their real distance
  and keeps the first point where it was (`floorlight_house::underlay`). The editor draws it
  as one textured quad under the grid; locked underlays cannot be turned or calibrated.
- [C] **Heatmap sources.** Besides the built-in values, the heatmap shows room power and any
  numeric sensor kind (grouped by device class, else unit) bound to a room or placed as a
  measuring point (`Measurement.entity`). Points fill the rooms of their floor by
  inverse-distance weighting (power 2, a room's own points first, exact in the texel that
  holds a point) in a new render module beside the field (`heat/points.rs`); a room's own
  sensor wins over points. Known kinds have fixed scales, others use their data's range.
  The field is refilled only when a bound value changes (no per-frame work).
- [U] **Room switching opt-out** (owner decision E3, 2026-12-13). `Object.room_switch: bool`,
  `true` by default and not written then (schema 2 files stay as they are). `false` keeps
  the object out of the room's "All on", "All off" and brightness batches; it stays listed and
  switches on its own. Set in the object inspector (`EditCommand::SetRoomSwitch`).
- [C] **Kiosk screensaver.** `KioskSettings.orbit_s` (profile field `kiosk_orbit`, appended
  to `FieldKey`, `[kiosk] orbit_s`, off by default, 10–3600 s): after that idle time the
  house turns at the demo site's idle speed (ADR 0053: 4°/s, 30 FPS). Input stops it, a
  busy scene (another page, a panel, the editor, a camera flight) restarts the wait, and a
  dimmed or dark screen never turns, so the dim and night rules of ADR 0029 stay unchanged.

## Rationale
- One bump for the whole package keeps the version story simple: 1.3 reads every older
  file, a 1.2 app says "update" instead of a parse error.
- An identity step needs no `ron::Value` round trip, which cannot represent every enum
  form of the model.

## Consequences
- Mixed 1.2 / 1.3 installs: a house saved by 1.3 cannot be opened by 1.2 (the protocol bump
  of 0068 already makes app and hub update together).
- Tests: house `schema_1_file_migrates_to_2`, `newer_schema_is_refused_with_clear_message`,
  `old_files_are_written_as_1_0_2_wrote_them` (now with `schema: 2`), io
  `migration_writes_backup_first`.
