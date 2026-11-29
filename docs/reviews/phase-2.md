# Phase 2 review

- Date: 2026-11-29
- Reviewer: an independent agent (MASTER-PROMPT mode B), with a fresh context and read-only access
- Scope: all of phase 2 on `wp/2.4-sh3d` (main plus the stack #18 → #21), checked against SPEC, the ADRs, `phase-2-switching-editor.md`, the step plan and the executor's ledger
- Fixes: on `wp/2.R-review-fixes` (see the Status column)

## Commands run by the reviewer

| Command | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings` | clean |
| `cargo test --workspace --all-features` | 483 passed, 0 failed, 3 ignored |
| wasm32 check (protocol, core, ha, house, render, ui, sources) | passes |
| `cargo deny check` | ok (warnings for duplicate versions and one `license-not-encountered`) |
| `alloc_orbit` | 0 allocations in floorlight code; 26100 in 300 frames including wgpu (87.0 per frame; phase 1 had 71) |
| bench orbit (Mac, 1920×1080) | p50 0.38 ms, p95 0.38 ms, RSS 26 MiB, GPU 63.8 MiB |
| bench idle (Mac) | 0 idle frames, 0.23 % CPU |
| reviewer scratch tests (throwaway crate) | C1 and I4 reproduced |

## Findings

### Critical

| ID | Finding | Where | Status |
|---|---|---|---|
| C1 | Object ids are unique per floor only, but the viewer keys bindings and picks by `ObjectId` across the house. Two floors with object `lamp1` bound to different lights: both taps toggle the upper lamp, and the ground lamp never lights. This is hit by placing objects on a second floor or importing a multi-level SH3D file. | `crates/app/src/state.rs` (`set_scene`, `binding_of`), `crates/house/src/edit.rs` (`new_object`), `crates/house/src/model.rs` (`validate`), `crates/house/src/import/sh3d.rs` | fixed: object ids are validated house-wide; `new_object` and the SH3D importer number objects across the house; tests `object_ids_are_unique_across_floors`, `new_object_ids_are_unique_across_floors` |

### Important

| ID | Finding | Where | Status |
|---|---|---|---|
| I1 | `.sh3` import has no size limits: the file is read whole and `Home.xml` is inflated without a bound, so a deflate bomb OOMs a Pi or ZimaBoard. The import also runs on the UI thread. The node search is O(n²) and `repair` can loop up to 10 000 times. | `crates/app/src/import.rs`, `crates/house/src/import/sh3d.rs`, `crates/app/src/shell.rs` (`import_house`) | fixed: files above 256 MiB and `Home.xml` above 32 MiB (checked in the header and enforced while inflating) or 20 000 elements are refused with `ImportError::TooLarge`; DTDs are off; the repair loop is bounded by the element count (test `oversized_home_xml_is_refused`). The import still runs on the UI thread (bounded now; moving it off-thread is a later improvement) |
| I2 | Importing silently drops unsaved editor edits and the undo history (contradicts "edits are never lost"). | `crates/app/src/shell.rs` (`import_house`) | fixed: unsaved edits are saved before an import replaces the house (`save_before_replacing`, tested) |
| I3 | The touch PIN can be bypassed with a keyboard: `E` opens the full editor even with `--touch-editor` or `--kiosk`. | `crates/app/src/shell.rs` (`editor_key`) | fixed: with `--touch-editor` `E` opens the PIN pad, with `--kiosk` alone it does nothing; the full editor is unreachable there (`editor_key_action`, tested) |
| I4 | `EditStack` accepts edits that break the planar wall graph: collinear overlapping walls from unsnapped `New` points, segments through a node that are not split there, and `MoveNode` creating crossings without a shared node. | `crates/house/src/edit.rs` (`add_wall_chain`), `crates/house/src/walls.rs` | fixed: unsnapped points on a wall split it, segments are split at nodes they pass through, and every edit is refused with `walls-cross` if two walls cross, overlap or one ends on the other without a shared node (`walls_cross`; tests `collinear_chain_on_a_wall_does_not_overlap`, `segment_through_a_node_is_split_there`, `moving_a_node_into_a_crossing_is_refused`) |
| I5 | SH3D rooms follow the inner wall faces (thickness/2 off the centreline), but corners snap only within 2 cm, so real files produce rooms on orphan nodes. The test fixture puts rooms on the centrelines. The "walls first" comment is wrong. | `crates/house/src/import/sh3d.rs` | fixed: rooms are built in a second pass after all walls and snap to the nearest wall node within 0.75 × the thickest wall + 2 cm (test `rooms_on_inner_faces_snap_to_wall_nodes`) |

### Minor

| ID | Finding | Status |
|---|---|---|
| M1 | LED strips: the gizmo and touch moves change only `pos`/`yaw`, while the segments use `points`, so a strip cannot be moved. | fixed: `SetObjectTransform` moves and turns `points` too (`transforming_a_strip_moves_its_points`) |
| M2 | `config.toml` holding the PIN hash is written 0644; there is no attempt limit on the PIN pad. | fixed: config written 0600 (`config_is_written_owner_only`); 60 s backoff after 5 wrong PINs (`wrong_pins_back_off`) |
| M3 | `DeviceConfig::save` writes an empty file if serialisation fails (`unwrap_or_default`). | fixed: `save` returns the serialisation error instead of writing an empty file |
| M4 | The cutaway's outward normal is taken from the node centroid, which is wrong on some walls of L- and U-shaped plans; it could come from rooms. | fixed: the outward side comes from the room polygons, node centroid only as fallback (`outward_comes_from_the_room_on_l_shapes`) |
| M5 | Door leaves and window sashes use the floor slot, not their wall's slot, so they stand above a lowered plinth. | fixed: leaves use their wall's slot and are capped by it in the shader (`leaves_follow_their_wall_slot`) |
| M6 | Room focus with "All floors" active uses floor 0 only. | fixed: focus considers every floor in the "All" and exploded views (`room_focus_works_on_upper_floors_in_all_view`) |
| M7 | After an in-app import the camera is not re-framed; `--import` of a file without walls aborts at start. | fixed: `bounds_or_default` (10 × 10 m fallback) frames imports and `--import` of wall-less files |
| M8 | The kiosk file browser lists the directory on every egui frame. | fixed: the listing is cached until the directory changes (`listing_is_cached_until_the_directory_changes`) |
| M9 | The SH3D report counts harmless elements (`property`, `camera`, …) as skipped; group children without a `level` attribute land on floor 0. | fixed: settings elements are ignored, not reported; group children inherit the nearest `level` |
| M10 | The HA registry listing has no timeout, does an O(entities × devices) lookup and lists disabled entities. | fixed: 10 s timeout, hash-map device lookup, disabled entities filtered (`registry_times_out`, `disabled_entities_are_not_listed`) |
| M11 | `file-dialog` is a default feature; check that the text of ADR 0031 addendum 8 matches the enabled features. | checked: addendum 8 matches (`default-features = false`, `xdg-portal`, `file-dialog` default on); no change |
| M12 | Import is reachable only from the editor bar (the plan says "File → Import…"); this is not in the ledger. | fixed: an "Import …" button in the viewer (hidden with `--touch-editor`); kiosk imports save directly |
| M13 | Five "tests after code" rulings; the shell glue (import, E/PIN routing, save on import) has no tests. | fixed: the shell glue is pure functions with tests (`editor_key_action`, `save_before_replacing`, `import_routes`) |
| M14 | `alloc_orbit` counts the upload loops in the wgpu scope; the wgpu count per frame rose from 71 to 87. | fixed: uploads split into `stage_*` (counted as ours, zero allocations) and `flush_uploads` (wgpu) (`steady_orbit_render_path_zero_alloc`, `staged_uploads_wait_for_the_flush`) |

## Checked and OK (reviewer)

wasm rule and feature gates; per-frame path allocation-free (dhat, with deltas, door swing and cutaway); no locks; render on demand (idle 0 frames, tweens stop, wakes routed through `next_wake_ms`); GPU and Pi limits (RGBA32F slot texture via `textureLoad`, instance attributes, u16 indices); disconnect UX and the phase 1 carry-over (M1, M4, M6, M7, M10); EditStack rollback, undo and redo snapshots and the geometry cache (except I4 and C1); the touch scope check in `Editor::allowed`; PIN salt and constant-time compare, nothing logged; atomic save, backups and the migration backup; file browser confinement; SH3D robustness against NaN, missing `Home.xml`, non-zip input and broken XML; dependency pins and addenda 5–8.

## Plan deviations (reviewer's opinion)

Most rulings are justified (see the ledger). The following ones cost more than the ledger says:
- The 2.2.9 PIN hash should go with a 0600 file (M2).
- The touch scope sits in the UI, and the shell bypasses it (I3).
- 2.2.8 "edits are never lost" is not true for import (I2).
- The five tests-after-code rulings (M13).

Not recorded in the ledger:
- Import is reachable only from the editor bar (M12).
- The importer's room snapping and processing order (I5).
- The per-floor object-id assumption behind C1.
