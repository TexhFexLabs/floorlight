# 0042. Scene cache and backdrop blur
- Status: Accepted (owner decision, 2026-11-30, redesign planning)
- Date: 2026-11-30
- Decided by: Owner (blur only at quality High); Claude (mechanism, new bench budget)
- Extends: [0003](0003-renderer-wgpu-winit-egui.md) (render on demand), [0024](0024-performance-budgets-and-measurement.md) (a new bench scenario with its own budget)

## Context
Every redraw today renders the full 3D scene and then egui on top (`ui/src/app/shell.rs` `redraw` → `renderer.render` → `draw_egui` with `LoadOp::Load`). That was fine while the UI was mostly static. The redesign adds hover fades, sliding pills, panel slides and number count-ups. Each of those frames would re-render the whole scene (shadows, glows, MSAA), which costs the most on a Pi and wastes power at 120 Hz on a Mac.

The design's glass panels use `backdrop-filter: blur`, which egui cannot do.

## Decision
- [C] **Scene cache:**
  - The renderer renders the scene into a persistent, window-sized colour texture (`scene_tex`, render-scale aware, ≤ 4096 per ADR 0035).
  - A frame is classified as **scene** (camera, slots, instances, sun, heat, viewport or quality changed; an animation in the scene) or **UI-only** (anything else that asks for a repaint).
  - A scene frame renders into `scene_tex`. Every frame then blits `scene_tex` to the surface (one full-screen triangle) and paints egui with `LoadOp::Load`.
  - The renderer counts scene renders (`scene_renders`, like `shadow.renders`), so tests can assert that a hover does not render the scene.
- [U] **Backdrop blur at quality High only:**
  - `QualitySettings` gains `backdrop_blur: bool` (High: on; Low, Medium: off; Auto follows its level).
  - When on, a dual-Kawase chain (downsample ½ → ¼ → ⅛, upsample to ¼) is computed **only after a scene frame**, never on UI-only frames.
  - The result is registered once as an egui native texture (`egui_wgpu::Renderer::register_native_texture`, updated when resized).
  - `ds::GlassPanel` paints a rounded mesh that samples it with screen-space UVs, then the `glass` tint and the hairline on top.
  - When blur is off, `GlassPanel` paints the tint at 88–90 % opacity (the mockup's note allows this).
- [C] **New bench scenario `ui-anim`** (static scene; a pointer sweeps over the tool column and a detail panel opens and closes):

  | Venue | `ui_frame_p95_ms` |
  |---|---|
  | ZimaBoard | 8.3 (120 Hz capable) — *on low-power iGPUs: superseded by [0050](0050-ui-anim-budget-on-low-power-igpus.md) (16.7)* |
  | Pi 5 / Pi 4 | 16.7 (unverified) |

  The existing budgets are unchanged; `orbit` and `orbit-lit` now include the blit.

## Rationale
- A blit plus egui costs a small fraction of a scene frame, so UI animations become cheap on every GPU, including the Pi's tile-based V3D.
- The cached texture is also the blur input, so blur costs one chain per scene change, not per frame.
- Blur only at High keeps the Pi and kiosk paths free of extra passes.

## Consequences
- Memory: one extra window-sized RGBA8 texture (8.3 MB at 1080p) plus at most 2.8 MB for the blur chain. This is inside the 250 MB RSS budget; measured in P8.8.6.
- The MSAA resolve target becomes `scene_tex`. The existing render-scale path (`scaled`) folds into it.
- The web client uses the same path (WebGPU and WebGL2 both support the blit; blur on WebGL2 follows the quality setting like everywhere else).
- Render snapshot tests render through `scene_tex`; a new snapshot covers a blurred glass panel over the bench house.
