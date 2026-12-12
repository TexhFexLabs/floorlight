# 0068. Protocol 6: camera snapshots and the asset store
- Status: Accepted (owner decisions E10 and E12, 2026-12-12)
- Date: 2026-12-12
- Decided by: Owner (what: camera snapshots through the hub, floor-plan underlays that web clients see too); Claude (wire format, limits)
- Extends: [0055](0055-protocol-4.md) and [0058](0058-protocol-5-tts-voices.md) (the version rule: mismatched app and hub refuse each other). Companion of [0067](0067-feature-package-and-house-schema-2.md).

## Context
The 1.3 feature package (ADR 0067) needs two things the wire cannot carry yet: a camera
snapshot fetched on the core host (clients never see the HA token or URL, SPEC §8.2), and
images that belong to a house (floor-plan underlays) and must reach every client, web
clients included, which have no file system.

## Decision
- [C] `PROTOCOL_VERSION` goes from 5 to **6**. A 1.2 client and a 1.3 hub refuse each other
  with the existing clear message. `Hello` stays frozen; every new message is appended at
  the end of `ClientMsg` and `ServerMsg`, so the 1.2 variants keep their postcard index
  (test `protocol_6_keeps_the_1_2_variant_indices`).
- [C] Everything else of the package travels in messages that exist: the house document
  (RON text) carries the new house data, room and direct commands are ordinary
  `Command::CallService` with an optimistic patch, people, energy, appliances and the vacuum
  are read from the entity states the replica already has.
- The new messages are specified in the addenda below as they land (camera snapshots,
  assets).

## Rationale
- One bump for the package; appending keeps the version mismatch decodable.

## Consequences
- The HA add-on, the apps and the web client update together (as for protocol 5).
