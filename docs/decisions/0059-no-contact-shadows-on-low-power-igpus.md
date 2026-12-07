# 0059. No contact shadows under Auto on low-power Intel iGPUs
- Status: Accepted (owner decision 2026-12-07, option A: fix and release 1.2.3)
- Date: 2026-12-07
- Decided by: Owner (fix and release); Claude (mechanism, measurements)
- Supersedes: the "contact shadows at High" line of [ADR 0052](0052-room-lighting.md) for Auto on the adapters of [ADR 0049](0049-auto-quality-on-low-power-igpus.md)

## Context
ADR 0052 (1.1.0) turned on the half-resolution SSAO ("contact shadows") at High. Auto picks High on the ZimaBoard's Intel iGPU, so its frames grew by about 10 ms and the bench missed its budgets from 1.1.0 to 1.2.2. The phase reviews after it measured on the Mac only, so the miss went unnoticed until 2026-12-06.

Bench on the ZimaBoard (1920×1080, `examples/houses/bench.ron`, Auto), p95 in ms:

| Commit | orbit | toggle input→present |
|---|---|---|
| before L3 (`5691d67`) | 13.88 | 15.62 |
| L3 contact shadows (`c0c010b`) | 24.38 | 23.88 |
| 1.2.2 (`75eea85`) | 24.88 | 23.88 |
| this ADR | 13.88 | 14.88 |

Budgets: orbit 16.7, toggle 20.

## Decision
- [C] `QualitySettings::auto` turns the contact shadows off on a `low_power_igpu` adapter (the same list ADR 0049 uses for the 1024² shadow map). Every other preset, and High or Ultra picked by hand, keep them.
- [C] No budget changes.

## Consequences
- On the ZimaBoard (and similar Apollo/Gemini Lake boards) the default look loses the soft darkening where walls meet the floor; a user who wants it picks High in the settings and accepts the slower frames.
- With the fix the ZimaBoard bench is back in budget: orbit 13.88, orbit-lit 15.62, toggle 14.88, ui-anim 8.88 ms.
- Lesson: a render change that adds a pass needs a ZimaBoard bench run before its release, not only the Mac numbers.
