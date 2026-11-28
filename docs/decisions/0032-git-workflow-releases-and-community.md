# 0032. Git workflow, releases and community
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
floorlight is open source, but the repo stays private until V1. Claude does most of the implementation, and the owner keeps merge control.

## Options considered
- [U] **Private until V1** (chosen) vs public from the start. This costs GitHub Actions minutes, since macOS runners count 10×. See 0025 for the CI consequences.
- [U] **A feature branch per work package and a PR per package** (chosen). No alternatives are recorded.

## Decision
- [U] License: MIT OR Apache-2.0.
- [U] Repository `TexhFexLabs/floorlight` (name proposed by Claude [C]), private until V1. It goes public with `1.0.0`.
- [U] Everything in the repo is English: code, comments, commits and docs.
- [U] Workflow:
  - a feature branch per work package
  - a commit per to-do, with an automatic push per to-do
  - a PR with green CI
  - the owner merges, or the merge happens after owner approval
  - `main` always builds
- [P] Commits follow Conventional Commits. Before each commit, run:
  - `cargo fmt --all`
  - `cargo clippy --all-targets --all-features -- -D warnings`
  - `cargo test --workspace`
- [C] SemVer tags `vX.Y.Z` (0.x until V1). `CHANGELOG.md` follows Keep a Changelog.
- [C] Community files: `CONTRIBUTING.md`, Contributor Covenant 2.1, `SECURITY.md`, issue templates (bug, feature, hardware report with measurements) and a PR template.
- Owner checkpoints:
  - optics, from screenshots
  - interaction on the Mac and ZimaBoard
  - touch, once hardware exists
  - Pi performance, once hardware exists
  - RoomPlan scans

## Rationale
Owner merge control and checkpoints keep a human gate on everything Claude builds.

## Consequences
- MSRV raises are recorded in the CHANGELOG (see 0025).
