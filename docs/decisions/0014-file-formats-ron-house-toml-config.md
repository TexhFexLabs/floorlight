# 0014. File formats: RON for houses, TOML for config
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (formats); Claude (layout, paths, versioning)

## Context
floorlight stores two kinds of data:
- house geometry: nested, with tuples and enums
- app config: flat key/value settings

## Options considered
- [U] **House file = RON, app config = TOML** (chosen): RON fits Rust enums and tuples, and TOML fits flat settings.
- No other formats are recorded in the sources.

## Decision
- [U] House files are RON (`ron` 0.12). The app config is TOML (`toml` 1).
- [C] House files carry a `schema` number and are migrated forward on load. A backup is written before any migration.
- Entity references look like `Entity("domain.object_id")`. The source id is implicitly `default` in V1.
- [C] Files stay TOML and RON (readable and diffable), even though the UI is the editing path (see 0026).
- [C] Paths are resolved through XDG via `etcetera`, with platform-appropriate paths on macOS:
  - config: `~/.config/floorlight/config.toml` and `credentials.toml`
  - houses: `~/.config/floorlight/houses/*.ron` (path configurable)
  - cache: `~/.cache/floorlight/`
  - backups: `~/.local/share/floorlight/backups/`

## Rationale
- Both formats are human-readable and diffable.
- RON round-trips Rust types with little glue.
- `etcetera` was preferred over `directories` 6, which shows low activity.

## Consequences
- Every schema change needs a forward migration and a test.
