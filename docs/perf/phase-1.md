# Phase 1 budget report

> **Correction (2026-11-29):** every percentile in this report (frame p50/p95/p99, `input → present` p95, `ws → present` p95) is wrong. The bench passed fractions (`0.95`) to `FrameStats::percentile`, which takes 0–100, so each "p95" is about the fastest sample. The numbers below are lower bounds, not percentiles, and do not prove the frame-time or latency budgets. Idle frames, CPU, RAM, startup and binary size are not affected. The fix and the new measurements are in the PR "fix(core): report real percentiles"; the ZimaBoard bench on `main` gives the corrected values.

Date: 2026-11-28 · Code: branch `wp/1.7-slice` (stack #10 → #11 → #12 → #13 → WP1.7 PR) · Budgets: [`budgets.toml`](../../budgets.toml), SPEC §7.

How the numbers were taken:
- `cargo xtask bench --scenario <s> --venue <v>`: the release binary runs `--bench` **offscreen** against the in-process mock HA (bound entities plus noise of 20 changes/s on 100 unbound sensors). "Present" = the GPU has finished the frame (`submit` + `poll(wait)`); there is no vsync, so frame times are CPU + GPU work, not the display rate.
- `ws → present` starts when the UI thread receives the change from the in-process channel, not when the WebSocket frame reaches the I/O thread. The I/O thread's decode and hand-over (well under 1 ms on the Mac) are not included yet; P4.1.2 can move the mark into the I/O thread.
- Idle CPU is the process's own user + system time over the 60 s window, as a share of one core.
- Reference scene `examples/houses/bench.ron`: 2 floors, ~200 walls, 300 objects, ~150 bound entities.

## Docker / CI: lavapipe (Vulkan llvmpipe, 800 × 600) · mode `relative`

Absolute numbers are informational only (SPEC §7: software rasteriser, relative regressions only). This run becomes the first baseline once CI runs on `main` again.

| Scenario | Metric | Value |
|---|---|---|
| startup | start → first frame | 314 ms |
| orbit (10 s) | frames / p50 / p95 | 1 808 / 4.88 ms / 4.88 ms |
| idle (60 s, noise) | frames drawn / CPU | **0** / 0.23 % |
| toggle (100 taps) | input → present p95 | 6.12 ms |
| toggle | HA change → present p95 | 6.12 ms |
| all | RSS / GPU | 112–117 MiB / 15.1 MiB |
| — | release binary (stripped) | 12.7 MiB |
| alloc_orbit | floorlight allocations in 300 frames | **0** (wgpu: 58 per frame) |

## MacBook Pro M4 Pro (Metal, 1920 × 1080) · mode `report-only`

Not representative of a Pi (SPEC §7). Shown against the ZimaBoard budgets for orientation only.

| Scenario | Metric | Value | ZimaBoard budget | |
|---|---|---|---|---|
| startup | start → first frame, offscreen | 39 ms | ≤ 2000 ms | ✅ |
| startup | start → first frame, window (P1.6.1) | 332 ms | ≤ 2000 ms | ✅ |
| orbit (10 s) | frame p95 | 0.38 ms | ≤ 16.7 ms | ✅ |
| idle (60 s, noise) | frames drawn | 0 | 0 | ✅ |
| idle | CPU | 0.20 % | < 2 % | ✅ |
| idle, window open (P1.6.1) | CPU over 15 s | 0.0 % | < 2 % | ✅ |
| toggle | input → present p95 | 0.88 ms | ≤ 20 ms | ✅ |
| toggle | HA change → present p95 | 1.38 ms | ≤ 20 ms | ✅ |
| all | RSS bench / window | 24 MiB / ~100 MiB | ≤ 250 MB | ✅ |
| all | GPU allocations | 63.7 MiB | (in RAM total) | ✅ |
| — | release binary | 10.0 MiB | ≤ 40 MB | ✅ |
| alloc_orbit | floorlight allocations in 300 frames | 0 (wgpu: 71 per frame) | 0 (ADR 0036) | ✅ |
| soak (10 min, egui on) | live-heap growth | +0 B (926 691 → 926 691 B, 224 539 frames, 600 s) | < 1 MiB | ✅ |

## ZimaBoard (Intel HD Graphics 500 / Apollo Lake, Vulkan Mesa ANV, 1920 × 1080) · mode `absolute`

First run of `bench.yml` on the self-hosted runner, 2026-11-28. The GPU is an Apollo Lake HD Graphics 500, older and weaker than the Intel N-series SPEC §3 assumed.

| Budget | Value | |
|---|---|---|
| tap → present p95 ≤ 20 ms | 8.62 ms | ✅ |
| HA change → present p95 ≤ 20 ms | 8.38 ms | ✅ |
| orbit frame p95 ≤ 16.7 ms @ 1080p, MSAA 4× | 6.62 ms (1 372 frames in 10 s) | ✅ |
| idle: 0 frames, CPU < 2 % | 0 frames, 0.98 % | ✅ |
| RSS ≤ 250 MB | 82–86 MiB | ✅ |
| start → first frame ≤ 2 s (offscreen) | 356 ms | ✅ |
| release binary ≤ 40 MB | 14.6 MiB | ✅ |

## Pi 4 / Pi 5

**Unverified – no hardware.** Not one Pi number exists; the limits in `budgets.toml` are targets.

## Failures and open points

No measured budget fails. Open points:

1. **ZimaBoard:** all absolute budgets pass on first measurement, with headroom (orbit p95 at 40 % of the budget). Idle CPU (0.98 %) is the closest; it includes decoding 20 noise changes/s.
2. **Startup is measured offscreen in the bench**; the windowed start (332 ms on the Mac) includes window and swapchain creation. A windowed startup bench needs a display (cage on the ZimaBoard, see `docs/dev/zimaboard-runner.md`).
3. **wgpu allocates per frame** (58–71 small allocations). They are freed every frame and the soak shows no growth; ADR 0036 records the scope of the rule.
4. **Frame-time histogram caps at 100 ms**, so a first frame above 100 ms (lavapipe startup) shows as 100 ms in the frame percentiles; the startup metric itself is exact.
