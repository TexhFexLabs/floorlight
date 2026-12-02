# 0017. Visual style and themes
- Status: Proposed (pending owner approval); theme bullet superseded by [0041](0041-themes-v2.md)
- Date: 2026-11-28
- Decided by: Owner (themes); style direction from SPEC §1 (no marker)

## Context
floorlight must look clean and read clearly on a Pi. NeonPlan 3D, a browser-based HA panel, is the functional reference.

## Options considered
- **Blueprint style: true-3D blocks, crisp edges, flat colours** (chosen): cheap to render and easy to read.
- Photorealism, PBR, a dynamic light per lamp, global illumination: rejected (SPEC §5 non-goals).

## Decision
- Walls, furniture and devices are true-3D blocks with crisp edges and flat colours. The look is not photorealistic.
- floorlight takes no code, assets or branding from NeonPlan.
- [U] Themes:
  - Blueprint dark and Blueprint light
  - optional automatic switching at sunrise and sunset, with a manual override
  - palettes in theme files, so custom themes are possible

## Rationale
- The flat style matches the edge-line renderer (see 0003) and Pi budgets.
- Theme files keep house-specific taste out of code.

## Consequences
- Theme files are part of the `.floorlight` bundle (see 0026).
- Look and feel is checked at an owner checkpoint (optics from screenshots).
- The blueprint style and NeonPlan as the functional reference (no code, assets or branding taken) are [P], from the brief.
