# 0035. Texture limit: 2048 for content, 4096 for window-sized targets
- Status: Accepted by Claude under the owner's delegation (2026-11-28); open to objection
- Date: 2026-11-28
- Decided by: Claude [C]
- Supersedes: the "≤ 2048 textures" clause of [0003](0003-renderer-wgpu-winit-egui.md) (the rest of 0003 stays)

## Context
ADR 0003 caps the device limits to "V3D values (≤ 2048 textures)" and implements this as `Limits::downlevel_defaults()`, so `max_texture_dimension_2d = 2048`. SPEC §3 [U] also requires resolutions up to 2560 × 1440. The swapchain texture and the MSAA and depth targets are as large as the window, so with the 2048 cap:
- a 2560 × 1440 kiosk screen cannot be presented at all;
- on the Mac, a 1280 × 800 logical window on a Retina display is 2560 × 1600 physical pixels, and `Surface::configure` fails validation (found while implementing P1.6.1).

The cap and the resolution requirement contradict each other. Mesa reports 4096 as the maximum 2D image size for V3D 4.2 (Pi 4) and V3D 7.1 (Pi 5), in both `v3d` (GLES) and `v3dv` (Vulkan). 2048 was the conservative value from the interview notes ("2048/4096 max texture").

## Options considered
- **Keep 2048 and render at a reduced surface size** (render scale): 2560 × 1440 would always be upscaled from at most 2048 wide. On X11/Vulkan the swapchain extent must match the window, so it does not even work everywhere.
- **Lift the cap to the adapter's value**: no longer catches Pi breakage on the Mac or ZimaBoard.
- **4096 for the device, 2048 for content textures** (chosen).

## Decision
- The device is created with `max_texture_dimension_2d = 4096` (`MAX_SURFACE_DIMENSION`), or the adapter's value if lower. All other downlevel caps stay (1D/3D sizes, 15 inter-stage variables, buffer limits).
- Textures created from content (artwork, the heatmap field, the shadow map, glyph atlases) stay ≤ 2048 (`MAX_ASSET_TEXTURE`). Code that creates such a texture checks against this constant.
- Only window-sized render targets (surface, MSAA colour, depth) may exceed 2048.
- If a window is larger than the device limit (for example a 5K display), the surface is scaled down uniformly with `fit_surface` and the compositor stretches it.

## Consequences
- 2560 × 1440 works on every venue; Retina windows on the Mac work at full resolution.
- The 4096 value is **unverified on Pi hardware** (no Pi yet). P7.9.1 must check `max_texture_dimension_2d` on Pi 4 (GLES and Vulkan) and Pi 5.
- CLAUDE.md's "Textures ≤ 2048" rule now reads "content textures ≤ 2048; window-sized targets ≤ 4096".
