# Phase 2 – Switching and editor

**Goal:** every V1 device kind can be placed and operated, and a house can be drawn from scratch in the app or imported from Sweet Home 3D.

Legend: see [phase 1](phase-1-foundation.md). The step-level plan is written when this phase starts.

---

## WP2.1 Device kinds and interaction · branch `wp/2.1-devices`

### P2.1.1 DeviceKind trait, registry, switch and generic · M
- **Crates:** core, ui, render.
- **Accept:**
  - `trait DeviceKind` covers:
    - `id()`
    - `matches(domain, attrs)`
    - `visual(&EntityState) -> VisualState`, which drives colour, emissive and animation targets
    - `on_tap() -> Option<Command>`
    - `panel(&mut egui::Ui, &EntityState) -> Vec<Command>`
  - `DeviceRegistry` resolves the kind per object (explicit choice, otherwise first match).
  - The `switch` kind and the generic on/off kind exist.
  - Everything else is display-only.
  - Unit tests cover kind resolution.
- **Deps:** P1.7.1

### P2.1.2 Light kinds · M · 👤
- **Accept:**
  - Lamp types: ceiling/pendant, floor/table, spot, LED strip (a polyline object) and generic.
  - Emissive colour comes from `rgb_color`, `hs_color` or `color_temp_kelvin`, with brightness as intensity.
  - Off means a neutral palette colour.
  - Snapshot tests show each type on and off.
  - 👤 Screenshots for optics feedback.
- **Deps:** P2.1.1

### P2.1.3 Door and window swing animation · M · 👤
- **Accept:**
  - Each opening with a `contact` entity animates its leaf around the hinge pivot from P1.5.3: 90° for doors, 30° tilt for windows, 300 ms ease-out.
  - The animation system keeps requesting frames only while an animation runs.
  - Idle returns to 0 frames afterwards (bench).
  - Snapshot tests show open and closed states.
- **Deps:** P2.1.1, P1.5.3

### P2.1.4 Tap, long press and confirmation · S
- **Accept:**
  - Tap below the 8 px threshold calls `on_tap`.
  - Long press of 400 ms, or a right click, opens the panel.
  - A drag never toggles.
  - A `requires_confirmation` hook exists (used in phase 7+).
  - Gesture tests are input-replay tests with synthetic events.
- **Deps:** P2.1.1

### P2.1.5 Detail panel · M · 👤
- **Accept:**
  - Layout is a side panel when width ≥ height, otherwise a bottom sheet.
  - The light panel shows only the controls in `supported_color_modes`: brightness slider, colour-temperature slider (min/max from attributes) and colour wheel.
  - Sliders send at most 1 command per 100 ms and always send the final value.
  - Works at 800×480 and at 1080×1920 (portrait).
  - 👤 Usability check.
- **Deps:** P2.1.2, P2.1.4

### P2.1.6 Disconnect user experience · S
- **Accept:**
  - On `ConnectionState ≠ Connected`, a banner appears, entity visuals are desaturated, and taps and panels are disabled with a tooltip explaining why.
  - Reconnect restores everything without a restart.
  - Integration test with `drop_after`.
- **Deps:** P2.1.5

## WP2.2 Editor · branch `wp/2.2-editor`

### P2.2.1 Editor mode, plan view and undo · M
- **Accept:**
  - The editor uses a top-down orthographic camera, a grid of 10 cm by default (configurable), and a selection model.
  - `EditCommand` uses an apply/revert stack with undo and redo (Ctrl/Cmd+Z, Shift+Z), 200 steps deep.
  - The 3D preview updates live, and meshes are rebuilt only for floors that changed.
- **Deps:** P1.5.4, P1.6.5

### P2.2.2 Wall drawing tool · L · 👤
- **Accept:**
  - Click-click polyline drawing; Esc or double click ends it.
  - Snapping priority:
    1. endpoint
    2. point on a wall
    3. right angle to the previous segment
    4. 15° steps
    5. grid
  - Alt disables snapping.
  - Live length label; typing a number while drawing sets an exact length.
  - Default thickness: 0.24 m for exterior walls, 0.115 m for interior walls (exterior is detected after rooms exist, and can be changed per wall).
  - New walls join existing nodes.
  - 👤 Owner draws their own house.
- **Deps:** P2.2.1

