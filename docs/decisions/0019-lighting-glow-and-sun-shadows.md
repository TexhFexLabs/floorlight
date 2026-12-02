# 0019. Lighting: lamp glow and sun shadows
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
- Lit lamps should glow, and the live sun should shine through the real windows.
- All of this must stay within Pi budgets and keep idle at 0 frames.

## Options considered
- [P] **Cheap lamp glow; sun = one directional light + shadow map** (chosen) vs a dynamic light per lamp: per-lamp lights are a non-goal.
- [U] **Sun live only** (chosen) vs a time scrubber: the owner chose live only. The shadow map then rarely updates, which keeps it cheap.
- [U] **No roof, invisible ceiling slab per floor** (chosen; see 0013).

## Decision
- [C] Lamp glow is a billboard glow, a floor decal and an optional cone, blended additively. There is no dynamic light per lamp. *Superseded by [0052](0052-room-lighting.md): every lit lamp also lights its own room.*
- [C] The sun position comes from HA `get_config` (lat/lon/elevation/time zone) and the house's north angle. It is computed with `solar-positioning` 0.8 (NREL SPA, pinned).
- [C] One directional light uses a 2048² shadow map (1024 on lower presets) with 3×3 PCF. Under Auto, High on a low-power iGPU uses 1024² ([0049](0049-auto-quality-on-low-power-igpus.md)).
- [C] The shadow map is re-rendered only when the sun moves more than 1° (about every 4 minutes) or the geometry changes. Otherwise it is cached. This replaces the earlier 0.25° (Consistency pass), to match the owner's "only every few minutes".
- [U] The sun is live only, with no time scrubber.
- [U] The per-floor ceiling slab casts shadows, so the sun enters only through windows.

## Rationale
One cached shadow map is affordable on V3D. Glow without lighting maths keeps the fragment cost flat.

## Consequences
- Themes can switch automatically at sunrise and sunset from the same sun data (see 0017).
- Shadows can lag the true sun by up to 1°, which is acceptable for a live-only sun.
