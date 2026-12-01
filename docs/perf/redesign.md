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
