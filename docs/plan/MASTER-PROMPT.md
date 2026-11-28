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
Then check the actual state:
- git status, git fetch
- local and remote branches `wp/*`
- `gh pr list --state all --limit 30` and `gh pr checks` for every open PR
- comments on open PRs since their last commit
- the section "Pending owner checkpoints" in docs/plan/README.md

## 1. Loop: choose the first mode that applies, do it, then come back here
0. MERGE: an open PR has green CI (the `CI` workflow; `Bench (ZimaBoard)` budget failures do not block) and no unaddressed comments from me.
   → Merge it yourself (`gh pr merge N --merge --delete-branch`). Stacks bottom-up: retarget the next PR to `main` first (`gh pr edit N --base main`), then merge it. Never force-push `main`.

A. FIX FIRST: an open PR has red CI, OR my comments on a PR / in this chat are not yet addressed.
   → Check out that branch. Fix it test-first. Run fmt, clippy -D warnings and test, then commit and push.
     Reply on the PR. If a fix changes a stacked branch, rebase the branches stacked on it and force-push them with --force-with-lease (only wp/* branches, never main).
     If my comment confirms a checkpoint, remove it from "Pending owner checkpoints".

B. PHASE REVIEW DUE: every to-do of a phase is ☑ and docs/reviews/phase-<N>.md does not exist.
   → Start ONE fresh, independent reviewer subagent with the Agent tool. Give it:
     - docs/SPEC.md, the ADRs, docs/plan/phase-<N>-*.md and docs/plan/details/phase-<N>-*-steps.md
     - the phase branches and PRs
     - this job:
       - review the whole phase against the spec, the acceptance criteria and the budgets
       - look for correctness, missing tests, allocation and lock rules in the render path, the wasm rule, security, and deviations from the plan
       - run fmt, clippy, test, the wasm check and the bench scenarios available here
       - report the findings ranked by severity, with file:line
     Save the report as docs/reviews/phase-<N>.md.
     Fix all critical and important findings test-first on `wp/<N>.R-review-fixes`, stacked on the last phase branch.
     Put disputed or nit findings into the summary as questions for me, and keep going.

C. PHASE NEEDS A STEP-LEVEL PLAN: the next phase has no step-level plan, or its plan is not marked approved in docs/plan/README.md.
   → Read the code that exists now and use its real interfaces. Write docs/plan/details/phase-<N>-<slug>-steps.md with the superpowers:writing-plans skill.
     Commit it on `wp/<N>.0-plan`, then push and open a PR.
     Show me a short German summary and ask for approval. This is a HARD STOP: wait for my answer.
     After I approve, mark the plan approved in docs/plan/README.md and continue the loop.

D. IMPLEMENT: otherwise.
   → Take the first work package that has open to-dos and whose dependencies are done or exist on a branch.
     Tell me in 2–3 lines what you are starting, then start without waiting.
     Branch `wp/<n.m>-<slug>` from main. If a dependency is not merged yet, branch from the dependency's branch instead and set the PR base to that branch (stacked PRs).
     Use the superpowers:executing-plans skill and follow the step-level plan, one to-do after another, test-first. Do it yourself; no reviewer agent per task.
     After each to-do:
       - run `cargo fmt --all`, `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --workspace`
       - commit only if all three pass (Conventional Commits)
       - push
       - set the to-do to ☑ in docs/plan/README.md
     At the end of the work package: add a CHANGELOG entry and open the PR. Do NOT wait for CI; mode A picks up red CI in the next loop.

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

then write the question with options and your recommendation into the PR and the final summary, and continue with work that does not depend on it.
Stop only when every remaining work package depends on an open question or checkpoint.

## 4. Hard stops (end the session)
- mode C waits for my plan approval;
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
| Otherwise | D | 👤 checkpoints, asynchronously in the PR |

**Your job:**
1. Paste the prompt.
2. At the end of a session, work through the summary (the session merges green PRs itself):
   - test what the 👤 checkpoints ask for
   - write your feedback as a PR comment
3. Start a new session with the same prompt. It picks up your feedback first.
