# Master prompt

Use **one prompt for everything**. Start a new Claude Code session in the repo root, paste the prompt below, and answer when you are asked. The session works out the current state of the project by itself and does the right next step.

Start a new session with the same prompt again when:
- a session reports that it is finished or full, or
- you have merged PRs.

```
Continue the floorlight project. Talk to me in German.

## 0. Load context
Read CLAUDE.md, docs/SPEC.md, docs/plan/README.md and docs/plan/MASTER-PROMPT.md.
Then check the actual state:
- git status
- git fetch
- the local and remote branches `wp/*`
- `gh pr list --state all --limit 30`
- the comments on open PRs since their last commit

## 1. Choose exactly one mode
Take the first mode in this list that applies:

A. OPEN FEEDBACK
   Applies when an open PR has comments from me that are not yet addressed, or when I give feedback in this chat.
   → Check out that branch. Address the feedback with tests. Run fmt, clippy -D warnings and test. Commit and push. Reply on the PR.

B. PHASE REVIEW DUE
   Applies when every to-do of a phase is ☑ (or its PRs are open) and `docs/reviews/phase-<N>.md` does not exist yet.
   → Start ONE fresh, independent reviewer subagent with the Agent tool. Give it:
     - docs/SPEC.md, the ADRs, docs/plan/phase-<N>-*.md and docs/plan/details/phase-<N>-*-steps.md
     - the list of phase branches and PRs
     - this job:
       - review the whole phase against the spec, the acceptance criteria and the budgets
       - look for correctness, missing tests, allocation and lock rules in the render path, the wasm rule, security, and deviations from the plan
       - run fmt, clippy, test, the wasm check and the bench scenarios available here
       - report the findings ranked by severity, with file:line
     Write the report to docs/reviews/phase-<N>.md, with a row per finding.
     Then fix every finding marked critical or important, test-first, on branch `wp/<N>.R-review-fixes` (stacked on the last phase branch).
     Show me any disputed or "nit" findings and ask what to do with them.

C. PHASE NEEDS A STEP-LEVEL PLAN
   Applies when the next phase has no step-level plan, or its plan is not marked approved in docs/plan/README.md ("Approved step-level plans").
   → Read the code that exists now and use its real interfaces. Write docs/plan/details/phase-<N>-<slug>-steps.md with the superpowers:writing-plans skill.
     Show me a short German summary and STOP until I approve.
     Once I approve in this chat:
       - mark the plan approved in docs/plan/README.md
       - commit it on branch `wp/<N>.0-plan`
       - push and open a PR
       - continue with mode D.

D. IMPLEMENT THE NEXT WORK PACKAGE
   Applies otherwise.
   → Pick the first work package that has open to-dos and whose dependencies are done or exist on a branch.
     Tell me in 3–5 lines what you are starting, then start without waiting.
     Branch `wp/<n.m>-<slug>` from main. If a dependency is not merged yet, branch from the dependency's branch instead and set the PR base to that branch (stacked PRs).
     Use the superpowers:executing-plans skill and follow the step-level plan, one to-do after another, test-first. Do it yourself; no reviewer agent per task.
     After each to-do:
       - run `cargo fmt --all`, `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --workspace`
       - commit only if all three pass (Conventional Commits)
       - push
       - set the to-do to ☑ in docs/plan/README.md
     At the end of the work package:
       - add a CHANGELOG entry
       - open a PR
       - wait for green CI
       - do NOT merge
       - continue with the next work package if context allows

## 2. Always stop and report when one of these happens
- an owner checkpoint (👤): deliver screenshots, measurements or a short how-to-test in German, then wait;
- a decision that contradicts SPEC or an ADR, a new dependency without a plan entry, or a budget that cannot be met: ask me first;
- CI stays red after 2 fix attempts: report with the logs;
- your context is getting long: finish the current to-do (commit and push), then stop.

## 3. Every session ends with this German summary
1. what was done (to-do IDs, PR links)
2. what was measured (if anything)
3. what I need to do now (merge PRs, test something, approve something), as a numbered list
4. what the next session will do
```

## What the prompt does in the background

| Situation | Mode | You are needed for |
|---|---|---|
| You left feedback on a PR | A | — |
| A phase is fully implemented | B | deciding on disputed findings |
| The next phase has no step-level plan | C | approving the plan in chat ("freigegeben") |
| Otherwise | D | 👤 checkpoints, merging PRs |

**Your job is always the same:**
1. Paste the prompt.
2. Answer the questions.
3. Merge the PRs on GitHub when the summary asks you to.
4. Start a new session with the same prompt.
