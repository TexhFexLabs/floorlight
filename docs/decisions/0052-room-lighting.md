# 0052. Room lighting: face light, lamp light, contact shadows
- Status: Accepted, contact shadows under Auto on low-power Intel iGPUs superseded by [0059](0059-no-contact-shadows-on-low-power-igpus.md) (owner decision, 2026-12-02: options 1 + 3 of the 3D depth demo plus room-bound lamp light, everywhere; the details delegated to Claude)
- Date: 2026-12-02
- Decided by: Owner (face light, lamp light that stays in its room, contact shadows at High); Claude (L1–L3 mechanism, numbers, tiers)
- Supersedes: the line "There is no dynamic light per lamp" of [0019](0019-lighting-glow-and-sun-shadows.md), and the SSAO line of [0045](0045-quality-ultra.md) (SSAO is no longer Ultra-only). Extends [0042](0042-scene-cache-and-backdrop-blur.md) (scene cache) and [0049](0049-auto-quality-on-low-power-igpus.md).

## Context
Until 1.0 the 3D view was lit by one fixed key light (or the sun by day, a flat 0.45 at night), and lamps only glowed: a billboard, a floor decal, a cone. The owner looked at four depth options in an interactive demo and chose face lighting, contact shadows and lamp light that lights its room, on every client (web included, adapted).

## Options considered
- [U] **Lamp light that stays in its room** (chosen) vs. a light per lamp with a shadow map each: shadow maps per lamp are far beyond the Pi and ZimaBoard budgets; walls must still stop the light, so the room decides.
- [C] **A uniform array of lights** (chosen) vs. a storage buffer or clustered lighting: WebGL2 has no storage buffers, and a house has at most a few dozen lamps.
- [C] **The Ultra SSAO path at High** (chosen) vs. baked AO or a depth pre-pass: the SSAO already exists, runs only on scene frames (the scene cache keeps UI-only frames cheap), and needs no new geometry.

## Decision
- [U] **L1 face light.** Every face (walls, floors, objects) is lit by a hemisphere light (sky above, ground below) plus the sun's Lambert term, shadowed by the sun's map by day. Strength and colour follow the real sun elevation from Home Assistant: a low sun is warmer and weaker, from about 35° up it has the old full strength (0.8). Twilight (sun from −6° to 3°, HA's `day` set) blends into night; at night a calm, slightly cool moonlight (about the old flat 0.45, never darker) keeps everything readable. Without a sun (no HA location) the fixed key light stays, as a hemisphere plus key with the old look. Computed on the CPU when the sun changes (`lighting::face_light`), passed in the light uniform; no per-frame cost besides the shader.
- [U] **L2 lamp light.** Every lamp emitter whose entity is on is a light. Colour and strength come from the emitter's emissive, which the UI already sets from HA (`rgb_color` / `color_temp_kelvin`, white by default, × `brightness`), so the light follows the lamp like the glow. A lamp on a smart plug (a lamp object bound to a `switch` or `input_boolean`) is a light too: on = warm white at full brightness, off = no light. Shape by lamp kind: ceiling a wide downward cone (45°/88°), pendant a focused downward cone (28°/62°), spot a narrow cone along its own axis (14°/28°), floor lamp an omni light weighted upward, LED strip a line light per segment, table and generic lamps omni. Falloff: inverse square, softened within 0.6 m, with a smooth cutoff at the range (2.5–6 m by kind). Lamp light lights a surface at least like a 22 % grey (`LAMP_MIN_ALBEDO`), so the warm pool shows on the near-black floors of the dark themes too. No per-lamp shadow maps.
- [C] **Room-bound.** Walls, floors and objects carry a room key: `0` outside every room, `1..254` the rooms in house order, `255` never lit (roofs). The house build records the room each wall side and floor slab vertex faces (`FloorGeometry::wall_rooms`, `floor_rooms`; a wall side is probed 5 cm in front of each triangle), objects take the room of their centre. A light reaches only fragments of its own room, so walls stop it; outside faces and garden objects belong to key 0 with garden lamps. **Spill:** an open door between two rooms adds a weak omni light in the doorway on the neighbour's side (15 % of what reaches the door, 2.2 m range); a door with a contact sensor spills only while its leaf is open.
- [C] **Upload.** Up to 32 lights in one uniform buffer (binding 8, about 3 KiB: count, a start/count per room key, the lights sorted by room), so each fragment loops only over its room's lights. Low and Medium take 8. More lamps on than slots: the brightest lamps win, spills go first. The uniform is rebuilt and uploaded only when a light or a door changes, without allocating (the dhat orbit test toggles lamps and a door every frame). WebGL2-compatible: uniform buffer, all `vec4`.
- [U] The lamp glow (billboard, decal, cone, line) stays and still follows the brightness.
- [U] **L3 contact shadows.** The SSAO of Ultra runs at High as well: half resolution, 8 samples, now with a bilateral 4 × 4 blur (the AO target carries the eye distance, so the blur stops at depth jumps instead of making halos). Off at Low and Medium. Never on the GL backend (WebGL2 cannot sample a multisampled depth texture), so the web client has it only where Auto picks High (WebGPU).
- [C] `Renderer::draw_calls_last_frame` counts the scene's geometry draws only; the three full-screen SSAO passes are counted by `ssao_runs`.

## Quality tiers

| Level | Face light (L1) | Lamp lights (L2) | Contact shadows (L3) |
|---|---|---|---|
| Low | yes | 8 | off |
| Medium | yes | 8 | off |
| High / Auto (desktop) | yes | 32 | half-res SSAO, bilateral blur |
| Ultra | yes | 32 | as High (on the supersampled scene) |
| Web (WebGL2) | yes | 8 (Auto = Low) | off |

## Cost
- L1: a few ALU instructions per fragment more than the old key light; the shadow lookup now runs only where the sun reaches the face.
- L2: per fragment a loop over the lights of its room only (0 in an unlit room). Memory: one 3 KiB uniform; per vertex 4 bytes more (`MeshVertex::room`).
- L3: three full-screen passes at half resolution per scene frame (none on UI-only frames), two half-size `Rg16Float` targets and a readable multisampled depth.
- Measurements (bench house, 1920×1080): see the PR and `docs/perf/`; no budget was loosened.

## Rationale
- The room key gives the look of walls that stop light for the price of one integer per vertex, without shadow maps, and keeps the per-fragment loop short.
- The emissive is already the lamp's colour × brightness from HA, so the light needs no new state path in the UI.
- Reusing the SSAO keeps one AO implementation for High and Ultra.

## Consequences
- Every render snapshot changed (the look changes on purpose); new snapshots `lamp_light_off_night`, `lamp_light_night_on`, `lamp_light_day_on`, `contact_shadows_high`.
- Light passes through closed doors that have no contact sensor (a door without a leaf is drawn open).
- Rooms past key 254 (a house with more than 254 rooms) get no lamp light.
- Tests: render `lighting::*`, `lamps::*`, `quality::contact_shadows_at_high_and_ultra_only`, pipelines `lamp_lights_follow_state_and_quality`, snapshots `lamp_light_stays_in_its_room` (the neighbour room is asserted unchanged), `contact_shadows_at_high`; house `vertices_know_the_room_they_face`.
