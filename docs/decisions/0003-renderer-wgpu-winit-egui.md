# 0003. Renderer: wgpu, winit and egui
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Claude (see bullets)

## Context
floorlight needs a light 3D renderer plus 2D UI in one window. It has to run on a Pi (V3D GPU), on macOS (Metal) and in the browser.

## Options considered
- [P] **Own renderer on wgpu + winit, with egui (egui-wgpu/egui-winit) in the same window** (chosen): one GPU stack for every platform, and an immediate-mode UI.
- Full-screen post-process edge detection: too costly on the Pi. Rejected in favour of **precomputed feature-edge line meshes** [C].
- `Limits::default()`: breaks on V3D. Rejected in favour of capped limits [C].

## Decision
- [P] **Render on demand.** A frame is drawn only on a state change, on input, or while an animation runs (inertia, wall cutaway, door swing, floor switch). The redraw policy under live HA traffic is in 0006.
- [C] Pi limits apply on every platform:
  - limits come from `adapter.limits()`, capped to V3D values (≤ 2048 textures, ≤ 15 inter-stage variables) — *texture clause superseded by [0035](0035-texture-limit-for-window-sized-targets.md): 2048 for content textures, 4096 for window-sized targets*
  - u16 indices unless `FULL_DRAW_INDEX_UINT32` is present
  - manual adapter choice, with a GL fallback
- [C] Backend defaults: GLES on Pi 4, Vulkan on Pi 5, Metal on macOS, WebGPU→WebGL2 on the web.
- [C] Geometry is split in two layers:
  - static: instanced blocks, wall meshes and feature-edge lines, rebuilt only on edit
  - dynamic: markers and later persons; it never triggers a mesh rebuild
- [C] MSAA 4×. Quality presets Low / Medium / High / Auto control MSAA on/off, the shadow map (1024/2048) and the render scale (0.75–1.0).
- [C] Picking uses a CPU ray against per-object AABBs or OBBs. There is no GPU readback.

## Rationale
- V3D is tile-based, so 4× MSAA is nearly free in tile memory.
- Feature-edge lines give crisp edges cheaply.
- Enforcing the Pi limits everywhere catches Pi breakage on dev machines, even without a Pi.

## Consequences
- winit has no KMS backend, so kiosk needs the cage compositor (see 0029).
- wgpu majors arrive every 3–4 months, and winit 0.31 is coming. Versions are pinned and upgraded deliberately (see 0031).
