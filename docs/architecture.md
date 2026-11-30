# Architecture

floorlight is a Cargo workspace. One binary (`floorlight-app`) plays every native role; the browser client (`floorlight-web`) is the same UI compiled to WebAssembly.

## Crates

| Crate | Does | Runs on |
|---|---|---|
| `floorlight-protocol` | entity types, `ClientMsg`/`ServerMsg` (postcard), themes, dashboards | all |
| `floorlight-core` | entity cache, the core (HA ↔ clients), the client `Replica` with optimistic commands, history buffers, the sun | all (sans-io) |
| `floorlight-ha` | HA WebSocket messages, the sans-io client state machine, the login flow | all; `tokio` transport native only |
| `floorlight-house` | the house model (RON), wall/opening/floor geometry, rooms, editing, backups (`fs`), Sweet Home 3D import | all; `fs`, `import-sh3d` native |
| `floorlight-render` | wgpu renderer: instanced blocks, walls, edges, glow, sun shadow map, heatmap, picking | all |
| `floorlight-ui` | egui: shell, overlays, panels, editor, dashboards, settings, kiosk, on-screen keyboard, design tokens, i18n | all |
| `floorlight-sources` | `DataSource` trait, HA source, recorder backfill | all |
| `floorlight-hub` | hub server (axum): pairing, tokens and roles, fan-out to sessions, web assets | native |
| `floorlight-app` | the binary: roles, I/O thread, config and credentials, bundles, HA login over HTTP, kiosk power | native |
| `floorlight-web` | the WASM shell and its WebSocket transport | wasm32 |
| `floorlight-testkit` | mock Home Assistant (WS + auth endpoints), mock hub client | tests |
| `xtask` | benches, budgets, web build, i18n lint, fixtures | dev |

The crates marked *all* build for `wasm32-unknown-unknown`: no tokio and no `std::fs` outside feature gates (CI checks it).

## Data flow

```
Home Assistant ──WS──▶ ha::HaClient ──▶ core::Core ──ServerMsg──▶ Replica ──▶ ui::Shell ──▶ render
                       (I/O thread)      (cache, history,          (per client)  (egui, overlays)
                                          sun, fan-out)
UI input ──▶ Shell ──ClientMsg──▶ core ──call_service──▶ HA
```

- The **core host** (standalone or hub) owns HA, the house file, settings and credentials. It runs on an I/O thread (tokio current-thread) and talks to its own UI through an in-process channel, to remote clients over WebSocket (TLS, pinned for native clients; a cookie for browsers).
- The **UI reads only the `Replica`**. It never talks to HA or the hub directly; commands are shown optimistically and confirmed or rolled back.
- **Render on demand**: a frame is drawn only when the replica changed something visible, on input, or for an animation; idle is zero frames. The render path, the core and the replica do not allocate per frame (a dhat test enforces it).

## Threads (native)

The winit main thread runs the shell and the renderer; the I/O thread runs HA, the hub server, history and blocking jobs (artwork, login, bundles) on `spawn_blocking`.

## Protocol

`ServerMsg` and `ClientMsg` are postcard-encoded and positional: hub and clients must be the same version. From 1.0.0 on, the protocol is frozen; a change bumps `PROTOCOL_VERSION`, and native clients refuse a different major with a clear message (the web client is always served by its hub).

## Extension points

Compile-time only (ADR 0027): `DeviceKind`, `OverlayWidget`, `DataSource`, `Importer`. See [docs/dev/extending.md](dev/extending.md).
