# 0076. Auto quality climbs back up, ignores the warm-up and hitches
- Status: Accepted (owner request 2026-12-13 after testing 1.3.0-rc.2 on an iPhone in Safari: Auto showed "Low" at a steady 58–62 FPS, and High gave the same frame rate; "that must get better")
- Date: 2026-12-13
- Decided by: Owner (Auto must use the headroom); Claude (mechanism, numbers)
- Supersedes: in [ADR 0065](0065-mobile-quality-tier-and-phone-budget.md) and P5.3.2 (Q3) the rule "never back up a level within a session" and the implicit ceiling "the level Auto starts at"

## Context
Auto stepped down on slow windows and never up. A slow first load (the house built, pipelines compiled, the camera intro running) could push a phone from Mobile to Low in the first 1.5 s window; the step was stored per device (ADR 0065) and the next session started at Low again, forever. On the owner's iPhone High ran at the same frame rate as Low: Safari caps `requestAnimationFrame` at 60 Hz on iPhones, so 58–62 FPS is the ceiling of the display, and the headroom was wasted on a lower level.

## Decision
- [C] **Warm-up:** the first **1 s** of interaction after Auto starts does not count.
- [C] **Hitches:** a single frame longer than **250 ms** (a shader build, a tab coming back) does not count; a slow device has many slow frames, not one very long one.
- [C] **Climbing:** after **3 fast windows** in a row (p95 below 0.6 × 33.3 ms, as for the dynamic resolution) at full resolution Auto steps one level up: Low → Mobile → Medium → High.
- [C] **Ceiling:** High on every device (Ultra stays a manual, desktop-only level, ADR 0045), except the Pi's V3D, which stays where Auto starts (its budget is tight and measured, ADR 0024). A step down lowers the ceiling to the new level for the session, so Auto never see-saws between two levels.
- [C] Where Auto ends is stored as before (ADR 0065), so a phone that climbed starts higher next time; a stored step still never starts above Auto's pick, and climbs from there.

## Consequences
- A phone stuck at Low from a slow first load climbs back within about 5 s of interaction per level while it stays smooth.
- A phone that cannot hold a level steps down once and stays there for the session.
- Tests: `climbs_back_up_to_the_ceiling`, `hitches_and_the_warm_up_do_not_count`, `never_steps_back_into_a_level_it_left`, `auto_ceiling_is_high_except_on_the_pi`.
