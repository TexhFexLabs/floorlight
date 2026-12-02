# 0045. Quality level Ultra
- Status: Accepted (owner decision, 2026-12-01)
- Date: 2026-12-01
- Decided by: Owner (an Ultra level with supersampling, ambient occlusion and soft shadows); Claude (numbers, budget)
- Extends: SPEC §8 (quality presets Low / Medium / High / Auto) and [0024](0024-performance-budgets-and-measurement.md). [0035](0035-texture-limit-for-window-sized-targets.md) stays as it is.

## Context
The owner wants a "Ultra" graphics mode for strong desktops (the Mac). High is the best level today: MSAA 4×, a 2048 shadow map, render scale 1.0 and the backdrop blur.

## Decision
- [U] A new level `Quality::Ultra`, selectable by hand in Settings → This device → Display. `Auto` never picks it. It is hidden on the web client and in kiosk mode.
- [U] Ultra = High plus:
  - **supersampling:** render scale 1.5 (1.25 on HiDPI, see below). The scene target is capped so that no side exceeds 4096 (ADR 0035), and the scale drops to fit.
  - **ambient occlusion:** a half-resolution SSAO pass (8 samples, a 4×4 blur) that darkens corners, wall feet and the floor under furniture. It is drawn only on scene frames, so the scene cache (ADR 0042) keeps UI-only frames cheap. *Since [0052](0052-room-lighting.md) it runs at High too, with a bilateral blur.*
  - **soft shadows:** a 16-tap PCF kernel on the existing 2048 shadow map (no bigger map, so the content limit of ADR 0035 holds).
  - **smooth edges:** feature edges drawn as screen-space quads with AA, about 1.25 px wide, instead of 1-px lines.
- [C] **Scale on HiDPI:** the factor applies to the physical surface size. It is 1.5 on a display with a scale factor below 2, and 1.25 on one with a scale factor of 2 or more (the pixels are already dense, so more buys little). Then the cap applies: no side above 4096. Example: a 1440×900 logical window on a Retina Mac is 2880×1800 physical; × 1.25 gives 3600×2250, under the cap.
- [C] **Budget:** a new scenario `orbit-ultra` on the Mac venue, which is `report-only` in `budgets.toml` like every Mac number. The target is `frame_p95_ms = 16.7` for a 1440×900 logical window on the owner's MacBook Pro M4 Pro (Retina, so the 1.25× rule applies). It is reported, not gated, because the Mac venue has no gate. A miss goes to the owner with numbers, and the parts (SSAO, PCF, edge quads) can be switched off one by one. Every existing budget (High, Medium, Low on the ZimaBoard and the Pi targets) stays unchanged.
- [C] The settings value is `"ultra"`. An older build reading it falls back to `Auto` (unknown values already do).

## Rationale
- Supersampling and AO give the clean, calm look the owner asked for. Ultra is opt-in, so no target pays for it.
- PCF on the same map avoids a new texture limit.

## Consequences
- `floorlight-render`: `QualitySettings` gains `ssao: bool`, `pcf_taps: u32`, `edge_quads: bool`; new `ssao.rs` and `edges_aa.wgsl`.
- Tests: `ultra_preset_values`, `ultra_scale_capped_at_4096`, `auto_never_picks_ultra`, an Ultra snapshot (Metal only; lavapipe renders it too but is slow).
- `docs/perf/` gains an Ultra row.
