# 0033. Hub protocol, pairing and roles
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (hub has its own auth); Claude (protocol, pairing, roles, bootstrap, editing rights)

## Context
The hub serves native and web clients on the home network (see 0004). It often runs headless in a cupboard. Clients must be authorised without ever seeing the HA token, and house edits from several devices must not clobber each other.

## Options considered
- [U] **The hub has its own auth** (Round 13) vs relying only on the network: the owner chose its own auth.
- [C] **Pairing code → device token** (chosen): no passwords to type on phones, and tokens can be revoked.
- [C] **Full-document save with base revision** (chosen) vs fine-grained edit merging: simple and safe.

## Decision
- [C] An axum server on a configurable port (default **7420**).
- [C] **Protocol:**
  - postcard-encoded `floorlight-protocol` messages over WebSocket, with a version handshake
  - native clients refuse a major mismatch with a clear message
  - web clients always match, because the hub serves them
- [C] **Pairing:**
  - a 6-digit code, valid for 5 minutes, shown in the hub UI, CLI or log
  - a client that enters it receives a random 256-bit device token, and the hub stores only its SHA-256 hash
  - web clients use an HttpOnly cookie, native clients a bearer token
  - native clients also pin the hub's self-signed certificate (see 0009) — *how the pin is confirmed: superseded by [0037](0037-certificate-pinning-at-pairing.md)*
- [C] **Roles:**
  - `viewer`
  - `controller`
  - `admin` (editor and settings)

  Devices can be listed and revoked in settings.
- [C] **Headless bootstrap:**
  - on first start, the hub prints a one-time **admin** pairing code to its log and CLI
  - `floorlight hub pair --role <role>` issues more codes
  - HA credentials can be entered from a native client, a browser on localhost, or a browser over HTTPS
  - a plain-HTTP browser can't submit credentials and shows a hint
  - `floorlight import <bundle>` also works
- [C] **Editing rights:** house edits require `admin`. The touch-editor PIN is an extra local lock on top (see 0015).
- [C] **House edits:** the client saves the full house document with its base revision. The hub rejects stale revisions (the client reloads) and broadcasts new ones.
- [C] **Settings split:**
  - hub-wide: HA connection, houses, dashboards, themes, thresholds
  - per device: role/hub address, language, quality, marker density, kiosk idle/night, default view

## Rationale
- Hashed, scoped, revocable tokens limit the damage from a lost device.
- The one-time admin code makes a headless hub usable without a screen.
- Revision checks prevent silent overwrites.

## Consequences
- Hub tests cover pairing, roles and revision conflicts (see 0025).
- Losing every admin device requires the CLI to issue a new admin code.
