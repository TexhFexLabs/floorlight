# 0050. `ui-anim` budget on low-power iGPUs
- Status: Accepted (owner decision, 2026-12-02, answer Q1 in PR #56: option A)
- Date: 2026-12-02
- Decided by: Owner (option A); Claude (measurements, mechanism)
- Supersedes: the `ui-anim` budget line of [0042](0042-scene-cache-and-backdrop-blur.md) for low-power iGPUs only. Uses the adapter class of [0049](0049-auto-quality-on-low-power-igpus.md). Extends [0024](0024-performance-budgets-and-measurement.md).

## Context
ADR 0042 set the `ui-anim` budget (a UI-only frame: scene-cache blit + egui) to 8.3 ms p95 on the ZimaBoard, from Mac numbers. On the board it measured 9.1–12.9 ms p95 with unchanged code. The experiments in [`docs/perf/redesign.md`](../perf/redesign.md) ("Why `ui-anim` still misses") show the cause: the i915 governor keeps the HD Graphics 500 at 150–450 MHz (p50 250) during UI-only frames, because the GPU idles for most of each frame. At a third of its clock, about 1.5 ms of real GPU work takes about 4.5 ms. Nothing large is left to cut: a swapchain image must be fully written every frame, and egui adds 0.5–1 ms. A 9–13 ms UI frame still fits a 60 Hz frame; no frame is dropped.

## Options considered
- [U] **A: keep 8.3 ms on GPUs that hold their clock; on low-power iGPUs judge UI-only frames by "no dropped frame at 60 Hz"** (chosen).
- [C] B: raise the GPU's minimum clock from the kiosk package (udev rule for `gt_min_freq_mhz`). Costs idle power, touches the system, cannot be measured without root on the board.
- [C] C: keep searching for GPU work to cut. Measured: nothing big is left.

## Decision
- [U] `ui-anim` p95 stays **8.3 ms** on every adapter outside the low-power class (the Mac measures 0.38 ms).
- [U] On a **low-power iGPU** (the class of ADR 0049, `floorlight_render::low_power_igpu`: Apollo Lake / Gemini Lake, HD Graphics 500/505, UHD Graphics 600/605) the `ui-anim` p95 budget is **16.7 ms**: no dropped frame at 60 Hz.
- [C] Mechanism: the bench report carries `low_power_igpu` (set by the app's bench from the adapter name with the same classifier). `budgets.toml` has `ui_frame_low_power_igpu_p95_ms = 16.7` next to `ui_frame_p95_ms = 8.3` for the ZimaBoard venue; `cargo xtask budget-check` picks the limit by the report's class. A report without the field (before this ADR) gets the strict limit.
- [C] No other budget changes. `orbit`, `orbit-lit`, `toggle` and the idle budgets keep their limits on every adapter.

## Rationale
- The user sees dropped frames, not milliseconds below the refresh interval. On the board, hover and panel animations run at full 60 Hz rate.
- Judging the class, not the venue, keeps the strict goal for any faster GPU that later runs on the `zimaboard` venue.

## Consequences
- The ZimaBoard's `ui-anim` passes again without code changes (p95 9.1–12.9 ms ≤ 16.7 ms).
- A new weak adapter joins this budget and ADR 0049's shadow size by one entry in `low_power_igpu`.
- Tests: `xtask` `ui_anim_limit_follows_the_adapter_class` (a ZimaBoard report at 9.4 ms passes, a non-low-power adapter at 9.4 ms fails, a report without the class gets 8.3 ms), `repo_budgets_parse`.
