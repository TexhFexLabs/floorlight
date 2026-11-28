# Phase 1 review

- Date: 2026-11-28
- Reviewer: independent agent (MASTER-PROMPT mode B), fresh context, read-only
- Scope: all of phase 1 on `wp/1.7-slice` (main + stack #10 → #14)
- Fixes: `wp/1.R-review-fixes` (status column below)

## Commands run by the reviewer

| Command | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings` | clean |
| `cargo test --workspace` | all pass (soak and 2 others ignored by design) |
| wasm32 check (protocol, core, ha, house, render, ui, sources) | passes |
| `cargo deny check` | ok (duplicate-version warnings only) |
| `alloc_orbit` | 0 allocations in floorlight code; 71 per frame inside wgpu |
| bench orbit / toggle / startup / idle (Mac) | p95 0.38 ms / tap 1.12 ms, ws 1.38 ms / 25.6 ms / 0 frames, 0.20 % CPU |
| `budget-check --venue mac` | ok (report-only) |

## Findings

Critical: none.

### Important

| ID | Finding | Where | Status |
|---|---|---|---|
| I1 | The event loop busy-loops when a command times out while the window is minimised: `Replica::tick` runs only inside a drawn frame, `request_redraw` is a no-op while suspended, so `WaitUntil(overdue deadline)` wakes at once, forever. | `crates/app/src/shell.rs` (`new_events`, `about_to_wait`) | fixed: `AppState::tick` reverts timed-out commands without drawing; test `overdue_deadline_is_consumed_without_a_frame` |
| I2 | Surface recovery gives up for good after 3 Outdated/Lost results at the same size (the retry counter resets only after a successful draw). | `shell.rs`, `state.rs::acquire_action` | fixed: resize, scale change, un-occlude, focus and input reset the counter (`resets_surface_retries`, tested) |
| I3 | A removed bound entity keeps its last emissive state: `frame()` skipped keys without an id or view. | `crates/app/src/state.rs` (`collect_dirty`, `frame`) | fixed: keys remember their entity; a vanished view resets the instance to its base; test `removed_entity_turns_its_lamp_off` |
| I4 | The custom CA file cannot be configured (`ca_file: None` hard-coded) although SPEC §9 requires it. | `crates/app/src/main.rs` | fixed: `--ca-file <pem>` and `FLOORLIGHT_CA_FILE`; args test |

### Minor

| ID | Finding | Status |
|---|---|---|
| M1 | `io_thread`: a `ServerMsg` dropped on a full UI queue desyncs the replica silently. Suggestion: flag and resend a snapshot. | open (question for the owner, see below) |
| M2 | No timeout while authenticating: a socket that never sends `auth_required`/`auth_ok` stays "Connecting" forever. | fixed: 10 s auth deadline in `HaClient::on_tick`, test |
| M3 | RSS is sampled on every drawn frame even with the HUD hidden (spawns `ps` on macOS on the UI thread). | fixed: sampled only while the HUD is visible |
| M4 | TLS verification has no end-to-end test (`MockHa` is `ws://` only). | open |
| M5 | Slice and bench bypass the winit input path; the shell's wake/redraw decisions are only partly unit-tested. | partly: I1/I2 logic moved into tested functions |
| M6 | `alloc_orbit` exercises no entity work (no snapshot, no deltas). | open |
| M7 | `budget-check` passes when a scenario report is missing in absolute mode. | open |
| M8 | `FLOORLIGHT_HA_URL` skips the `ws://`/`wss://` check of `--ha-url`. | fixed: same validation |
| M9 | The lavapipe 20 % gate may be flaky on shared runners. | watch the first CI runs |
| M10 | Workflow actions are pinned to tags, not SHAs (matters most for the self-hosted `bench.yml`). | open |
| M11 | Entity keys are never reused, so per-key arrays grow on remove/re-add churn. | by design; harmless at home scale |

## Checked and OK (reviewer)

wasm rule and feature gates; allocation and lock rules (dhat-confirmed); render on demand (idle 0 frames, unbound noise ignored); replica semantics (confirm, take-over, revert, timeout, disconnect, rapid re-tap) with tests; HA client (auth flow, ids, backoff, pings, `AuthFailed` without retry storm); unknown-entity diffs ignored; house validation; surface 0×0 handling; credentials 0600 and redacted token; TLS with the platform verifier; `bench.yml` never runs fork PRs; no secrets in the repo; Pi limits and u16 index chunking; licences and addenda; docs updated for ADR 0035/0036.

## Plan deviations (reviewer's opinion)

All justified: ADR 0035 (texture limit), ADR 0036 (allocation-rule scope), `ps`-based macOS metrics, offscreen benches (with the M5 caveat), addenda 2–4, and 👤 to-dos marked ☑ with pending checkpoint rows.
