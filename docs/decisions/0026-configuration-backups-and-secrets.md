# 0026. Configuration, backups and secrets
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (in-app config, secrets storage); Claude (bundle, backup policy)

## Context
Users set floorlight up on a wall Pi with no keyboard, as well as on desktops. Secrets (HA tokens) must be protected, and setups must be portable.

## Options considered
- [U] **Config edited in the app only** (chosen) vs a hand-edit workflow with live reload: the owner chose in-app only. There is no hand-edit workflow and no live reload.
- [U] **`credentials.toml` with mode 0600 plus an optional system keyring** (chosen).
- [C] Keeping files readable TOML/RON anyway (chosen), although the UI is the editing path.

## Decision
- [U] Settings are edited in a settings UI (phase 6). Export, import and clean local backups are supported.
- [U] `credentials.toml` has mode `0600`, and the app refuses to start if the permissions are looser. An optional keyring uses Secret Service or the macOS Keychain (`keyring` feature, desktop).
- [C] `.floorlight` bundle: a zip with `manifest.toml` (format and app version), `config.toml`, `houses/` and `themes/`. **Secrets are excluded** unless the user explicitly ticks them.
- [C] Backups:
  - automatic before every save
  - rotation: last 20 plus one daily for 14 days, with a hard size cap
  - restore from the app
- [C] `floorlight import <bundle>` handles headless setups. A kiosk can import a bundle from a USB stick (see 0029).
- Hub mode splits settings into hub-wide and per-device (see 0033).

## Rationale
- In-app editing avoids invalid hand edits on kiosks.
- Readable files still allow inspection and diffing.

## Consequences
- `keyring` has a headless caveat, so it is optional.
- No secrets go in the repo. Example configs use placeholders only.
