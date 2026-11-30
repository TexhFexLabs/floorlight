# floorlight – rules for AI agents and contributors

A native Rust 3D smart-home dashboard for Home Assistant.

- Read [docs/SPEC.md](docs/SPEC.md) and [docs/plan/README.md](docs/plan/README.md) before you work.
- Decisions live in [docs/decisions/](docs/decisions/README.md). Raw interview notes are in `docs/decisions/_interview-log.md`.

## Communication
- Talk to the owner in **German**.
- Everything in the repo is **English**: code, comments, commits, docs, ADRs. The app UI is DE/EN via Fluent.

## Gates (never skip)
- Work only on to-dos from `docs/plan/`. Anything outside the plan needs the owner's OK first.
- A phase starts only once its step-level plan exists in `docs/plan/details/` and the owner has approved it.
- If a change contradicts SPEC or an ADR:
  1. stop and ask the owner;
  2. if the owner agrees, write a **new ADR that supersedes** the old one, in the same PR.
- New dependency → justify it in an addendum to ADR 0031, in the same PR. Use minimal features and pin the version.
- If a performance budget can't be met, report the measurements to the owner. Never loosen a budget silently.
- Never claim Pi or touch behaviour as verified unless it was measured on that hardware.

## Git workflow
- `main` must always build. One branch per work package: `wp/<n.m>-<slug>`. The only exception is P1.1.1, the bootstrap commit to `main`.
- **Batched blocks (owner decision, 2026-11-30):** from WP6.5 on, several work packages share one block branch and one PR, so CI runs once per block. Blocks: 1 = rest of phase 6 without the release (`wp/6.5-v1-prep`), 2 = all of phase 7 incl. its review fixes (`wp/7-extras`), 3 = the UI redesign. Release 1.0.0 (P6.5.3) comes after block 3. Commit per to-do as before.
- Commit at the end of every to-do using Conventional Commits, e.g. `feat(render): add instanced block rendering`. The scope is the crate name without the `floorlight-` prefix.
- Before **every** commit, run all three; commit only if everything passes:
  ```
  cargo fmt --all
  cargo clippy --all-targets --all-features -- -D warnings
  cargo test --workspace
  ```
- Push the branch after every to-do. When the work package (or batched block) is done, open a PR (template checklist, link the to-do IDs). Once CI is green, the agent merges it itself (owner delegation, 2026-11-28; stacks bottom-up, retarget to `main` first).
- In the same PR, set the to-do status in `docs/plan/README.md` (☐ → ☑) and add a `CHANGELOG.md` entry under `[Unreleased]`.
- **Never commit secrets**: no tokens, no `.env`, no real house files with private data. Example configs use placeholders only.

## Engineering rules
- Sans-io core: `floorlight-core`, `-ha`, `-protocol`, `-house`, `-render`, `-ui` and `-sources` must build for `wasm32-unknown-unknown`. No tokio and no `std::fs` in their non-feature-gated code.
- The UI reads only the `Replica`. It never talks to HA or the hub directly.
- Render path, core and replica: no heap allocation per frame and no locks (a dhat test enforces this). egui may allocate, but must not grow.
- Render on demand only. Idle = 0 frames.
- GPU: always use the capped `PI_LIMITS`. Indices are u16 unless `FULL_DRAW_INDEX_UINT32`. Content textures ≤ 2048; window-sized targets ≤ 4096 (ADR 0035).
- TDD: write the failing test first. Use the mock HA (`floorlight-testkit`) for anything that touches HA.
- Implement the to-dos yourself, with no reviewer agent per task. A separate agent reviews each finished phase (MASTER-PROMPT mode B; the report goes to `docs/reviews/phase-<N>.md`). Fix its findings before starting the next phase.
- Owner checkpoints (👤) are asynchronous. Put the request (what to test, how, the screenshots or numbers) into the PR under "👤 Owner checkpoint" and add it to "Pending owner checkpoints" in docs/plan/README.md. Then continue with independent work. Feedback is handled at the start of the next loop (MASTER-PROMPT mode A).
- Questions that need the owner (a conflict with SPEC/ADR, a new dependency, a budget miss) go into the PR and the session summary with options and a recommendation. Continue with work that doesn't depend on the answer.
