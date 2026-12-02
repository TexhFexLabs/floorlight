# Architecture reference

Normative source: `docs/SPEC.md` §8. Contributor map: `docs/architecture.md` (check its numbers against the code; e.g. `PROTOCOL_VERSION` is defined in `crates/protocol/src/msg.rs`, read it there). Reasons: the ADRs in `docs/decisions/`.

## Crate map

| Crate (`crates/…`) | Role | Builds for wasm32 | Key files |
|---|---|---|---|
| `core` | sans-io domain: entity cache, `Core` (the core host's state machine), client `Replica` with optimistic commands, history ring buffers, visual state, alerts, sun | yes | `core.rs` (`Core::on_client`, `Upstream`), `replica.rs`, `alerts.rs`, `history.rs`, `visual.rs` |
| `ha` | HA WebSocket types and a sans-io client state machine (auth, subscribe, call_service, reconnect), HA login flow | yes | `client.rs`, `wire.rs`, `login.rs` (`CLIENT_ID`), `tokio_transport.rs` (feature-gated) |
| `protocol` | hub ↔ client messages (`ClientMsg`, `ServerMsg`), postcard codec, `PROTOCOL_VERSION`, `Role`, `HubSettings`, theme palettes on the wire, dashboards | yes | `msg.rs`, `entity.rs`, `theme.rs`, `dash.rs` |
| `house` | house model (RON, `SCHEMA_VERSION`, `migrate`), walls/openings/floors/roof meshes, room detection, editor operations, object shape kit and presets, importers (Sweet Home 3D behind feature `import-sh3d`) | yes | `model.rs`, `io.rs`, `edit.rs`, `shapes.rs`, `presets.rs`, `import/` |
| `render` | wgpu renderer: instanced blocks, walls, edges, glow, shadows, SSAO, heat field, picking, mesh atlas, quality levels | yes | `renderer.rs`, `limits.rs`, `quality.rs`, `atlas.rs`, `shaders/` |
| `ui` | egui UI: shell, overlays, detail panels, device kinds, dashboards, editor, settings, kiosk, on-screen keyboard, i18n, the design system `ds/` | yes | `app/shell.rs`, `app/state.rs`, `app/host.rs` (`Host` trait, `DevicePrefs`), `devices/`, `panels/`, `ds/`, `i18n.rs` |
| `sources` | `DataSource` trait, HA entity source, recorder backfill, poll sources (Prometheus, Glances, Uptime Kuma) | yes | `lib.rs`, `poll.rs`, `backfill.rs` |
| `hub` | axum server: WebSocket endpoint, pairing, device tokens, TLS, role checks, session fanout, ingress listener for the HA add-on, embedded web assets | native | `fanout.rs`, `roles.rs`, `pairing.rs`, `registry.rs`, `server/mod.rs` (routes), `server/http.rs`, `server/ingress.rs` |
| `app` | the `floorlight` binary: CLI and roles, winit loop, I/O thread, config files, credentials/keyring, themes on disk, bundles, importers, add-on mode, bench mode | native | `main.rs`, `args.rs`, `io_thread.rs`, `config.rs`, `themes.rs`, `import.rs`, `addon.rs`, `paths.rs` |
| `web` | WASM entry point and browser host (`Host` impl, WebSocket transport, localStorage prefs) | wasm | `lib.rs`, `host.rs`, `transport.rs` |
| `testkit` | mock HA server, mock hub client, fixtures, scenario helpers | dev | `mock_ha.rs`, `scenario.rs`, `fixtures.rs` |
| `xtask` | bench runner, budget check, web build, dist packaging, i18n lint, icon generator, Docker test, HA capture, mock HA | dev | `src/main.rs` (command list) |

## Process roles

`floorlight --role standalone|hub|hub+app|client` (`crates/app/src/args.rs`). With `SUPERVISOR_TOKEN` set (HA add-on, ADR 0048) the binary is a headless hub with files in `/data`, talks to HA through `ws://supervisor/core/websocket`, and serves the sidebar panel on a second listener (7421) behind HA ingress; HA admins map to floorlight admins, other HA users to controllers (`floorlight_hub::roles::IngressRoles`). The default hub port is 7420.

## Data flow

```
standalone:  UI ⇄ replica ⇄ in-process channel ⇄ core host ⇄ HA client ⇄ Home Assistant
hub + app:   UI ⇄ replica ⇄ in-process channel ⇄ core host ⇄ Home Assistant
             remote clients ⇄ WebSocket ⇄ hub (fanout) ⇄ core host
client:      UI ⇄ replica ⇄ WebSocket (pinned TLS) ⇄ remote hub
web:         UI ⇄ replica ⇄ browser WebSocket ⇄ hub
```

- Only the core host holds HA credentials. Clients get entity states, never the token.
- A tap applies an `OptimisticPatch` to the replica; the next frame draws it; HA's matching state confirms it, an error or timeout reverts it.
- House edits travel as a full document with its base revision (`ClientMsg::SaveHouse { base_revision, doc }`); stale revisions are refused (`SaveOutcome::Conflict`) and every client gets the new revision.
- The hub also has a small HTTP surface (`crates/hub/src/server/mod.rs`): `/health`, `/ws`, `/pair`, `/auth`, `/local/code`, `/api/house` (GET/PUT, device token as `Authorization: Bearer`), static web assets as fallback.

## Message routing in the hub

`crates/hub/src/fanout.rs` (`Fanout`) owns all sessions, sans-io, no locks:
1. `Hello` is handled first; nothing else is accepted before it.
2. `roles::allowed(role, &msg)` (`crates/hub/src/roles.rs`) gates every message: viewer may read (`GetHouse`, `GetHistory`, `GetArtwork`, `GetDeviceControls`), controller additionally `Command`, admin everything. A refused request gets `ServerMsg::Refused { what }` with `roles::request_name`.
3. Admin/host requests become `AdminRequest` and are carried out by the host (`crates/app/src/io_thread.rs`, match on `AdminRequest::…`); `SaveHouse`, `GetArtwork`, `GetHistory` become their own `Routed` variants.
4. Everything else goes to `Core::on_client` (`crates/core/src/core.rs`), which may return an `Upstream` (an HA command or entity-list request) for the HA client.
5. Broadcast state goes to every greeted session; replies only to the sender. A full session queue (`SESSION_QUEUE` = 256) marks it desynced and it gets a fresh snapshot later; the hub never waits for a client.

## Threads (native)

- Main thread: winit event loop, egui, rendering.
- I/O thread: tokio `current_thread` runtime with HA WebSocket, hub server, history, blocking HTTP via `ureq` in `spawn_blocking`.
- I/O → UI: lock-free channel plus an `EventLoopProxy` wake; one HA change causes at most one redraw. UI → I/O: non-blocking `try_send`.
- Web: single-threaded; WebSocket callbacks feed the replica.

## Hard rules and why

| Rule | Why | Enforced by |
|---|---|---|
| sans-io + wasm32 for core, ha, protocol, house, render, ui, sources | one code base for native and the browser client (ADR 0005, 0006) | CI job `wasm` |
| UI reads only the replica | same UI for every role; no credentials in clients | review; architecture |
| render on demand, idle 0 frames | kiosk panels run 24/7 on small boards | bench `idle`, budget `idle_frames = 0` |
| no per-frame allocation/locks in render path, core, replica (ADR 0036) | stable frame times on a Pi | dhat tests `crates/app/tests/alloc_orbit.rs`, `crates/core/tests/alloc*.rs`, soak test `crates/app/tests/soak.rs` |
| capped GPU limits (`pi_limits()`), u16 indices, textures ≤ 2048 / targets ≤ 4096 | what works on a Mac also works on V3D (ADR 0035) | `crates/render/src/limits.rs`, render tests |
| design system only (ADR 0040) | consistent look, theming, density, motion modes | review; `ds::gallery` |
| Fluent for every string (ADR 0028) | DE/EN UI | `cargo xtask i18n-check` (also flags string literals passed to egui in `crates/ui/src`; allowed with `// i18n-ok: <reason>`) |
| compile-time extensions only (ADR 0027) | no plugin ABI | traits `DeviceKind`, `OverlayWidget`, `WidgetProfile` (ui), `DataSource` (sources), `Importer` (house) |

## Protocol versioning

- `PROTOCOL_VERSION: u16` in `crates/protocol/src/msg.rs`, bumped on every incompatible change to `ServerMsg` or `ClientMsg`. Messages are postcard-encoded, which is positional: adding a field, reordering variants or changing a type changes the wire format.
- `Hello` is variant 0 of both enums with fields unchanged, so a mismatch stays decodable; the test `hello_layout_is_frozen` pins its bytes. Never touch it.
- From 1.0.0 on the protocol is frozen: any change to an existing message or a reorder needs a version bump. A client refuses a hub with another version and says so (users must update both). The web client always matches because the hub serves it.
- Structs inside messages (`HubSettings`, `ThemePalette`, …) are part of the wire format too.

## House file schema

The house is RON with a `schema` field (`SCHEMA_VERSION` in `crates/house/src/model.rs`). A new schema needs a migration in `floorlight_house::model::migrate`, and every migration backs the file up first (`BackupKind::Migration`). Validate with `floorlight_house::model::validate`.

## Rendering notes

- An entity change redraws only if it is visible (current floor, visible overlay, open panel or dashboard); numeric values refresh at most once per second.
- Static house geometry is rebuilt only on edits; markers live in a dynamic layer.
- Objects come from the shape kit (`floorlight_house::shapes`) packed into one mesh atlas (`render::atlas`); the catalogue `house::presets` maps object ids and looks to kit parts (ADR 0046).
- Quality levels Low/Medium/High/Ultra/Auto (`crates/render/src/quality.rs`); Ultra is Mac/desktop only and Auto never picks it (ADR 0045); low-power iGPUs get adjusted Auto choices (ADR 0049, 0050).

## Design system (`crates/ui/src/ds/`)

| Module | Holds |
|---|---|
| `tokens`, `mod.rs` (`ds::apply`, `ds::tokens(ctx)`) | colours, spacing, type scale, radii, density, motion from the theme palette |
| `color` | OKLab mixing, WCAG contrast |
| `text`, `icon`, `icons_gen.rs` | Geist / Geist Mono fonts; vector icons generated from `crates/ui/assets/icons/*.svg` |
| `motion` | `anim`, `enter`, `count_up`, `stagger`, `pulse` for Subtle / Expressive / Reduced |
| `layout` | breakpoints (Desktop, Compact, Phone), columns, rows, 44 px touch targets |
| `widgets/` | button, check, field, number, segmented, select, slider, stepper, switch, swatch, key, code |
| `surfaces/` | glass, card, sheet, dialog, popover, banner, dirty bar |
| `data/` | KPI tiles, charts, sparklines, tables, cells |
| `nav/` | rail, tab bar, side nav, header, command palette, theme popover |
| `gallery` | every component in every state: `floorlight --gallery`, web `?gallery=1` |

Screens never pick their own sizes or colours; read `ds::tokens(ctx)`.
