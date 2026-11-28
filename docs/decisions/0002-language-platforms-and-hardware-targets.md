# 0002. Language, platforms and hardware targets
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
floorlight must run on a wall-mounted Raspberry Pi and on desktops. The owner has no Pi and no touch display right now.

## Options considered
- [P] **Rust stable, native binary, no webview** (chosen): one fast native binary, with no browser engine on the Pi.
- macOS as an unofficial dev platform: Claude's first proposal (Round 1), superseded in Round 2 after the owner said macOS must run as an app for testing.
- **macOS as a supported dev/test platform with CI build and tests** (chosen, [C] following the [U] requirement).
- Multi-window support for several screens: more code. Rejected in favour of **one instance per screen** [C].

## Decision
- [P] Linux x86_64 and aarch64 are official targets, for both desktop and kiosk.
- [P] Raspberry Pi 5 is the target and Pi 4 the minimum.
- [C] Both Pis stay "target, unverified" until measured on real hardware. Pi GPU limits are enforced on every platform (see 0003).
- [U] macOS (Apple Silicon) must run as an app for testing.
- [C] macOS is therefore a supported dev/test platform with CI build and tests. Kiosk stays Linux-only.
- [U] An unsigned macOS `.app` follows in phase 7+ (see 0030).
- [U] Dev/test hardware: ZimaBoard (Intel N-series, 4 cores, 8 GB), a Linux PC (x86_64) and a MacBook Pro M4 Pro. There is no Pi and no touch display for now.
- [U] Input: touch first, with mouse and keyboard fully equivalent.
- [U] Displays: landscape and portrait, from 800×480 up to 2560×1440. The reference is 1920×1080.
- [C] Multiple screens means multiple instances, each with one window and its own config.
- [C] Windows is a non-goal.

## Rationale
- The brief fixes Rust, Linux and the Pi.
- macOS support follows the owner's need to test on a Mac.
- "Unverified" keeps the Pi claims honest while no Pi hardware exists.
- One instance per screen avoids multi-window code.

## Consequences
- Every performance claim for the Pi is provisional until an owner hardware checkpoint (see 0024).
- macOS CI runs only on `main` and nightly, because of the private-repo minute cost (see 0025).
