# 0077. The neon plan look: an edge halo at every level, dark bodies, brighter pools
- Status: Proposed (owner request, 2026-12-13; the look and the numbers are confirmed at the rc.3 preview)
- Date: 2026-12-13
- Decided by: Owner (the scene should look like a neon 3D floor plan, also in the default black theme and on phones); Claude (technique, numbers, which themes glow)
- Supersedes: in [ADR 0056](0056-themes-v3.md) addendum 2, "the edge glow only at Ultra" now covers the wide glow only; a glowing theme's lines get the halo below at every level. The "nothing is drawn at Low, Medium or High" line of the theme guide goes with it. [ADR 0060](0060-design-system-v2.md): Mono Dark gets `edge_glow = 0.4`; its colours stay.

## Context
The owner finds the 3D scene boring, also in Mono Dark: it reads as flat grey blocks, not as a lit plan. Neon's glow is drawn at Ultra only (ADR 0056 addendum 2), so phones (Mobile), the HA panel and every device at Auto never show it.

Reference renders and smart-home floor plans (neon/holographic floor plans, the Home Assistant 3D floor plan cards NeonPlan 3D and Floor3DX) share these traits: a near-black background; thin, bright outlines with a soft bloom; dark or glass-like wall bodies, so the lines carry the shape; a faint floor grid; lit rooms as coloured pools of light on the floor; halos at the lamps. floorlight already has the grid, the lamp halos and the room-bound lamp light (ADR 0052, 0064). The missing parts were the glow on the lines below Ultra and the dark bodies.

The wide Ultra glow is one more draw of wide quads (7 px half width per edge-width pixel). It cost the ZimaBoard about 4 ms at forced High (addendum 2), so it stays at Ultra.

## Decision
- [C] **Edge halo, at every level.** For a theme with `edge_glow > 0`, the edge pass itself widens its quads to `HALO_HALF` = 4 px per edge-width pixel and adds a Gaussian falloff (`exp(-6d²)`) around the core. Strength = `edge_glow` × 0.6 × a per-kind factor (walls and lamp symbols 1, floor outlines and door swings 0.55, footprints 0.4), faded on dimmed floors. The pass blends premultiplied (colour One / OneMinusSrcAlpha): the core blends over as before, the halo adds. No extra draw, pass, target or memory. The x-ray pass keeps the narrow quads (`vs_hidden`).
- [C] `QualitySettings::edge_halo` turns the halo on per level. It is on at every level, Low and Mobile included. The renderer writes the strength (`edge_glow`, or 0 where the level turns the halo off) into `colors.params.y` when the level or the theme changes, never per frame.
- [C] **Neon bodies** (shader only, every level, scaled by `neon_look = clamp(2 × edge_glow, 0, 1)`): wall sides fall 75 % toward the background, wall tops 30 %, parts 45 % (their emitters keep their colour). Faces seen nearly edge-on catch a faint rim in the edge colour (`0.12 × edge_glow × (1 − |n·v|)⁵`), so walls read as dark glass. There is still no real transparency (design rule U8).
- [C] **Brighter pools**: on floor slabs the lamp light grows by up to 50 % (× `neon_look`).
- [C] **Which themes glow**: Neon `edge_glow` 0.5 → **0.6**. Mono Dark (the default dark theme) gets **0.4**: soft white lines on dark bodies. Every other theme keeps 0 and renders as before (the snapshots of the non-glowing themes are unchanged).
- [C] **Ultra** keeps the wide glow pass on top (ADR 0056 addendum 1), for every glowing theme, Mono Dark included.
- [C] The bench tweak `halo` measures a glowing theme (0.5) at the level as it is; `nohalo` turns the halo off; `edgeglow` still forces the wide glow.

## Measured
Mac M4 Pro, Metal, 1920 × 1080, bench house, `cargo xtask bench --scenario orbit`, tweak `none` → `halo`:
- Mobile: p50 0.38 → 0.38 ms, p95 0.62 → 0.62 ms; frames in 10 s 21 992 → 20 933 (mean +5 %).
- Low: p50 0.38 → 0.38 ms, p95 0.38 → 0.62 ms; frames 31 092 → 28 786 (mean +8 %).

**Not measured yet**: ZimaBoard, Pi and iPhone. Mono Dark is the default dark theme, so a ZimaBoard or Pi kiosk at Auto (Low) now draws the halo. Run the bench workflow there with `FLOORLIGHT_BENCH_TWEAK=halo` against `none` before the release. If a budget is missed, set `edge_halo: false` for Low (one line in `quality.rs`) and report the numbers to the owner; the budgets do not change.

## Consequences
- Phones, the HA panel and every Auto device show Neon and Mono Dark as a glowing plan; Ultra adds the wide glow.
- The edge quads of glowing themes are wider, so the edge pass shades more fragments, about the halo width over the core width. The rest of the look is a few more ALU instructions in the wall and part shaders.
- The render path stays allocation-free (the dhat orbit test runs with a glowing palette). No new dependency, no protocol change (`edge_glow` already travels in `ThemePalette`).
- New snapshots `neon_plan_mobile` and `mono_dark_plan_mobile`; `neon_glow_ultra` changes. Metal references from the Mac; lavapipe references rendered in an x86_64 Ubuntu 24.04 container with mesa lavapipe, as CI runs them. The snapshots of the other themes are unchanged.
