# 0007. Home Assistant WebSocket and optimistic UI
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
floorlight controls the home only through Home Assistant. Taps must look instant, while HA stays the source of truth.

## Options considered
- [P] **HA WebSocket API with `subscribe_entities`, `call_service`, a local cache and optimistic UI** (chosen).
- [U] Syncing rooms and floors from HA areas: rejected. The house file owns them (see 0013).

## Decision
- [P] The client uses the HA WebSocket API:
  - `auth`, `get_config`
  - `subscribe_entities`: compressed diff `a` / `c` (+/-) / `r`, fields s/a/c/lc/lu
  - `call_service`
- [C] Further commands:
  - `history/history_during_period` for backfill (see 0023)
  - `subscribe_events` for `hydronode_*` (see 0022)
  - device and entity registry listing where permitted, falling back to a manual entity list
- [C] The optimistic state machine lives in the replica:
  - **pending → confirmed** when a matching state change arrives
  - **pending → reverted** on error or after a 5 s timeout
- [C] V1 supports one HA instance. Entity references carry a source id (implicitly `default`), so more instances can come later.
- [U] HA areas and floors are ignored. Entities are assigned manually.

## Rationale
- `subscribe_entities` is still documented and sends compact diffs.
- Optimistic state in the replica gives a next-frame response in every role (see 0006).

## Consequences
- Registry commands may need admin rights, hence the manual entity list fallback.
- The mock HA server covers auth, diffs, `call_service` success/error/timeout, disconnect/resync and the optimistic revert (see 0025).
