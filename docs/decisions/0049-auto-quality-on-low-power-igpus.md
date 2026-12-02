# 0049. Auto quality on low-power iGPUs
- Status: Accepted (owner decision, 2026-12-01, preview 5)
- Date: 2026-12-01
- Decided by: Owner (quality must not get worse on good systems; weak systems may be tuned; 1024² shadows on weak iGPUs); Claude (measurements, detection)
- Supersedes: the shadow-map line of [0019](0019-lighting-glow-and-sun-shadows.md) for this case only. Extends SPEC §8 (quality presets) and [0024](0024-performance-budgets-and-measurement.md).

## Context
At preview 5 the redesign missed three ZimaBoard budgets at High (Auto). Bench experiments on the board (HD Graphics 500, 1920×1080, `FLOORLIGHT_BENCH_TWEAK`) split the cost of High against Medium:

| ZimaBoard, High | orbit p95 | tap → visible p95 |
|---|---|---|
| as built (2048² shadow, blur under the glass only) | 18.38 ms ✗ | 24.62 ms ✗ |
| 1024² shadow, blur unchanged | 14.88 ms ✓ | 17.88 ms ✓ |

The 2048² shadow map costs about 4.5 ms per frame on this GPU. Its look differs little from 1024² with 3×3 PCF at this resolution. The owner chose: same quality on good systems, tuned on weak ones.

## Decision
- [U] When the quality preference is **Auto** and the adapter is a low-power Intel iGPU, High uses the 1024² shadow map. Everything else of High stays (MSAA 4×, render scale 1.0, backdrop blur).
- [C] Low-power iGPU = adapter name with `(APL` / `(GLK` (Apollo Lake, Gemini Lake), or HD Graphics 500/505, UHD Graphics 600/605 (`floorlight_render::low_power_igpu`).
- [C] A level picked by hand (High, Medium, Low) always uses its preset unchanged. Every other adapter (the Mac, desktop GPUs, Iris Xe) keeps 2048² at High.
- [C] The bench resolves Auto the same way (`QualitySettings::auto`), so the ZimaBoard numbers measure what the app runs.

## Consequences
- The ZimaBoard's orbit and tap budgets are met again without loosening a budget. `ui-anim` (blit + egui) is still over 8.3 ms and is fixed before P8.14.2 (owner, preview 5).
- New weak adapters need an entry in `low_power_igpu`. A future measured Pi 5 class may join with the same rule.
