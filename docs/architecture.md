# Architecture

This is the map for contributors. The normative source is [SPEC.md](SPEC.md) §8; the reasons are in the [ADRs](decisions/README.md).

## Crates

| Crate | Role | wasm32 |
|---|---|---|
| `floorlight-core` | sans-io domain: entity cache, **replica** with optimistic commands, history ring buffers, visual state | ✅ |
| `floorlight-ha` | HA WebSocket protocol types and a sans-io client state machine (auth, subscribe, call_service, reconnect), login flow | ✅ |
| `floorlight-protocol` | hub ↔ client messages (`ClientMsg`, `ServerMsg`, postcard), `PROTOCOL_VERSION` | ✅ |
| `floorlight-house` | house model (RON, schema versions), wall/opening/floor meshes, room detection, backups, importers (native features) | ✅ |
| `floorlight-render` | wgpu renderer: instanced blocks, walls, edges, glow, shadows, heat field, picking | ✅ |
| `floorlight-ui` | egui: overlays, detail panels, dashboards, editor, settings, kiosk idle machine, on-screen keyboard, i18n | ✅ |
| `floorlight-sources` | `DataSource` trait, HA entity source, recorder backfill | ✅ |
| `floorlight-hub` | axum server: WebSocket endpoint, pairing, device tokens, TLS, static web assets | native |
| `floorlight-app` | the `floorlight` binary: roles, winit loop, I/O thread, config, credentials, kiosk power | native |
| `floorlight-web` | WASM entry point and the browser host | wasm |
| `floorlight-testkit` | mock HA server, fixtures, scenario helpers | dev |
| `xtask` | bench runner, budget check, web build, i18n lint, Docker test, HA capture | dev |

The sans-io crates (everything marked ✅) never do I/O themselves: no tokio, no `std::fs` outside feature gates. Hosts (`app`, `web`) feed them bytes and timestamps and carry out what they ask for. CI checks they build for `wasm32-unknown-unknown`.

## Data flow

One model for every role:

```
standalone:  UI ⇄ replica ⇄ (in-process channel) ⇄ core host ⇄ HA client ⇄ Home Assistant
hub + app:   UI ⇄ replica ⇄ (in-process channel) ⇄ core host ⇄ Home Assistant
             native and web clients ⇄ (WebSocket) ⇄ hub ⇄ core host
client:      UI ⇄ replica ⇄ (WebSocket, pinned TLS) ⇄ remote hub ⇄ core host ⇄ Home Assistant
web:         UI ⇄ replica ⇄ (browser WebSocket) ⇄ hub ⇄ core host ⇄ Home Assistant
```

- The **UI reads only the replica**. It never talks to HA or the hub directly.
- A tap applies an **optimistic patch** to the replica, the next frame draws it, and the command goes out. A matching state change from HA confirms it; an error or a timeout reverts it.
- Only the core host holds HA credentials. Clients get entity states, never the token.
- House edits go to the core host as a full document with its base revision; stale revisions are refused and every client gets the new revision.

## Threads (native)

- **Main thread:** winit event loop, egui, rendering. No locks and no per-frame heap allocation in the render path, core and replica (`alloc_orbit` dhat test); egui may allocate but must not grow (soak test).
- **I/O thread:** a tokio `current_thread` runtime with the HA WebSocket, the hub server, history and blocking HTTP (`ureq` in `spawn_blocking`).
- I/O → UI: a lock-free channel plus an `EventLoopProxy` wake; one HA change causes at most one redraw.
- UI → I/O: non-blocking `try_send`.
- **Web:** single-threaded; WebSocket callbacks feed the replica.

## Rendering

- Render on demand: a frame is drawn only for input, a state change or a running animation. Idle draws 0 frames.
- An entity change redraws only if it is visible (current floor, a visible overlay, an open panel or dashboard); numbers refresh at most once per second, state flips never wait.
- GPU limits are capped to Raspberry Pi (V3D) values on every platform: u16 indices, content textures ≤ 2048, window-sized targets ≤ 4096 (ADR 0035).
- Static house geometry is rebuilt only on edits; markers and other dynamic things live in a separate layer.

## Protocol stability

`PROTOCOL_VERSION` is 1. Until 1.0.0, new messages are appended at the end of `ClientMsg` and `ServerMsg`. **From 1.0.0 on the protocol is frozen**: any change to an existing message, or a reorder, needs a version bump. Clients refuse a hub with another major version and say so; the web client always matches because the hub serves it.

The house file carries `schema`; a new schema needs a migration in `floorlight_house::model::migrate`, and every migration backs the file up first.

## Extension points

Extensions are compile-time only (SPEC §8.7). Built-ins use the same traits. See [dev/extending.md](dev/extending.md).

| Trait | Crate | Covers |
|---|---|---|
| `DeviceKind` | `ui` | how an entity looks in 3D, what a tap does, its detail panel |
| `OverlayWidget` | `ui` | cards and badges floating above the house |
| `WidgetProfile` | `ui` | station widget profiles such as HydroNode |
| `DataSource` | `sources` | history samples from HA or other systems |
| `Importer` | `house` | other house formats |

## Tests and budgets

- Unit and integration tests per crate; anything that touches HA uses the mock HA in `floorlight-testkit`.
- Headless snapshot tests render with lavapipe in CI; headless UI tests drive `Shell::ui_pass_for_test`.
- `cargo xtask bench` runs the SPEC §7 scenarios; `budgets.toml` holds the limits per venue and `cargo xtask budget-check` compares. Results: [perf/v1.md](perf/v1.md).
