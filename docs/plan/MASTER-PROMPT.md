# Master prompt

Use **one prompt for everything**. Start a new Claude Code session in the repo root, paste the prompt below, and answer when you are asked. The session works out the current state of the project by itself and keeps working for as long as it can.

The prompt is tuned for **throughput**:
- At owner checkpoints the session keeps going.
- It does not wait for CI.
- It loops through the modes until a hard stop.

Start a new session with the same prompt whenever a session ends.

```
Continue the floorlight project. Talk to me in German. Goal: get as much planned work done in this session as possible, without lowering quality.

## 0. Load context
Read CLAUDE.md, docs/SPEC.md, docs/plan/README.md and docs/plan/MASTER-PROMPT.md.
While phase 8 (UI redesign) is open, also read docs/design/README.md (spec, preview log, and §11 with the additions after preview 4), docs/plan/details/phase-8-ui-redesign-steps.md (decisions D1–D40) and docs/dev/preview.md, and look at docs/design/ref/*.png. For WP8.9–WP8.14 also read ADRs 0044–0048.
Read ~/.config/floorlight-dev/ha-test-access.md (owner-local, not in the repo) before anything touches the owner's Home Assistant, and the owner decisions of 2026-12-01 (evening) in docs/plan/README.md: from there on the session runs to the end of phase 8 without the owner.
Then check the actual state:
- git status, git fetch
- local and remote branches `wp/*`
- `gh pr list --state all --limit 30` and `gh pr checks` for every open PR
- phase 8: `git log --oneline main..wp/8-redesign` (the branch has no PR until P8.R.2; its ☑ marks in docs/plan/README.md on that branch are the status)
- comments on open PRs since their last commit
- the section "Pending owner checkpoints" in docs/plan/README.md

## 1. Loop: choose the first mode that applies, do it, then come back here
0. MERGE: an open PR has green CI (the `CI` workflow; `Bench (ZimaBoard)` budget failures do not block) and no unaddressed comments from me.
   → Merge it yourself (`gh pr merge N --merge --delete-branch`). Stacks bottom-up: retarget the next PR to `main` first (`gh pr edit N --base main`), then merge it. Never force-push `main`.

A. FIX FIRST: an open PR has red CI, OR my comments on a PR / in this chat are not yet addressed.
   → Check out that branch. Fix it test-first. Run `.superpowers/check.sh` (fmt, clippy -D warnings, test, wasm32 check), then commit and push.
     Reply on the PR. If a fix changes a stacked branch, rebase the branches stacked on it and force-push them with --force-with-lease (only wp/* branches, never main).
     If my comment confirms a checkpoint, remove it from "Pending owner checkpoints".

B. PHASE REVIEW DUE: every to-do of a phase is ☑ and docs/reviews/phase-<N>.md does not exist.
   → Start ONE fresh, independent reviewer subagent. Give it:
     - docs/SPEC.md, the ADRs, docs/plan/phase-<N>-*.md and docs/plan/details/phase-<N>-*-steps.md
     - the phase branches and PRs
     - this job:
       - review the whole phase against the spec, the acceptance criteria and the budgets
       - look for correctness, missing tests, allocation and lock rules in the render path, the wasm rule, security, and deviations from the plan
       - run fmt, clippy, test, the wasm check and the bench scenarios available here
       - report the findings ranked by severity, with file:line
     Save the report as docs/reviews/phase-<N>.md.
     Fix all critical and important findings test-first on `wp/<N>.R-review-fixes`, stacked on the last phase branch (phase 8 exception: commit the report and fixes directly onto `wp/8-redesign`).
     Put disputed or nit findings into the summary as questions for me, and keep going.

C. PHASE NEEDS A STEP-LEVEL PLAN: the next phase has no step-level plan, or its plan is not marked approved in docs/plan/README.md.
   → Read the code that exists now and use its real interfaces. Write docs/plan/details/phase-<N>-<slug>-steps.md with concrete files, signatures, tests and commands.
     Commit it on `wp/<N>.0-plan`, then push and open a PR.
     Show me a short German summary and ask for approval. This is a HARD STOP: wait for my answer.
     After I approve, mark the plan approved in docs/plan/README.md and continue the loop.

P. PREVIEW DUE (phase 8): the next open to-do in the phase 8 order is a 👁 preview.
   → Since 2026-12-01 (evening) a preview is a SELF-CHECK, not a wait: follow docs/dev/preview.md (build, deploy hub + web client to the ZimaBoard, Mac app, demo and real house, same commit), compare window screenshots with docs/design/ref/*.png and the mockup, decide the open look questions yourself (record them in docs/design/README.md §10 with the reason), fix them, keep the screenshots for the final PR, mark the preview ☑ and continue.

R. RELEASE GATE (phase 8 end): the next open to-do is P8.R.3 or P8.R.4.
   → P8.R.3: the RC tags `v1.0.0-rc.N` and public add-on images are approved (2026-12-01): follow the step plan, tag the commit on `wp/8-redesign`.
     P8.R.4: write the guides it names; then install the add-on yourself on the owner's HA from the repository (~/.config/floorlight-dev/ha-test-access.md (owner-local, not in the repo)), open the panel, set up a house, pair the Mac app to `<HA host>:7420`, switch the couch spot once. Every problem: fix test-first on `wp/8-redesign`, cut the next `-rc.N`, test again.
     When the RC works end to end: P8.R.2's PR is the final stop (see section 4). Do not merge it; after the owner's go: merge, P6.5.3.

D. IMPLEMENT: otherwise.
   → Take the first work package that has open to-dos and whose dependencies are done or exist on a branch (in phase 8, follow the execution order at the end of docs/plan/details/phase-8-ui-redesign-steps.md rather than the table order in docs/plan/README.md).
     Tell me in 2–3 lines what you are starting, then start without waiting.
     Branch `wp/<n.m>-<slug>` from main. If a dependency is not merged yet, branch from the dependency's branch instead and set the PR base to that branch (stacked PRs).
     Follow the step-level plan, one to-do after another, test-first. Do it yourself; no reviewer agent per task.
     After each to-do:
       - run `.superpowers/check.sh` (runs `cargo fmt --all`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-targets`, `cargo check -p floorlight-web --target wasm32-unknown-unknown`, and the target/ disk guard)
       - commit only if everything passes (Conventional Commits)
       - push
       - set the to-do to ☑ in docs/plan/README.md and add a CHANGELOG entry under `[Unreleased]`
     At the end of the work package: open the PR. Do NOT wait for CI; mode A picks up red CI in the next loop.
     Phase 8 exception: everything goes onto the one branch `wp/8-redesign` (stacked on main). Push after every to-do, but open NO PR before P8.R.2 (no CI until then).
     Before committing a visual to-do, run the app (`--demo`) and compare it with docs/design/ref/*.png and the mockup HTML yourself (window screenshots only).

## 2. Owner checkpoints (👤) do not stop you
When a to-do has 👤:
- implement it;
- put the exact request into the PR description under "👤 Owner checkpoint": what to test, how (commands), and what feedback you need; attach screenshots or measurements;
- add a row to "Pending owner checkpoints" in docs/plan/README.md;
- continue with the next independent work.

My answer arrives later as a PR comment or in chat and is handled by mode A.
For an action only I can take (installing the runner, sending an email address), do the same and use a clearly marked placeholder or TODO.

## 3. Questions do not stop you either, unless nothing is left to do
If something needs my decision:
- a contradiction with SPEC or an ADR
- a new dependency without a plan entry
- a budget that cannot be met
- CI still red after 2 fix attempts on the same cause
- an outward-facing action not approved yet. Approved on 2026-12-01: the public repo `floorlight-ha`, public add-on images, `v1.0.0-rc.N` tags. Not approved: making the main repo public, the `v1.0.0` tag, merging the phase 8 PR.

then write the question with options and your recommendation into the PR and the final summary, and continue with work that does not depend on it.
Stop only when every remaining work package depends on an open question or checkpoint.

## 4. Hard stops (end the session)
- mode C waits for my plan approval;
- phase 8 is complete and its PR is open, CI green, not merged: send the German summary with screenshots of every page (Mac app, web client, the HA panel) and wait for my go;
- nothing independent is left (see section 3);
- the context has been auto-compacted once: finish the current to-do (commit and push), then end.

## 5. Every session ends with this German summary
1. done: to-do IDs, PR links, CI state
2. measured: numbers, if any
3. **for me**, as a numbered list: PRs merged / still waiting for CI, checkpoints to test, questions to decide
4. what the next session will do
```

## What the prompt does in the background

| Situation | Mode | You are needed for |
|---|---|---|
| Red CI or your feedback is open | A | — |
| A phase is fully implemented | B | disputed findings (asynchronously) |
| The next phase has no step-level plan | C | approval in chat. This is the only real waiting point. |
| A 👁 preview is next (phase 8) | P | look at the deployed app and answer in the chat. The session waits. |
| Release candidate or your clean-install test is next (P8.R.3, P8.R.4) | R | OK for the tag; then wipe, install from the guides, report. The session waits. |
| Otherwise | D | 👤 checkpoints, asynchronously in the PR |

**Your job:**
1. Paste the prompt.
2. At the end of a session, work through the summary (the session merges green PRs itself):
   - test what the 👤 checkpoints ask for
   - write your feedback as a PR comment
3. Start a new session with the same prompt. It picks up your feedback first.
