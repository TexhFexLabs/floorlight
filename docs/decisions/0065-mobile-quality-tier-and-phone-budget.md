# 0065. Quality tier Mobile, faster Auto, and the web phone budget
- Status: Accepted (owner decision E7 A, 2026-12-12: a "Mobile" quality tier and a web phone budget; budget changes for phones allowed)
- Date: 2026-12-12
- Decided by: Owner (Mobile tier, phone budget orbit p95 ≤ 33 ms); Claude (tier contents, detection, step logic, web profile, numbers)
- Supersedes: the web line of [ADR 0024](0024-performance-budgets-and-measurement.md) ("orbit ≥ 30 FPS p95 on a 2022+ phone or tablet": now at an effective DPR of at most 1.5, as a report-only venue); Auto's starting level in [ADR 0049](0049-auto-quality-on-low-power-igpus.md) (touch devices start at Mobile); the "never below Low" of the Auto step-down (P5.3.2, Q3); the render-scale range 0.75–1.0 of SPEC §8 (the dynamic resolution reaches 0.5 of Low's scale); the web profile `opt-level = "z"` of P3.3.3. The blur at High only of [ADR 0042](0042-scene-cache-and-backdrop-blur.md) stays; Mobile has none

## Context
The owner sees very low frame rates on the phone (HA Companion iPhone app, mobile browser through the add-on ingress). The audit of 1.2.3 found that on a phone:
- the canvas renders at the full physical DPR (3 on an iPhone: 1170 × 2532 pixels for the 3D scene), the render-scale floor is 0.75;
- Auto picks High on WebGPU over HTTPS, because the browser masks the adapter name: MSAA 4, 2048² shadows, 32 lamp lights, glass blur (re-run every orbit frame) and SSAO (which also forces the MSAA depth to be stored);
- every fragment runs a 9-tap PCF and the lamp loop;
- the step-down needs 3 s windows, is not remembered, and stops at Low;
- the web build is optimised for size (`opt-level = "z"`), without SIMD.

## Decision
- [U] **Quality Mobile (E7 A).** [C] `Quality::Mobile` ("mobile"): the scene at an effective DPR of at most 1.5 (`QualitySettings::max_dpr`; the scale is capped at 1.5 / pixels per point), MSAA 4 only on WebGPU (`msaa_on_gl = false`; with no SSAO the depth store is discarded), no contact shadows, no glass blur, no cones, no x-ray pass, 1024² shadows with a 2 × 2 PCF (4 taps), at most 8 lamp lights, the low LOD of the shape kit. Low gets the same DPR cap (on a desktop at DPR ≤ 2 nothing changes) and the low LOD as before.
- [C] **Detection:** `touch_tier(coarse_pointer, max_touch_points, short_side_css)`: a coarse primary pointer, touch points and a screen short side below 900 CSS pixels (phones, small tablets; a large tablet keeps the desktop tiers, a touch laptop has a fine pointer). The web host checks `matchMedia("(pointer: coarse)")`, `navigator.maxTouchPoints` and the screen; `Host::touch_device` is `false` elsewhere (the iOS strand can set it).
- [U] **Auto never picks High on touch devices.** [C] `auto_level(backend, adapter, touch)`: Low on WebGL2 and V3D as before, else Mobile on touch, else High. Steps: Ultra → High → Medium → Mobile → Low.
- [C] **Faster step-down, below Low, remembered:** touch devices use 1.5 s windows (3 s elsewhere; p95 over 33.3 ms steps down). At Low a dynamic resolution steps the scale by 1.0 → 0.85 → 0.7 → 0.5 and back up one step after two fast windows in a row (p95 below 0.6 × 33.3 ms): hysteresis. Levels never step back up within a session. Where Auto ended is stored per device (`DevicePrefs::auto_step`, web `auto_step=low@0.7`, native `[viewer] auto_step`) and is the next start, never above what Auto picks for the device; a level picked by hand clears it. The quality is set again when the display scale changes (the first frames run before egui knows it).
- [U] **Phone budget (E7 A).** [C] `budgets.toml` venue `web-phone`: orbit p95 ≤ 33 ms at an effective DPR of at most 1.5, report-only (no runner drives a phone; the owner measures with `?stats`, whose HUD now shows the scene's effective DPR). Desktop, Pi and ZimaBoard budgets are unchanged.
- [C] **Web profile:** `opt-level = 3` (and `wasm-opt -O3`) instead of `"z"`, no SIMD. `cargo xtask web-build --opt z|s|3 [--simd]` builds the variants.

### Web profile A/B (2026-12-12)
Hub web client, first load gzip (budget 5 MiB), and main-thread time per animation frame of the demo while orbiting (headless Chrome 158 on an M4 Pro, 1440 × 900 at DPR 1, CPU throttled 4×, `FireAnimationFrame` durations from a DevTools trace, median of 3 runs of 8 s):

| Variant | first load gz | p50 ms | p95 ms |
|---|---|---|---|
| `z` (1.2.3) | 3.08 MiB | 5.20 | 6.33 |
| `s` | 3.33 MiB | 4.43 | 5.37 |
| **`3` (chosen)** | **3.57 MiB** | **4.05** | **5.32** |
| `s` + simd128 | 3.10 MiB | 4.62 | 6.18 |
| `3` + simd128 | 3.51 MiB | 3.48 | 4.37 |

`3` is the fastest variant with a stable result (the SIMD runs varied by up to 2 ms between runs: 5.73, 3.48, 3.06 ms p50) and stays well within the budget. SIMD needs Safari 16.4 or newer (the HA Companion app on older iPhones) and gave no consistent gain, so it stays off. Headless Chrome throttles presentation, so these are CPU numbers, not frame times; the GPU side is what the DPR cap and the tier address.

### Native bench (2026-12-12)
`cargo xtask bench --scenario orbit --size 1170x2532` (the pixel count of an iPhone screen; the bench renders at display scale 2, so Mobile's cap gives a scale of 0.75), bench house, M4 Pro, median of 3 alternating runs (the machine was shared, single runs varied up to 2×):

| Quality | p50 ms | p95 ms | GPU MiB |
|---|---|---|---|
| High (1.2.3) | 1.38 | 4.38 | 127.9 |
| High (this branch) | 1.62 | 4.38 | 128.0 |
| **Mobile** | **0.62** | **3.12** | **106.7** |
| Low (1.2.3) | 0.38 | 2.62 | 17.5 |
| Low (this branch) | 0.38 | 2.62 | 17.7 |

Mobile does about 2.5× as many frames as High in the same time on this GPU. A phone GPU is far slower than an M4 Pro, so the budget is measured on the phone, not derived from these numbers. `--quality mobile` is accepted by the app and by `cargo xtask bench`.

## Consequences
- On a DPR-3 phone the 3D scene draws about 4× fewer pixels than before (effective DPR 1.5 instead of 3), without the full-screen SSAO, blur and cone passes; the UI keeps the full DPR, so text stays sharp.
- Phones start at Mobile and reach a smooth level within seconds; the next start uses it directly.
- The phone budget is not verified on hardware by this ADR (no phone measurement in this session); the owner checks it with `?stats` on the iPhone.
- The first load grows by about 0.5 MiB (3.6 of 5 MiB).