### P2.2.3 Room detection · M
- **Accept:**
  - A double click inside a region finds the smallest enclosing face of the planar wall graph.
  - Rooms get a name and an id.
  - Open regions report "not closed" and highlight the gap.
  - Tests cover nested rooms, a shared wall, and an L-shape.
- **Deps:** P2.2.2

### P2.2.4 Openings tool · M
- **Accept:**
  - Doors and windows are placed on a wall, with drag along the wall.
  - Editable fields: width, height, sill, hinge left or right, swing inward or outward, contact entity.
  - Invalid positions are rejected with a message.
- **Deps:** P2.2.2, P1.5.3

### P2.2.5 Floors management · S
- **Accept:** add, rename, reorder and delete floors (with confirmation); edit elevation and height; floor switcher in the editor and the viewer.
- **Deps:** P2.2.1

### P2.2.6 Object library and transforms · M
- **Accept:**
  - Primitives: box and cylinder.
  - Multi-box presets: sofa, bed, table, kitchen, cabinet, TV, speaker, soundbar, server/rack.
  - Lamp objects and sensor objects; sensors carry pose and an optional FOV.
  - Gizmo for move, rotate (snapping to 15°) and scale; numeric fields with 1 cm precision.
- **Deps:** P2.2.1

### P2.2.7 Entity assignment · S
- **Accept:**
  - The picker searches by friendly name, entity id and domain, and filters to kinds the object accepts.
  - It tries the HA device and entity registry first and falls back to the state list when not allowed.
  - Assignment is stored as `Entity("…")`.
- **Deps:** P2.2.6

### P2.2.8 Save with basic backups · S
- **Accept:**
  - Save writes atomically and first copies the previous version to `backups/` (last 20 kept).
  - On load, `schema` migration writes a backup first.
  - Tests: a crash during the temp-file write leaves the old file intact.
- **Deps:** P2.2.1

### P2.2.9 Touch editor mode with PIN · S · 👤 🧪
- **Accept:**
  - Touch mode allows only moving objects and assigning entities.
  - It is unlocked by a 4–8 digit PIN, stored as a salted SHA-256 hash in the device config.
  - It auto-locks after 2 min idle.
  - 🧪 touch hardware needed. Until then it is tested with mouse emulation only.
- **Deps:** P2.2.6, P2.2.7

## WP2.3 Views · branch `wp/2.3-views`

### P2.3.1 Wall cutaway · M · 👤
- **Accept:**
  - Walls whose outward normal faces the camera (dot product > 0.2) drop to a 0.30 m plinth with a 250 ms animation.
  - Toggles: auto, all high, all low.
  - Snapshot tests from four camera angles.
- **Deps:** P1.6.3

### P2.3.2 Floor views and exploded view · M · 👤
- **Accept:**
  - Normal view: the active floor is shown, floors above are hidden, and floors below are dimmed to 25 %.
  - Exploded view: floors are stacked with a 1.5× height gap, walls are forced low, and only overlays marked "important" show.
  - Switching floors is animated (300 ms).
- **Deps:** P2.3.1

### P2.3.3 Saved views and room focus · S
- **Accept:**
  - A home view per floor plus named views, stored in the house file.
  - Double-tapping a room floor animates the camera to that room's bounds.
  - Double-tapping outside returns to the previous view.
- **Deps:** P2.3.2

## WP2.4 Sweet Home 3D import · branch `wp/2.4-sh3d`

### P2.4.1 SH3D importer · M · 👤
- **Crates:** house (feature `import-sh3d`; deps `zip` 9, `roxmltree`).
- **Accept:**
  - Parses `Home.xml` from a `.sh3` file: levels → floors, walls (`xStart`, `yStart`, `xEnd`, `yEnd`, `thickness`, `height`), doors and windows → openings, rooms → rooms, furniture → box objects using their size and angle. Converts cm to m.
  - Unknown items are counted and reported.
  - Fixture: a small `.sh3` created for the tests (CC0).
  - 👤 Optionally, the owner tests one of their own files.
- **Deps:** P2.2.3, P2.2.4

### P2.4.2 Import user interface · S
- **Accept:**
  - On desktop, a file dialog via `rfd` (feature `file-dialog`, which needs an ADR 0031 addendum).
  - In kiosk mode, an in-app file browser limited to `/media` and `/run/media`.
  - The result opens in the editor as a new house.
- **Deps:** P2.4.1
