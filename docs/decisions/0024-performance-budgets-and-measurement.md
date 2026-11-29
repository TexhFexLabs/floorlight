# 0024. Performance budgets and measurement
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
- [P] RAM target < 500 MB, hard < 2 GB, aiming for 100–150 MB (SPEC: "brief aims for ~150 MB").
- Anti-goals include a tap that needs more than one frame and noticeable idle CPU/GPU use.
- No Pi is available for measurement.

## Options considered
- Claude's first, stricter budget proposal (Round 9). The owner asked for "looser".
- [U] **Looser table** (chosen), accepted "for now". It is loosened further only if important features prove impossible, with measurements reported to the owner and the owner asked first.

## Decision
- Reference scene: 1920×1080, 2 floors, ~200 walls, ~300 objects, ~150 bound entities.
- [U] Budgets:

  | Budget | Pi 5 | Pi 4 | ZimaBoard |
  |---|---|---|---|
  | Tap → visible, HA change → visible | next frame, ≤ 33 ms | ≤ 50 ms | ≤ 20 ms |
  | Orbit frame time p95 | ≤ 33 ms (aim 60 FPS) | ≤ 33 ms @ 720p | ≤ 16.7 ms @ 1080p |
  | Idle | < 2 % of one core, 0 frames | same | same |
  | RAM | ≤ 250 MB normal ([P] aim ~150 MB), ≤ 500 MB max, hard 2 GB | same | same |
  | Start → first frame | ≤ 3 s | ≤ 6 s | ≤ 2 s |
  | Binary (release, stripped) | ≤ 40 MB | | |

- [U] **"Next frame" is a hard rule.**
- [U] Measurement venues:
  - local Docker (Linux, lavapipe, no GPU)
  - MacBook Pro M4 Pro (Metal)
  - ZimaBoard self-hosted runner (absolute budgets)
  - GitHub CI lavapipe (relative regressions only)
  - manual Pi runs once hardware exists
- [C] Web target: orbit ≥ 30 FPS p95 on a 2022+ phone or tablet, and a first load ≤ 5 MB compressed.
- Tooling (phase 1):
  - frame-time histogram
  - input→present and state→present latency
  - RSS and GPU allocation tracking
  - start-up timestamps
  - `--bench` scenarios
  - a budget checker
- [C] The idle benchmark runs with realistic recorded HA noise traffic, not a silent mock (see 0006).

## Rationale
- Budgets are only meaningful with automated measurement.
- lavapipe numbers are used for regressions only, never as FPS claims.

## Consequences
- Pi numbers stay "unverified" (see 0002).
- [C] The 40 MB budget includes the embedded web assets (WASM ~5–10 MB uncompressed). The owner reviews this during spec approval.

## Addendum 1 (2026-11-29, owner decision) [U]
The lavapipe benchmark on shared GitHub runners is **report-only**: it still runs on every PR and prints its table, but it no longer fails CI.

Why: shared runners vary by up to 80 % between runs of the same code. `main` measured orbit p95 23.6, 43.4 and 26.4 ms in three consecutive runs. Against a single baseline, the relative 20 % gate failed most phase 2 PRs without any regression; the same scenario in the CI Docker image with 2 CPUs showed `main` 5.6–5.9 ms and the branch 5.6–6.1 ms.

The absolute budgets on the ZimaBoard stay the authority (SPEC §7). `xtask bench --repeat 3` (median of 3 runs) stays in place, so a stable relative gate can come back later, for example against a median baseline on a dedicated runner. That would need a new addendum.

## Addendum 2 (2026-11-29, owner decision) [U]
The ZimaBoard budget for `idle-live` CPU is **5 %** of one core (was 2 %). Pure `idle` stays at 2 % (SPEC §7, unchanged).

Why: `idle-live` (P4.1.2) is not idle. It is the idle window with 50 changes/s on 200 unbound sensors plus 1 change/s on a visible climate badge, so the core host decodes and routes real traffic and draws up to one frame per second. It had borrowed the 2 % of pure idle. On the ZimaBoard it measured 2.42 % and 2.63 % with frames at the 1/s limit (PR #33, the phase 4 review I3); the per-message cost was reduced once (review I2). The owner chose 5 % over 3 % (less headroom, red again on noise) and report-only.

The Pi venues keep 2 % until there is Pi hardware (unverified budgets, P7.9.1). New bench scenarios get their budget right away, not a report-only start (owner, 2026-11-29); `orbit-lit` uses the orbit budget.

Also decided on 2026-11-29 to save CI time and cost: the macOS nightly runs only on its schedule and by hand (no longer on every push to `main`); the ZimaBoard bench runs on pushes to `main` and by hand (no longer on every PR push); CI skips pull requests and pushes that change only documentation (`docs/**`, `*.md`).
