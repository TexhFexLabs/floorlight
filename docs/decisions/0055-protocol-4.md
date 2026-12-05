# 0055. Protocol 4: device profile messages
- Status: Accepted (owner decision, 2026-12-05: device profiles on the hub, every connection is a device, one device per browser in the HA panel)
- Date: 2026-12-05
- Decided by: Owner (what: device profiles, rights, locks); Claude (wire format)
- Extends: [0033](0033-hub-protocol-pairing-and-roles.md) (role rules) and the protocol version rule of phase 8 (mismatched app and hub refuse each other). Companion of [0054](0054-device-profiles.md).

## Context
1.2.0 moves every per-device setting onto the hub (ADR 0054). Clients need to read their own profile, edit it, and admins need to see and edit every device, the defaults and the locks. Browsers in the Home Assistant panel have no pairing token, so the hub cannot tell two browsers apart without help.

## Decision
- [C] `PROTOCOL_VERSION` goes from 3 to **4**. A 1.1 client and a 1.2 hub refuse each other with the existing clear message.
- [C] `Hello` stays frozen (variant 0, fields unchanged) on both sides. New messages are appended at the end of `ClientMsg` and `ServerMsg`.
- [C] The profile model lives in `floorlight-protocol::profile`: `FieldKey` (one variant per synced field, stable snake_case names, append only), `Profile { values, houses, locks }`, `ProfileView { own, defaults, rev }`, `DeviceKey::{Paired(DeviceId), Local, Browser([u8; 16])}`. Values are strings; each client parses them with its existing per-field parsers, so an unreadable value falls through to the next layer instead of failing the message.
- [C] **Client → hub:**
  - `Identify { browser, agent }`: an HA panel browser names itself **right after `Hello`** with its 128-bit id from `localStorage` and its user agent. Paired and local clients never send it.
  - `GetProfile { target }`, `SetProfile { target, house, own, base_rev }`: `target: None` = the session's own device; `Some` = another device.
  - `SetDefaults(Profile)`, `SetLocks { target, locks }`, `ListProfiles`, `DeviceAction { target, action }` with `DeviceActionKind::{Reload, Identify, Reset, CopyFrom, Remove, Rename}`.
  - `TestAnnounce`: a test announcement on the device's own speaker.
- [C] **Hub → client:** `Profile { key: Option<DeviceKey>, mine, view }` (`mine` marks the receiving session's own device; the key is `None` for an HA panel session that has not identified: it gets the defaults only), `Profiles(Vec<ProfileEntry>)`, `DeviceDo(Reload | Identify)`, `ProfileConflict` (sent right after the hub's current `Profile` when a write was based on an old revision).
- [O] **Rights** (`roles::allowed`): `Identify`, `GetProfile { None }`, `SetProfile { None }` and `TestAnnounce` are allowed for every role (everyone edits their own device); every other new message is admin-only. Locks are enforced by the hub on the device's own writes (ADR 0054), not by the role table.
- [C] **Themes** (announced here, done in P10.4.1 / ADR 0056): `ServerMsg::Theme` will carry every available palette, so each device picks its own theme from its profile.

## Rationale
- Strings per field keep the wire format stable while fields are added: a new field is a new `FieldKey` variant, not a new struct layout, and an old value that a newer client cannot parse is simply ignored.
- A separate `Identify` keeps `Hello` decodable across versions, which the mismatch message depends on.

## Consequences
- 1.1 clients cannot connect to a 1.2 hub (and the other way round); both say so.
- The fanout answers the new messages with `Refused` until the hub's profile store exists (P10.2.1/P10.2.2).
