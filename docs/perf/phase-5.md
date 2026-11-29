# Phase 5 performance: glow, sun shadows, quality

Budgets: SPEC §7 and `budgets.toml`. The ZimaBoard is the authority (Intel HD Graphics 500, Vulkan, 1920×1080); Mac numbers are report-only and measure the CPU side of a frame.

## Lamp glow (P5.1.1)

| Venue | `orbit` p95 | `orbit-lit` p95 (all 40 bench lamps glowing) | Budget |
|---|---|---|---|
| ZimaBoard (PR #39 bench job) | 7.62 ms | 7.62 ms | 16.7 ms ✓ |
| Mac M4 Pro | 0.38 ms | 0.38 ms | report-only |

The glow pass adds one instanced quad draw (plus one cone draw if the house has spots). `alloc_orbit` runs with every lamp on: 0 allocations in floorlight code per frame.

## Sun shadows (P5.2.2)

The orbit scenarios use a fixed sun (az 200°, el 35°) and re-render the 2048² shadow map every 60 frames. Shadow-map frames are excluded from the orbit p95 and reported separately (report-only).

| Venue | `orbit` p95 (no shadow pass) | shadow-map frame p95 | renders |
|---|---|---|---|
| ZimaBoard (run 46304768150) | 12.38 ms (`orbit-lit` 12.62 ms; 7.62 ms before shadows) | 23.12 ms (`orbit-lit` 21.38 ms) | 15 |
| Mac M4 Pro | 0.38 ms | 0.38 ms | 493 |

The sun costs about 4.8 ms per frame on the ZimaBoard (3×3 PCF in every wall, floor and block fragment), leaving 4.3 ms of the 16.7 ms orbit budget. A frame that re-renders the map takes ~23 ms; that happens only when the sun moves ≥ 1° (every few minutes), on edits and during door/window swings. Low quality (1024² map, scale 0.75) is the lever if a later phase needs the headroom.

## Sun tick (P5.2.1)

`idle-live` CPU on the Mac, 60 s windows, before/after the 60 s sun tick: 0.62 / 0.60 % → 0.62 / 0.63 % (noise).

## Quality presets (P5.3.2)

| Venue | `orbit --quality low` | `orbit --quality high` |
|---|---|---|
| Mac M4 Pro | 0.38 ms | 0.38 ms |
| ZimaBoard | run by hand: `gh workflow run bench.yml` with `--quality` (not part of the default job) | |

Auto starts at High on the ZimaBoard (Intel, Vulkan) and at Low on GL or V3D (Pi).
