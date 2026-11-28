# 0001. Record architecture decisions
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Claude (lead dev, open to objection)

## Context
floorlight's design was settled in a structured interview between the project owner and Claude (lead developer), on top of a project brief. The raw answers sit in `docs/decisions/_interview-log.md`, which calls itself a "working file, becomes ADRs after approval". `docs/SPEC.md` is the consolidated specification. We need a durable, reviewable record of *why* each decision was made.

## Options considered
- **One ADR per decision, derived from the interview log and SPEC** (chosen): small, reviewable, linkable from code and PRs.
- Keep only the interview log: complete but chronological, mixes rounds, hard to cite.
- Keep only SPEC.md: states *what*, rarely *why* or *who*.

## Decision
- Each decision gets one Markdown file `docs/decisions/NNNN-kebab-title.md` with the sections Context, Options considered, Decision, Rationale, Consequences.
- `docs/decisions/README.md` indexes all ADRs.
- Every decision carries its origin, using the same markers as SPEC and the log:
  - **[U]** Owner: decided by the project owner
  - **[C]** Claude: decided by the lead developer, open to objection
  - **[P]** Project brief: fixed before the interview
- Where an ADR mixes origins, the marker is given per bullet. SPEC treats unmarked implementation details as [C].
- `_interview-log.md` stays the raw record. It is not edited. ADRs quote it, they do not replace it. Superseded log entries keep a note pointing to the later round.
- New ADRs start as "Proposed (pending owner approval)". They become "Accepted" once the owner approves.
- [C] **Supersede rule:** a changed decision gets a new ADR that supersedes the old one. Both files link to each other, and the old ADR's status becomes "Superseded by NNNN".

## Rationale
- The markers make clear which decisions the owner holds firmly ([U], [P]) and which are Claude's defaults that the owner can overturn cheaply ([C]).
- Superseding instead of editing keeps the history of why a decision changed.

## Consequences
- When SPEC and the log disagree, the ADR states both and flags the gap as "Open:" until a source is fixed.
- Accepted ADRs are not rewritten. A change means a new ADR.
