# Master prompt for implementation sessions

Copy one of these prompts into a new Claude Code session, started in the repo root. Every session is self-contained: it reads its context from the repo.

---

## A · Continue with the next work package (default)

```
Continue implementing floorlight. Reply to me in German.

1. Read CLAUDE.md, docs/SPEC.md and docs/plan/README.md.
2. Choose the next work package whose to-dos are open and whose dependencies are all done (☑).
   If its phase has no approved step-level plan in docs/plan/details/ yet, run prompt B instead and stop.
3. Tell me in 3–5 lines which work package you are starting and which to-dos it contains. Then go ahead without waiting.
4. Create the branch wp/<n.m>-<slug> from the current main. If a work package it depends on is not merged yet, branch from that work package's branch instead and set the PR base to it (stacked PRs).
5. Implement it yourself with the superpowers:executing-plans skill (no per-task reviewer agents), one to-do after another, following the step-level plan.
   After each to-do: run fmt, clippy -D warnings and test; commit (Conventional Commits); push.
   When the work package is done, continue with the next ready work package of the same phase in this session if context allows; otherwise stop with a summary.
6. At an owner checkpoint (👤): stop, deliver screenshots, measurements or test instructions, and wait for my feedback.
7. At the end of the work package: update the status in docs/plan/README.md and CHANGELOG.md, open a PR with green CI, and give me a short summary in German (what was done, what was measured, what is open). Do not merge.
```

## B · Start a phase (write the step-level plan first)

```
Start phase <N> of floorlight. Reply to me in German. Write no product code yet.

1. Read CLAUDE.md, docs/SPEC.md, docs/plan/README.md and docs/plan/phase-<N>-*.md, plus the relevant ADRs.
2. Read the existing code that the phase builds on: the real interfaces, not the ones the plan assumes.
3. Use the superpowers:writing-plans skill to write docs/plan/details/phase-<N>-<slug>-steps.md.
   Cover every to-do of the phase, with exact signatures, test names, assertions and commands.
4. If the plan reveals a conflict with SPEC or an ADR, ask me before resolving it.
5. Show me a short summary and wait for my approval. After I approve, commit the plan on a branch
   wp/<N>.0-plan, open a PR, and stop.
```

## E · Phase review (after all work packages of a phase are done)

```
Review phase <N> of floorlight as an independent reviewer. Reply to me in German.

1. Read CLAUDE.md, docs/SPEC.md, docs/plan/phase-<N>-*.md and docs/plan/details/phase-<N>-*-steps.md.
2. Review all PRs/branches of phase <N> (gh pr list; diff against the main state before the phase)
   using the code-review skill at high effort. Check against SPEC, ADRs, acceptance criteria and budgets:
   correctness, missing tests, allocation/lock rules in the render path, wasm rule, security, deviations from the plan.
3. Run the full checks locally (fmt, clippy -D warnings, test, wasm check) and the bench scenarios available on this machine.
4. Report findings ranked by severity with file:line. Fix nothing yourself unless I say so afterwards.
```

## C · Owner feedback on a checkpoint

```
Feedback on floorlight checkpoint <to-do ID>: <my feedback>.
Read CLAUDE.md and the open PR for this work package, then incorporate the feedback, show me the result again, and wait.
```

## D · Status overview

```
Read docs/plan/README.md and the open PRs of floorlight (gh pr list).
Reply in German: where do we stand, what is blocked, and where am I needed next?
```
