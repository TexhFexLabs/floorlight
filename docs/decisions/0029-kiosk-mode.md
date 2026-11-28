# 0029. Kiosk mode
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
- [P] floorlight runs as a desktop app and as a kiosk.
- A wall Pi has no desktop environment and no physical keyboard.

## Options considered
- [U] **cage (Wayland kiosk compositor) + systemd unit** (chosen). winit has no KMS backend, which confirms cage.

## Decision
- [U] The kiosk runs under cage plus systemd. V1 ships a guide.
- [U] Idle behaviour:
  - after 2 min, return to the home view
  - after 5 min, dim
  - in the night window, turn the screen off
  - a touch wakes the screen
- [U] Backlight via sysfs where present, otherwise a software dim.
- [C] A built-in egui on-screen keyboard.
- [C] First setup: HA login with username and password, plus bundle import from USB or a file. `floorlight import <bundle>` covers headless setups.
- [U] Editing on the kiosk is limited and PIN-protected (see 0015).
- Kiosk idle and night settings are per device (see 0033).

## Rationale
- cage is the minimal path to full-screen Wayland without a desktop.
- The idle states save power and screen life.

## Consequences
- The kiosk systemd unit is packaged in phase 7+ (see 0030).
