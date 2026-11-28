# 0010. Behaviour on connection loss
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Claude (lead dev, open to objection)

## Context
The HA connection can drop, for example during an HA restart or a network outage. The UI must not pretend that controls work while they don't.

## Options considered
- **Banner, greyed states, disabled controls, no command queue** (chosen): honest and simple.
- Queuing commands while offline: rejected (SPEC §5 non-goal). Replaying stale taps later could surprise users.

## Decision
- [C] Reconnect with exponential backoff from 1 s to 30 s, plus jitter.
- [C] While disconnected:
  - show a banner
  - grey out the last known states
  - disable controls
- [C] Keep no command queue.
- [C] Run a full resync after the reconnect.

## Rationale
Greyed-out last states keep the model readable without claiming they are current. The full resync removes drift.

## Consequences
- Mock-HA integration tests cover disconnect and resync (see 0025).
- [C] When a `client` or web client loses its hub, it behaves the same way: backoff reconnect, banner, greyed-out states, disabled controls, full resync.
