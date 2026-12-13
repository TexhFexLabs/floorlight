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
- The new messages are specified below.

### Camera snapshots
- [C] `ClientMsg::GetCameraSnapshot { entity }` → `ServerMsg::CameraSnapshot { entity,
  size, rgb, taken_ms }`. Any role may ask (it shows state, like `GetArtwork`).
- [C] The core host fetches `/api/camera_proxy/<entity>` from the HA origin with the
  bearer token (never a URL from the entity's attributes, never a redirect), decodes PNG or
  JPEG (≤ 8 MiB, ≤ 4096² like artwork), fits it into **1024 px** on the longest side
  without upscaling and sends **RGB8** (a 16:9 picture is about 1.7 MiB; RGBA would add a
  quarter for an alpha channel cameras do not have). `taken_ms` is the host's Unix time.
- [C] Only `camera.*` entities the core knows are fetched; anything else is answered
  empty at once. One fetch per camera serves every session that asks within 10 s, at most
  two fetches run at once, an LRU keeps 8 pictures, a failure is remembered for 10 s.
- [U] Amendment (owner decision E2, 2026-12-13): a **viewer** only gets pictures of cameras
  placed in the house (a `Camera` object bound to the entity); for any other camera it gets
  the empty answer without a request to HA. Controllers and admins still get every camera the
  core knows (the editor shows a camera before it is placed).
- [C] The client asks when a camera panel opens and every 10 s while it stays open; no
  request and no wake-up otherwise (idle = 0 frames). No live stream.
- [C] `--demo` and the web demo answer with a synthetic picture
  (`floorlight_sources::demo::camera_picture`).

### Asset store (floor-plan underlays)
- [C] `ClientMsg::PutAsset { req, name, bytes }` (admin only, like `SaveHouse`) →
  `ServerMsg::AssetStored { req, result: Ok((id, (w, h))) | Err(Notice) }`. The core host
  accepts PNG or JPEG up to **8 MiB** (`ASSET_MAX_UPLOAD`), decodes it with the artwork limits,
  fits it into **2048 px** (`ASSET_MAX_PX`, the content texture limit of ADR 0035) without
  upscaling, converts it to **8-bit grey** and stores it as PNG under
  `<houses dir>/assets/<id>.png`. The id is the SHA-256 (64 lower-case hex characters) of
  the stored bytes: the same picture stores once, a stored file is never rewritten.
  Decoding runs in `spawn_blocking`; refusals are notices (`asset-too-large`,
  `asset-not-an-image`, `asset-store-failed`, `asset-demo` in the browser demo).
- [C] `ClientMsg::GetAsset { id }` (any role: the house shows it) → `ServerMsg::Asset { id,
  px, luma }` with the grey pixels row by row (≤ 4 MiB); `(0, 0)` and empty `luma` when the
  hub has no such asset. The id is checked (64 hex characters) before the file system is
  touched, so a path never comes from a client.
- [C] The house refers to the asset by id (`Floor.underlay`, ADR 0067). Clients fetch it
  once per id and keep a few grey textures. Settings bundles carry `houses/assets/*.png`
  (checked as PNG within the limits on import, skipped when the same id exists).
- [C] Amendment (owner decision E6, 2026-12-13): message sizes through Home Assistant's
  ingress. HA core (`homeassistant/components/hassio/ingress.py`) and the Supervisor
  (`supervisor/api/ingress.py`) both proxy WebSockets with `MAX_WEBSOCKET_MESSAGE_SIZE =
  16 MiB` on each side; HTTP bodies are capped at 16 MiB (`client_max_size`). A `PutAsset`
  (≤ 8 MiB plus a few header bytes) and an `Asset` answer (≤ 4 MiB) fit, so the limits stay.
  The hub itself closed a remote session on any frame above 1 MiB except `SaveHouse` and
  `ImportBundle`; `PutAsset` now shares their 16 MiB bound. Not measured against a real
  Supervisor.
- [C] Grey instead of colour: a plan only needs lines, grey is a quarter of RGBA on the wire
  and in memory, and the editor tints it with the theme.

## Rationale
- One bump for the package; appending keeps the version mismatch decodable.
- Content addressing makes the store idempotent and safe to share between houses, and a
  bundle import can never overwrite another picture.

## Consequences
- The HA add-on, the apps and the web client update together (as for protocol 5).
