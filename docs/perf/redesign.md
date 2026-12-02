# Redesign performance report (P8.8.6)

Phase 8 (UI redesign) measured on `wp/8-redesign` at `923ac65` + the bench workflow inputs, 2026-12-01. Same reference scene and resolution as [v1.md](v1.md): `examples/houses/bench.ron` at 1920×1080. Limits are in `budgets.toml`; **no budget was loosened.**

**Result: three ZimaBoard budgets are missed at quality High (Auto). The cause is the backdrop blur (P8.2.2): at quality Medium (no blur) orbit and toggle are back in budget. `ui-anim` misses at both levels.** The decision goes to the owner (preview 5).

## Summary against SPEC §7

| Budget | ZimaBoard limit | ZimaBoard High (Auto) | ZimaBoard Medium | v1 (High) | Mac M4 Pro (report-only) |
|---|---|---|---|---|---|
| Orbit frame p95 @ 1080p | ≤ 16.7 ms | **19.38 ms ✗** (all lamps lit 19.88 ✗) | 12.62 ms ✓ | 12.38 ms | 0.62 ms |
| Tap → visible, p95 | ≤ 20 ms | **23.38 ms ✗** | 15.88 ms ✓ | 17.38 ms | 4.12 ms |
| HA change → visible, p95 | ≤ 20 ms | **21.88 ms ✗** | 15.38 ms ✓ | 18.12 ms | 4.12 ms |
| UI-only frame (`ui-anim`) p95 | ≤ 8.3 ms | **10.62 ms ✗** | **9.88 ms ✗** | – (new) | 0.38 ms |
| Idle CPU, 60 s | < 2 %, 0 frames | 1.32 %, 0 frames ✓ | – | 1.08 % | 0.33 %, 0 frames |
| Live traffic | ≤ 5 % CPU, ≤ 1 frame/s | 3.25 %, 1.0/s ✓ | – | 2.67 % | 0.95 %, 1.0/s |
| RAM (RSS) | ≤ 250 MB | 90–102 MB ✓ (+ 90 MB GPU) | – | 88 MB | 35–40 MB |
| Start → first frame | ≤ 2 s | 0.55 s ✓ | – | 0.31 s | 0.05 s |
| Binary, release | ≤ 40 MB | 24.1 MiB ✓ (Linux x86_64) | – | 22.7 MiB | 17.5 MiB (arm64) |
| Web first load, gzip | ≤ 5 MB | 2.85 MiB ✓ (8.26 MiB raw) | – | 3.06 MiB | – |

