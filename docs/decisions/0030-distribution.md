# 0030. Distribution
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner

## Context
V1 targets the owner and early adopters on Linux, and the repo is private until V1. Packaging work competes with V1 features.

## Options considered
- [U] **V1: `cargo build` plus a kiosk guide (cage + systemd)**. Packages come after V1 (chosen).
- [U] **After V1** (chosen): `.deb` and tarballs for amd64/arm64 via GitHub Releases, built with `cargo-deb` / `cargo-dist`, including a kiosk systemd unit. Also an unsigned macOS `.app` via a Homebrew tap.

## Decision
- V1 (phase 6) delivers source builds, the kiosk guide and the `1.0.0` release.
- Phase 7+ delivers:
  - `.deb` and tarballs (amd64/arm64) on GitHub Releases, with a kiosk systemd unit
  - an unsigned macOS `.app` via a Homebrew tap [U]
- Native mobile apps (wgpu/winit on iOS/Android) are a later extra.

## Rationale
Packaging is deferred so that V1 effort goes into features and budgets.

## Consequences
- The binary-size budget (≤ 40 MB) applies to the release build (see 0024).
- macOS stays a dev/test platform without kiosk support (see 0002). The `.app` is for running and testing, not for the wall.