Sources: `Bench (ZimaBoard)` runs [46643725408](https://github.com/TexhFexLabs/floorlight/actions/runs/46643725408) (Auto = High, all scenarios) and [46647417595](https://github.com/TexhFexLabs/floorlight/actions/runs/46647417595) (Medium: orbit, toggle, ui-anim); Mac: `cargo xtask bench --venue mac` from the same commit; web: `cargo xtask web-build` + `web-size-check`.

## Where the time goes

- **High vs Medium** differ in two things only: the shadow map (2048 vs 1024; v1 High with 2048 was 12.38 ms, so not this) and the **dual-Kawase backdrop blur**. The blur chain therefore costs about **6.8 ms per scene frame** on the HD Graphics 500. The chain runs after every scene frame at High, also when no glass surface is on screen (the `orbit` bench draws no UI).
- **`ui-anim`** (scene-cache blit + a small egui frame, no 3D pass) is 7.9–8.1 ms p50 at both levels. The scene-cache blit (P8.2.1) and egui on this GPU together exceed the 8.3 ms budget that was set in P8.2.1 from Mac numbers only.
- The Mac is far inside every number; the misses are specific to the low-end Intel iGPU.
- A finer split (blur passes, blit, egui) needs GPU timestamps on the board; the bench user on the ZimaBoard has the GPU, the owner's login user does not (`/dev/dri/renderD128` is `root:render`).

## Options (for the owner, preview 5)

| Option | What | Recommendation | Effort |
|---|---|---|---|
| A | Make the blur cheap: run it only while a glass surface is on screen, scissor the passes to the glass rects, and add GPU timestamps to the bench to find the blit/egui cost of `ui-anim` | E 9/10 | A 5/10 |
| B | Auto starts at Medium on low-end Intel iGPUs (HD 500 class): no blur there, opaque glass; High stays selectable | E 6/10 | A 2/10 |
| C | Keep everything and raise the ZimaBoard budgets (owner decision only) | E 2/10 | A 1/10 |

Pi 4 / Pi 5: unverified (no hardware); both start at Low under Auto (no blur).

## After preview 5 (2026-12-01)

The owner chose option A (no quality loss on good systems; weak systems may be tuned). Done:

- The blur runs only under the glass on screen and only when the scene or the glass changed; its passes are scissored to the glass rects. The bench now blurs under the 3D view's chrome glass on every scene frame (bottom bar, tool column, five callouts), as the app does.
- Experiments on the board (`FLOORLIGHT_BENCH_TWEAK`, High, orbit p95): as built 19.62 ms, without blur 16.38, with a 1024² shadow map 15.12, both 13.88, without MSAA 16.12. The 2048² shadow map is the largest single cost (≈ 4.5 ms); the scissored blur still costs ≈ 3 ms (fixed per pass).
- ADR 0049 (owner): under Auto, High on low-power Intel iGPUs uses the 1024² shadow map. Measured with it: **orbit p95 14.88 ms ✓, tap → visible 17.88 ms ✓, HA → visible 18.88 ms ✓** (run [46662398408](https://github.com/TexhFexLabs/floorlight/actions/runs/46662398408), tweak `shadow1024` = what Auto now does). The Mac and other adapters keep 2048².
- Still open: `ui-anim` 12.6–12.9 ms p95 against 8.3 ms (blit + egui, not the blur: 10.1 ms without it). Fixed before P8.14.2 (owner).
- `ui-anim` split on the board (run [46666551479](https://github.com/TexhFexLabs/floorlight/actions/runs/46666551479)): p95 12.88 ms with **CPU 3.38 ms** (egui layout, tessellation, encoding); without blur 10.12 ms with CPU 2.38 ms. The rest is GPU time: the full-screen scene-cache blit plus egui's draw (glass meshes, soft shadows). The fix before P8.14.2 starts there.

## Quality Ultra (P8.9.6, ADR 0045)

Measured on the owner's MacBook Pro (Metal, Apple M4 Pro), 2026-12-01, `cargo xtask bench --venue mac`, median of 3 runs. Frame time = submit + wait for the GPU, no vsync. Scene: `examples/houses/bench.ron`.

| Scenario | Size (physical) | Scene target | p50 ms | p95 ms | GPU MiB | Budget |
|---|---|---|---|---|---|---|
| `orbit` (High) | 1920×1080 | 1920×1080 | 0.38 | 0.62 | 90 | 16.7 (ZimaBoard gate; Mac report-only) |
| `orbit-ultra` | 2880×1800 (1440×900 @2×) | 3600×2250 (×1.25) | 1.88 | 1.88 | 309 | 16.7, report-only |

Ultra costs about 3× High on this GPU and stays far inside its budget, so no part (SSAO, 16-tap PCF, AA edges) needs switching off. The GPU memory grows by the supersampled MSAA targets, the readable depth and the two half-size AO textures. Ultra is not offered on the web client or a kiosk, and Auto never picks it, so no ZimaBoard or Pi budget is affected.

## Additions WP8.9–WP8.13 (P8.14.2)

Measured on `wp/8-redesign` at `2191fa5`, 2026-12-01: `Bench (ZimaBoard)` run [46758046773](https://github.com/TexhFexLabs/floorlight/actions/runs/46758046773) (quality Auto, every scenario, both houses), Mac `cargo xtask bench --venue mac` from the same commit, `cargo xtask web-build` + `web-size-check`. The bench workflow now samples the GPU clock (`gt_act_freq_mhz`) while each scenario runs. **No budget was loosened.**

| Budget | Limit | ZimaBoard, `bench.ron` | ZimaBoard, demo house | Mac M4 Pro (report-only) |
|---|---|---|---|---|
| Orbit frame p95 @ 1080p | ≤ 16.7 ms | 14.12 ms ✓ | 12.12 ms ✓ | 0.62 / 0.38 ms |
| Orbit, all lamps lit | ≤ 16.7 ms | 14.38 ms ✓ | 12.38 ms ✓ | – |
| Tap → visible, p95 | ≤ 20 ms | 13.88 ms ✓ | 14.38 ms ✓ | – |
| HA change → visible, p95 | ≤ 20 ms | 14.38 ms ✓ | 14.12 ms ✓ | – |
| UI-only frame (`ui-anim`) p95 | ≤ 8.3 ms | **9.12 ms ✗** | **9.38 ms ✗** | 0.38 ms |
| Idle CPU, 60 s | < 2 %, 0 frames | 1.02 %, 0 ✓ | 0.90 %, 0 ✓ | – |
| Live traffic | ≤ 5 % CPU, ≤ 1 frame/s | 2.52 %, 1.0/s ✓ | 2.00 % ✓ (the demo house binds no live sensor) | – |
| RAM (RSS) | ≤ 250 MB | 88–96 MB ✓ | 86–92 MB ✓ | 33–40 MB |
| Start → first frame | ≤ 2 s | ✓ (0.4 s run) | 0.29 s ✓ | – |
| Binary, release | ≤ 40 MB | 24.6 MiB ✓ (Linux x86_64) | – | 17.9 MiB (arm64) |
| Web first load, gzip | ≤ 5 MB | 2.90 MiB ✓ (8.22 MiB raw) | – | – |
| `orbit-ultra` (Mac, 2880×1800) | 16.7 ms, report-only | – | – | 2.12 ms, 309 MiB GPU |

### Why `ui-anim` still misses: the GPU clock, not the code

Experiments on the board (`FLOORLIGHT_BENCH_TWEAK`, p50 / p95 in ms, runs [46746503064](https://github.com/TexhFexLabs/floorlight/actions/runs/46746503064), [46750733922](https://github.com/TexhFexLabs/floorlight/actions/runs/46750733922), [46754186689](https://github.com/TexhFexLabs/floorlight/actions/runs/46754186689)):

| Variant | p50 | p95 |
|---|---|---|
| as built | 8.4–8.6 | 12.4–12.6 |
| no blit (`noblit`) | 3.9 | 9.6 |
| no egui (`noegui`) | 7.9 | 9.4 |
| neither | 2.9 | 4.1 |
| no detail panel (`nopanel`) | 7.6 | 9.4 |
| texture copy instead of the blit | 8.4 | 12.1 |
| the blit twice | 9.1 | 12.6 |

- A second full-screen blit costs only +0.5 ms, and a plain texture copy costs as much as the shader blit. The blit itself is cheap; what is expensive is the first full-screen GPU work of a frame.
- The GPU clock explains it: the HD Graphics 500 runs from 100 to 700 MHz. While `orbit` runs, it sits at 650–700 MHz. During `ui-anim` the i915 governor keeps it at **150–450 MHz (p50 250)**, because the GPU idles for most of every UI frame. At a third of the clock, the ≈ 1.5 ms of real GPU work (blit + egui) takes ≈ 4.5 ms.
- The run-to-run spread (p95 9.1 to 12.9 ms with the same code) follows the same clock behaviour.
- Nothing in the frame is left to cut. A swapchain image has to be fully written on every frame, so the blit stays, and egui adds 0.5–1 ms.
- Seen by the user, a UI-only frame of 9–13 ms still fits a 60 Hz frame (16.7 ms) with room to spare. No frame is dropped, and the hover and panel animations run at full rate.

### Options (for the owner)

| Option | What | Recommendation | Effort |
|---|---|---|---|
| A | Keep 8.3 ms as the goal on GPUs that hold their clock (the Mac: 0.38 ms). On low-power Intel iGPUs, judge UI-only frames by "no dropped frame at 60 Hz" (p95 ≤ 16.7 ms). Record it in a new ADR that supersedes the `ui-anim` line of ADR 0042 | E 8/10 | A 2/10 |
| B | The kiosk package raises the GPU's minimum clock on Intel (a udev rule writing `gt_min_freq_mhz`, about 350 MHz). Likely ≈ 5 ms, but it costs idle power and touches the system; it cannot be measured without root on the board | E 4/10 | A 3/10 |
| C | Keep searching for GPU work to cut. Measured above: nothing big is left | E 2/10 | A 8/10 |

**Owner decision (2026-12-02): option A**, recorded in [ADR 0050](../decisions/0050-ui-anim-budget-on-low-power-igpus.md). On the ZimaBoard (a low-power iGPU) `ui-anim` is judged against p95 ≤ 16.7 ms, so the 9.12 / 9.38 ms above pass; 8.3 ms stays the goal on every other GPU.
