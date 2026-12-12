# floorlight – Specification

> Status: **Draft for approval** · Date: 2026-11-28 · Decisions: see [`docs/decisions/`](decisions/)
>
> Markers: **[U]** decided by the project owner · **[C]** decided by the lead developer (Claude), open to objection · **[P]** fixed in the project brief. Unmarked implementation details are [C].

## 1. Vision

floorlight shows your home as an interactive **3D model** and controls it through **Home Assistant (HA)**.

You orbit, pan and zoom the house with finger or mouse. You tap a lamp in the model and it switches; the model shows the new state **in the next frame**. Overlays float above devices: a media player above the soundbar, temperatures above rooms, a weather station in the garden. Lit lamps glow. The live sun shines through the real windows. Extra dashboards show server load and service status.

It is a native Rust application, light enough for a Raspberry Pi on the wall. One device can act as a **hub**, and other devices (a Mac, phones, tablets, browsers) connect to it as clients.

**The look** [P] is a clean **blueprint style**: walls, furniture and devices as true-3D blocks with crisp edges and flat colours. It is not photorealistic.

**The functional reference** [P] is NeonPlan 3D, a browser-based HA panel. floorlight is its own implementation. It takes no code, assets or branding from NeonPlan.

**Generic, not bespoke.** floorlight is open source and works for any home and any HA installation. Everything house-specific lives in configuration and house files.

## 2. Audience

- **Home Assistant users** who want a spatial control surface: a wall tablet, a desktop, a phone.
- **Homelab owners** who want server health next to their home.
- **Contributors** who extend device kinds, widgets, data sources or importers in Rust.

## 3. Platforms and roles

| Item | Decision |
|---|---|
| OS | Linux x86_64 + aarch64 (official) [P]; macOS (Apple Silicon) must run as an app for testing [U] → supported dev/test platform with CI build + tests [C]; unsigned `.app` in phase 7+ [U] |
| Display | Desktop window (Wayland/X11, macOS) and kiosk without desktop via **cage** + systemd [U] |
| Hardware targets | Pi 5 = target, Pi 4 = minimum [P]. Both are **"target, unverified"** until measured on real hardware [C]. Dev/test hardware: ZimaBoard (Intel N-series, 8 GB), Linux PC, MacBook Pro M4 Pro [U] |
| Input | Touch first, mouse/keyboard fully equivalent [U] |
| Resolutions | Landscape + portrait, 800×480 … 2560×1440; reference 1920×1080 [U] |
| Multiple screens | One instance per screen [C] |
| Web | Browser client (Rust → WASM, WebGPU with WebGL2 fallback), served by the hub [U] |

**Process roles.** There is one binary, `floorlight`, and the role is chosen at setup [U]:

| Role | What runs | Use case |
|---|---|---|
| `standalone` | core + native UI in one process; hub listener off (can be switched on later = `hub+app`) | single Mac or single wall tablet |
| `hub` | core + hub server (+ optional web assets), headless | Pi in a cupboard |
| `hub+app` | core + hub server + native UI in one process | wall Pi that also serves phones |
| `+web` (hub option) | hub additionally serves the embedded web client | browser access for all devices |
| `client` | native UI connected to a remote hub | Mac using the Pi's hub |
| web client | WASM app in a browser, loaded from the hub | phones, tablets, any PC |

## 4. Scope by phase

The brief's phases are renumbered because Hub + Web moved into V1 [U]. **V1 = phases 1–6.**

### Phase 1 – Foundation and vertical slice
- Repo, workspace, CI (fmt, clippy, tests, x86_64/aarch64/macOS builds, wasm32 check), MSRV job.
- Measurement tooling: frame-time histogram, input→present and state→present latency, RSS + GPU allocation tracking, start-up timestamps, `--bench` scenario runner, budget checker.
- Mock HA WebSocket server (testkit).
- Sans-io core: entity cache, house data model, protocol messages, in-process transport.
- HA client:
  - auth via long-lived token
  - `get_config`, `subscribe_entities` (compressed diff `a`/`c`/`r`), `call_service`
  - reconnect with resync
- House file (RON): load and save. Mesh generation: extrude walls, cut openings, triangulate floors, feature-edge lines.
- Renderer: instanced blocks, edge lines, MSAA, picking, render-on-demand, Pi-limit enforcement.
- Camera: orbit, pan, zoom, inertia.
- **Vertical slice:** connect to HA → one block in 3D → tap → the lamp switches and the change is visible in the next frame (optimistic), then reconciled.

### Phase 2 – Switching and editor
- Device kinds:
  - lights (ceiling/pendant, floor/table, spot, LED strip, generic) with real colour and brightness
  - switch
  - generic on/off block
  - binary_sensor door/window with **swing animation**
- Interaction:
  - tap toggles
  - long press (~400 ms) or right click opens the detail panel
  - a movement threshold stops a drag from toggling
- Detail panel: side panel in landscape, bottom sheet in portrait. It shows only the controls the light supports (brightness, colour temperature, colour wheel per `supported_color_modes`).
- Optimistic state machine: pending → confirmed, or pending → reverted on error or timeout (5 s) [C].
- Editor (desktop, mouse):
  - draw walls as a graph, joined cleanly
  - double tap inside a closed region to detect a room
  - openings for doors and windows, with hinge side and opening direction
  - floors
  - object library (primitives and multi-box presets)
  - lamp and sensor objects
  - entity assignment through search by name, id or domain
  - grid 10 cm, snapping, live length labels, numeric entry
  - undo/redo
- Touch editor mode: move objects and assign entities, protected by a PIN.
- Sweet Home 3D import (.sh3: walls, doors, windows, rooms, furniture as boxes).

### Phase 3 – Hub and web
- Hub server: WebSocket protocol, pairing codes, device tokens, roles, static web assets, optional TLS.
- Client role for the native app (`--connect`).
- WASM web client with the same renderer and UI, render-on-demand via `requestAnimationFrame`, PWA manifest.
- Hub-wide vs per-device settings split.
- House edits through the hub with revision check.

### Phase 4 – Overlays and dashboards
- Overlay system:
  - anchored to objects or room centroids, constant screen size
  - distance fade, priority-based collision hiding
  - marker density None / Important / All, plus per device: always, only when active, never
- Media card: title, artwork (scaled to 256×256, LRU cache of max 16 ≈ 4 MB [C]), play/pause, next/prev, volume, source.
- **Sonos groups** (join/unjoin) and **Apple TV remote** (d-pad, menu, home via `remote.send_command`).
- Room climate badges: temperature, humidity, CO₂, generic numeric sensors.
- **Heatmap**: room floors tinted by temperature, humidity or CO₂, toggleable, with a legend.
- **Weather station** widget: bound to an HA device or a manual entity list; the user picks the values shown; current values only.
- **HydroNode profile** for the station widget:
  - incident badge with severity
  - AQI band colour
  - analysis summary in the panel
  - live `hydronode_incident` / `hydronode_analysis` events
- **Server dashboards** from HA entities:
  - dashboard page with a tile grid
  - mini overlay on a placed server object, with warning markers
  - warning and critical thresholds
  - 24 h history ring buffer, backfilled from the HA recorder on start
  - sparklines and line charts drawn with the egui painter

### Phase 5 – Light and sun
- Lamp glow: billboard glow, floor decal and optional cone, additive blending, no dynamic light per lamp.
- Sun:
  - position from HA `get_config` (lat/lon/elevation/time zone) and the house's north angle
  - **live only**, no time scrubber [U]
- One directional light with a 2048² shadow map and 3×3 PCF.
- The shadow map is re-rendered only when the sun moves more than 1° (about every 4 minutes) or the geometry changes [C].
- An invisible ceiling slab per floor casts shadows, so the sun enters only through windows. There is no roof [U].
- Themes: Blueprint dark and light, with optional automatic switching at sunrise and sunset, and theme files [U].

### Phase 6 – V1 completion
- Settings UI (config is edited **in the app only** [U]).
- Export and import of a `.floorlight` bundle.
- Automatic rotating backups and restore.
- HA login flow (username, password, MFA, refresh token) without a browser.
- Optional system keyring.
- On-screen keyboard (kiosk).
- Kiosk mode:
  - cage + systemd guide
  - idle → home view (2 min)
  - dim (5 min)
  - night window → screen off
  - backlight via sysfs, with a software dim fallback
- i18n: German and English complete.
- Budget verification report, docs, `1.0.0` release, repo goes public [U].

### Phase 7+ – Extras (after V1)
- More device kinds:
  - cover (blind slab moving in the window)
  - climate
  - fan
  - lock (with confirmation)
  - scene / script / button
- RoomPlan import: a spike with real scans first, then USDZ via `openusd` plus CapturedRoom JSON. The owner supplies the LiDAR scans [U]. *Superseded by [ADR 0074](decisions/0074-roomplan-import.md): JSON only (`CapturedStructure` / `CapturedRoom`), no `openusd`.*
- Presence:
  - mmWave LD2450 (x/y targets → house coordinates via the sensor pose)
  - Aqara FP2 (zones → rooms)
- WiFi coverage map:
  - measured RSSI points, interpolated
  - simulation (AP + wall attenuation) optional
- More data sources: Prometheus, Glances, Uptime Kuma.
- Editor comfort: a roof (flat or gable), wall view, a visual type designer.
- Distribution:
  - `.deb` and tarballs for amd64/arm64 via GitHub Releases, with a kiosk systemd unit
  - unsigned macOS `.app` via a Homebrew tap [U]
- Multiple HA instances [C: data model prepared].
- Native mobile apps (wgpu/winit on iOS/Android). *iOS superseded by [ADR 0071](decisions/0071-ios-app-architecture.md): a SwiftUI host around the Rust renderer and egui shell, without winit.*

## 5. Non-goals

- Photorealism, PBR materials, a dynamic light per lamp, global illumination.
- Replacing the HA frontend: no automation editor, no entity configuration.
- Runtime plugins (WASM, dylib) or declarative type files. Extension is **compile-time only** [U].
- Exposing the hub directly to the internet. Remote access goes through a VPN or reverse proxy [U].
- Auto-syncing rooms and floors from HA areas. The house file owns rooms and floors [U].
- Queuing commands while offline.
- Windows support [C].
- User profiles: one device = one HA user [U]; the per-device settings layout does not block profiles later [C].

**Anti-goals** (these would make floorlight a failure even if it works):
- A tap that needs more than one frame to show its result.
- Noticeable CPU or GPU use while idle.
- Anything tailored to one specific house.

## 6. Device scope V1 [U]

| Kind | 3D representation | Tap | Long press / panel |
|---|---|---|---|
| `light` | Lamp object by type: ceiling/pendant (cone + floor decal), floor/table (sphere glow), spot (narrow cone), LED strip (line glow along a polyline), generic. Real rgb or colour temperature; brightness drives glow and decal. | toggle | brightness, colour temperature, colour wheel (only what is supported) |
| `switch` / generic on-off | block with an emissive accent when on | toggle | state, last changed |
| `binary_sensor` (door/window) | door leaf or sash **swings** to show open/closed (hinge side and direction come from the editor) | – | state, history |
| `binary_sensor` (other) | marker colour | – | state |
| `sensor` | room badge or object badge; heatmap source | – | value, 24 h chart |
| `media_player` | object glows while playing; media card overlay | play/pause | full media panel, Sonos groups, Apple TV remote |
| weather station (HA device) | station widget overlay | – | all values, HydroNode analysis |
| server (HA entities) | server object with a mini overlay (CPU/RAM bars, status) | open dashboard page | – |

Unknown on/off entities can be placed as a generic block. All other entities are display-only [C].

## 7. Performance budgets [U]

Reference scene:
- 1920×1080
- 2 floors, ~200 walls, ~300 objects, ~150 bound entities

| Budget | Pi 5 | Pi 4 | ZimaBoard | How it is measured |
|---|---|---|---|---|
| Tap → visible | **next frame**, ≤ 33 ms | ≤ 50 ms | ≤ 20 ms | timestamp of the input event → `present()`, logged by the app |
| HA change → visible | **next frame**, ≤ 33 ms | ≤ 50 ms | ≤ 20 ms | timestamp when the WS frame arrives → `present()`, scripted by the mock HA |
| Orbit, frame time p95 | ≤ 33 ms (aim 60 FPS) | ≤ 33 ms @ 720p | ≤ 16.7 ms @ 1080p | `--bench orbit` 10 s scripted orbit, histogram |
| Idle CPU | < 2 % of one core, 0 frames drawn | < 2 % | < 2 % | 60 s idle, `/proc/self/stat` + frame counter |
| RAM total | ≤ 250 MB normal (brief aims for ~150 MB), ≤ 500 MB max, hard 2 GB | same | same | RSS + own GPU allocation tracker |
| Start → first frame | ≤ 3 s | ≤ 6 s | ≤ 2 s | process start → first present |
| Binary (release, stripped, incl. embedded web assets [C]) | ≤ 40 MB | | | CI size check |

**Web client target** [C]: orbit at ≥ 30 FPS p95 on a 2022+ phone or tablet; first load ≤ 5 MB compressed.

**"Next frame" is a hard rule.** Any state the client knows is drawn in the next presented frame. If a budget proves impossible for an important feature, floorlight reports measurements to the owner before loosening it [U].

Measurement venues [U]:

| Venue | Scope |
|---|---|
| GitHub CI, Linux | lavapipe software Vulkan: snapshots and **relative** CPU-side regressions only |
| Local Docker on macOS | the same as CI, reproducible; no FPS claims |
| MacBook M4 Pro (Metal) | dev; not representative of a Pi |
| ZimaBoard | self-hosted runner, real Intel GPU; absolute budgets + heavy Linux jobs; runs on pushes to `main`, on PRs from branches inside the repo, and on manual dispatch; **never on fork PRs** (relevant once public) [C] |
| Pi 4/5 | manual, owner-assisted, once hardware exists |

## 8. Architecture

### 8.1 Workspace

All crates are prefixed `floorlight-` [C].

| Crate | Role | wasm32 |
|---|---|---|
| `core` | Sans-io domain:<br>• house data model, entity cache, object↔entity↔room mapping<br>• optimistic command state machine<br>• history ring buffers | ✅ |
| `ha` | HA WebSocket protocol types and **sans-io** client state machine (auth, subscribe, call_service, reconnect policy); transport adapters behind features | ✅ (core) |
| `protocol` | Hub↔client messages (serde + `postcard`), protocol version | ✅ |
| `house` | RON load/save + schema versioning, mesh generation, room detection, SH3D importer (feature) | ✅ (importers native) |
| `render` | wgpu renderer:<br>• instancing, edges, glow, shadows<br>• picking, heatmap field | ✅ |
| `ui` | egui:<br>• overlays, panels, dashboards<br>• editor, settings, on-screen keyboard | ✅ |
| `sources` | `DataSource` trait + HA-entity source | ✅ |
| `hub` | axum server: WS endpoint, pairing, device tokens, static assets | native |
| `app` | native binary: roles, winit event loop, I/O thread, config, kiosk | native |
| `web` | WASM entry (cdylib), web-sys WebSocket transport | wasm |
| `testkit` | mock HA server, mock hub, scenario runner, fixture houses | dev |
| `xtask` | bench runner, budget checker, web build, release helpers | dev |

### 8.2 Data flow (one model for all roles)

The UI never talks to HA directly. The UI holds a **client replica**. The replica consumes `protocol::ServerMsg` deltas and emits `protocol::ClientMsg` commands.

```
standalone:  UI replica ⇄ (in-process channel) ⇄ Core ⇄ HA client ⇄ HA
hub+app:     UI replica ⇄ (in-process channel) ⇄ Core ⇄ HA
             web/native clients ⇄ (WebSocket) ⇄ Hub ⇄ Core
client:      UI replica ⇄ (WebSocket) ⇄ remote Hub ⇄ Core ⇄ HA
```

- **Optimistic UI lives in the replica.** A tap updates the replica immediately, the frame is redrawn, and the command goes out. The confirmation (a matching state change) reconciles it. An error or timeout reverts it.
- **Only the core holds HA credentials.** In hub mode, clients never see the HA token.

### 8.3 Threads (native) [P/C]

- **Main thread:** winit event loop, egui, render. No locks in the render path.
- **Allocation rule [C]:**
  - floorlight's 3D render path, the core and the replica make **zero heap allocations per frame** in a steady orbit; a dhat test checks this. wgpu's internal per-frame allocations are measured and must not accumulate (ADR 0036).
  - egui may allocate per frame, but the steady-state heap must not grow; a 10-minute soak test checks this.
- **I/O thread:** tokio `current_thread` runtime. It runs the HA WebSocket, the hub server (when enabled), and blocking HTTP via `ureq` in `spawn_blocking` (HA login flow, artwork through the HA media proxy).
- **Channels:**
  - I/O → UI: lock-free channel plus `EventLoopProxy` wake-up, so an HA change triggers exactly one redraw.
  - UI → I/O: non-blocking `try_send`.
- **Web:** single-threaded; the WebSocket callbacks feed the replica.

### 8.4 Rendering [P/C]

- wgpu with **Pi limits enforced on every platform**:
  - limits come from `adapter.limits()`, capped to V3D values (content textures ≤ 2048, window-sized targets ≤ 4096 per ADR 0035, ≤ 15 inter-stage variables)
  - u16 indices unless `FULL_DRAW_INDEX_UINT32` is present
  - manual adapter choice, with a GL fallback
- Backend default: GLES on Pi 4, Vulkan on Pi 5, Metal on macOS, WebGPU→WebGL2 on the web.
- **Render on demand:** a frame is drawn only on a state change, input, or a running animation (inertia, wall cutaway, door swing, floor switch).
- **Redraw policy under live HA traffic [C]:**
  - An entity change triggers a redraw only if the entity is bound to something visible: the current floor, a visible overlay, an open panel, or the open dashboard page.
  - All changes that arrive before a frame are coalesced into that frame.
  - Continuously changing numeric values (power, signal strength) refresh their display at most once per second.
  - State flips (on/off, open/closed, playing/paused) are never throttled, so the "next frame" rule applies to them.
  - The idle benchmark runs with realistic recorded noise traffic, not a silent mock.
- Geometry:
  - static house geometry: instanced blocks + wall meshes + feature-edge line meshes, rebuilt only on edit
  - dynamic layer (markers, later persons): separate, never triggers a mesh rebuild
- MSAA 4×. Quality presets Low / Medium / High / Auto control MSAA, shadow map 1024/2048 and render scale 0.75–1.0.
- Picking: CPU ray against per-object AABBs or OBBs (no GPU readback).
- Walls:
  - **cutaway** lowers camera-facing walls to a ~30 cm plinth, with a short animation [U]
  - toggles for all walls high or all walls low
- Floors:
  - active floor shown; floors above hidden, floors below dimmed [U]
  - **exploded view** stacks all floors [U]; in it, walls are forced low and only important overlays show [C]
- Per-floor scalar field (bounded texture, max 512²) for the heatmap now and the WiFi map later.

### 8.5 Camera [C]

- Gestures:

  | Action | Touch | Mouse |
  |---|---|---|
  | Orbit | 1 finger | left button drag |
  | Pan | 2 fingers | right or middle button drag |
  | Zoom | pinch | wheel |

- Tilt clamped to 20°–89°; zoom clamped to the house bounds.
- Inertia: exponential damping, ~300 ms.
- Double tap on a room floor focuses that room; a double tap outside goes back.
- Saved views: a home view per floor and named views, stored in the house file.

### 8.6 Hub [U/C]

- An axum server bound to a configurable port (default 7420).
- **Pairing:** the hub shows a 6-digit code in its UI, CLI or log, valid for 5 minutes. A client that enters it receives a random 256-bit device token; the hub stores only a SHA-256 hash.
- **Roles:**
  - `viewer`
  - `controller`
  - `admin` (editor and settings)
- Devices can be listed and revoked in settings.
- Web clients use an HttpOnly cookie; native clients use a bearer token.
- **Protocol:**
  - postcard-encoded `protocol` messages over WebSocket
  - version handshake; the web client is always served by the hub, so it always matches; native clients refuse a major mismatch with a clear message
- **House edits:** a client saves the full house document with its base revision. The hub rejects stale revisions (the client reloads) and broadcasts new revisions.
- **Settings split:**
  - **hub-wide:** HA connection, houses, dashboards, themes, thresholds
  - **per device:** role/hub address, language, quality, marker density, kiosk idle/night settings, default view
- **Headless bootstrap [C]:**
  - On first start the hub prints a one-time **admin** pairing code to its log and CLI. `floorlight hub pair --role <role>` issues more codes.
  - HA credentials can be entered from a native client, a browser on localhost, or a browser over HTTPS. A browser over plain HTTP cannot submit credentials and shows a hint instead.
  - Importing a bundle (`floorlight import`) also works.
- **Native transport [C]:** the hub generates a self-signed certificate. Native clients pin it during pairing (the user compares the fingerprint, and the pairing code binds the pairing to it; ADR 0037), so native ↔ hub traffic is always encrypted.
- **Editing rights [C]:** house edits require `admin`. The touch-editor PIN is an extra local lock, so a wall kiosk that may edit is paired as `admin` and protected by a PIN.
- **TLS for web:** optional (certificate and key files). **Without HTTPS, browsers disable WebGPU and PWA install**, so the web client falls back to WebGL2. The documented recommendation is a reverse proxy or Tailscale HTTPS for full speed.
- **Internet access:** through a VPN or reverse proxy only, which is documented. The hub is never meant to face the internet directly.

### 8.7 Extensibility [U: compile-time only; C: extension points]

Extension is **compile-time only**, through traits, registries and Cargo features:

| Extension point | Covers |
|---|---|
| `DeviceKind` | 3D representation, tap/long-press behaviour, panel |
| `OverlayWidget` | overlay widgets |
| `WidgetProfile` | widget profiles such as HydroNode |
| `DataSource` | data sources |
| `Importer` | importers |

Built-ins use the same traits. Optional parts sit behind features (`hub`, `web-assets`, `import-sh3d`, `keyring`).

## 9. Home Assistant integration [P/U/C]

- **Transport:** `ws://` and `wss://` (rustls, system roots plus an optional custom CA file) [U].
- **Auth** (both methods wanted [U]; method and phasing [C]):
  - long-lived token (phase 1)
  - **HA login flow** (`/auth/login_flow` with username, password and MFA → authorization code → access and refresh token), with no browser needed (phase 6)
- **Commands:**
  - `auth`, `get_config`, `subscribe_entities`, `call_service`
  - `history/history_during_period` (backfill)
  - `subscribe_events` for `hydronode_*`
  - device and entity registry listing where permitted, falling back to a manual entity list [C]
- **On disconnect** [C] (the same behaviour applies when a client loses its hub):
  - reconnect with exponential backoff 1 s → 30 s plus jitter
  - a banner is shown; states are greyed out; controls are disabled
  - no command queue
  - a full resync follows the reconnect
- **Instances:** one HA instance in V1. Entity references carry a source id, so multiple instances can come later [C].
- **Areas and floors:** HA areas and floors are ignored. The house file owns rooms and floors, and entities are assigned manually [U].

## 10. Data formats

### 10.1 House file – RON [U]

```ron
House(
  schema: 1,
  name: "Example",
  north_deg: 12.5,                // clockwise from +Y
  units: Metric,                  // display only; storage is always metres
  floors: [
    Floor(
      id: "eg", name: "Ground floor", elevation: 0.0, height: 2.6,
      // walls are drawn as polylines [U] and stored as a node graph so junctions stay shared [C]
      nodes: { "n1": (0.0, 0.0), "n2": (6.0, 0.0) },
      walls: [
        Wall(id: "w1", from: "n1", to: "n2", thickness: 0.24, height: None,
             openings: [
               Opening(id: "o1", kind: Window, offset: 1.0, width: 1.0,
                       sill: 0.9, height: 1.2, hinge: Left, swing: Inward,
                       contact: Some(Entity("binary_sensor.living_window"))),
             ]),
      ],
      rooms: [ Room(id: "r1", name: "Living", boundary: ["n1", "n2", "n3", "n4"],
                    climate: Some(RoomClimate(temperature: Some(Entity("sensor.living_temp"))))) ],
      objects: [
        Object(id: "lamp1", kind: Lamp(FloorLamp), pos: (4.6, 1.2, 0.0), yaw: 0.0,
               size: (0.3, 0.3, 1.6), entity: Some(Entity("light.living_floor"))),
        Object(id: "sb", kind: Preset("soundbar"), pos: (1.2, 0.6, 0.5), yaw: 0.0,
               size: (1.0, 0.12, 0.08), entity: Some(Entity("media_player.living_sonos")),
               overlay: Some(OverlayPrefs(visibility: WhenActive))),
        Object(id: "mm1", kind: Sensor(Presence), pos: (5.8, 3.9, 2.2), yaw: 225.0,
               size: (0.05, 0.05, 0.05), fov: Some(Fov(h_deg: 120.0, range_m: 6.0)),
               entity: Some(Entity("sensor.ld2450_targets"))),   // pose + FOV reserved for presence (phase 7+) [C]
      ],
      measurements: [],           // reserved for the WiFi map
    ),
  ],
  views: [ View(name: "Home", floor: "eg", target: (3.0, 2.0, 0.0), yaw: 45.0, pitch: 55.0, dist: 12.0) ],
)
```

- `schema` is migrated forward on load. A backup is written before any migration.
- Entity references look like `Entity("domain.object_id")`. A source id is implicit (`default`) in V1.

### 10.2 App config – TOML [U]

The config is edited **in the app only**. The file stays readable and diffable.

- `~/.config/floorlight/config.toml`: role, hub address, HA URL, house path, theme, language, quality, kiosk settings.
- `~/.config/floorlight/credentials.toml`: mode `0600`; the app refuses to start if the permissions are looser. The optional keyring is Secret Service or the macOS Keychain [U].
- Houses: `~/.config/floorlight/houses/*.ron` (path configurable).
- Cache: `~/.cache/floorlight/`.
- Backups: `~/.local/share/floorlight/backups/`.
- Path resolution uses XDG via `etcetera`, with platform-appropriate paths on macOS.

### 10.3 Bundle and backups [U/C]

- **`.floorlight` bundle:** a zip containing a `manifest.toml` (format version, app version), `config.toml`, `houses/`, `themes/`. **Secrets are excluded** unless the user explicitly opts in.
- **Backups:**
  - automatic before every save
  - rotation: last 20 plus one daily for 14 days, with a hard size cap
  - restore from the app
- CLI: `floorlight import <bundle>` for headless setups.

## 11. UI and localisation

- Themes: Blueprint dark and light, auto switching by sun (optional), theme files [U].
- Overlays: media card controls sit directly on the card [P]; room names appear at higher zoom [C].
- Dashboards: a dedicated page (tab or swipe) with a tile grid [U]. Tiles refresh every 5 s [C].
- History: 24 h at 1-minute resolution in RAM, hard cap 4.5 MiB / 256 series (ADR 0038), **nothing written to disk** [U]; backfilled from the HA recorder on start [C].
- Default server metrics: CPU %, load, temperature, RAM, disk per mount, net rx/tx, uptime, services/containers up/down [C].
- i18n: **German and English** via Fluent (`fluent-bundle`), with `.ftl` files embedded. The language follows the system locale and can be overridden [C].
- Kiosk: an on-screen keyboard [C]; idle, dim and night behaviour; touch wakes the screen [U]. First setup at the tablet uses HA username/password, or a bundle imported from a USB stick [C].
- Editor on touch: a limited mode behind a PIN [U].

## 12. Security

- HA credentials exist only on the core host. Credential files are `0600`.
- Hub device tokens are hashed, revocable and scoped by role. Pairing codes are short-lived.
- The ZimaBoard CI runner never runs fork PRs, and the repo stays private until V1 [U].
- `cargo deny` checks licences and advisories in CI [C].
- Lock and garage actions require confirmation (once those kinds land in phase 7+) [C].
- No secrets in the repo. Example configs use placeholders only.

## 13. Quality and testing [U/C]

- Unit tests per crate; property tests (`proptest`) for wall extrusion, openings and room detection.
- Integration tests against the **mock HA server**:
  - auth success and failure
  - subscribe diffs
  - `call_service` success, error and timeout
  - disconnect and resync
  - optimistic revert
- Hub tests with mock clients: pairing, roles, revision conflict.
- **Render snapshots**, headless via lavapipe, compared with a tolerance (`image`, `insta` for metadata).
- A dhat test asserts zero allocations per frame in a steady orbit.
- **MSRV 1.95**, raised deliberately and recorded in the CHANGELOG. CI tests MSRV and stable.
- CI matrix:
  - Linux x86_64 (full)
  - aarch64 (cross-build + tests under QEMU or cross)
  - macOS (on `main` and nightly only, because of the private-repo minute cost)
  - wasm32 (build)
  - ZimaBoard (budgets)
- Hardware feedback loops for look and feel, touch and Pi performance are planned as explicit owner checkpoints.

## 14. Dependencies (verified 2026-11-28) [C]

Policy: only widely used, maintained crates with minimal features; versions pinned in the workspace; `cargo deny` in CI.

| Area | Crates |
|---|---|
| GPU / window / UI | `wgpu` 30, `winit` 0.30, `egui` / `egui-wgpu` / `egui-winit` 0.37, `glam` 0.34 |
| Async / net | `tokio` 1 (current_thread), `tokio-tungstenite` 0.30, `rustls` 0.23 + `rustls-platform-verifier` 0.7, `ureq` 3, `axum` 0.8 (hub) |
| Data | `serde`, `serde_json`, `ron` 0.12, `toml` 1, `postcard` 1 |
| Infra | `tracing`, `thiserror` 2, `anyhow` (bins only), `etcetera` 0.11, `keyring` 4 (feature) |
| Geometry | `earcut` 0.4 (not `earcutr`, which is archived), `i_overlay` 9 (pinned), `spade` 2 if constrained triangulation is needed |
| Sun | `solar-positioning` 0.8 (NREL SPA; pinned, since the API can break in minor versions) |
| i18n | `fluent-bundle` 0.16 |
| Import | `zip` 9 (pinned; frequent majors), `roxmltree` 0.21; later `openusd` 0.9 (MSRV 1.96) |
| Test | `insta`, `proptest`, `criterion`, `dhat`, `image` |
| Packaging | `cargo-deb`, `cargo-dist` (phase 7+) |

## 15. Project and process [U]

- **License:** MIT OR Apache-2.0.
- **Repository:** `TexhFexLabs/floorlight`, private until V1.
- **Language:** everything in the repo (code, comments, commits, docs) is in English; the app UI is in German and English.
- **Commits [P]:** Conventional Commits. Before each commit run `cargo fmt --all`, `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --workspace`.
- **Branching:** a feature branch per work package, a commit per to-do, an automatic push per to-do, and a PR with green CI. The owner merges or approves the merge. `main` always builds.
- **Releases:** SemVer tags `vX.Y.Z` (0.x until V1), `CHANGELOG.md` following Keep a Changelog.
- **Community files:** `CONTRIBUTING.md`, Contributor Covenant 2.1, `SECURITY.md`, issue templates (bug, feature, hardware report with measurements), PR template.
- **Owner checkpoints:**
  - optics, from screenshots
  - interaction on the Mac and ZimaBoard
  - touch, once hardware exists
  - Pi performance, once hardware exists
  - RoomPlan scans

## 16. Appendix: HydroNode HA contract (from the public integration README, 2026-11)

To be verified against fixtures captured from the owner's HA (owner checkpoint in phase 4).

- **Devices:** one HA device per station. Entity names follow the pattern "<Station> <Title>".
- **Entities:**
  - Numeric sensors: one per (sensor, type, channel), with `device_class` / `unit_of_measurement` where known.
  - `{station}_incidents_open`: count; attribute `incidents` holds a list of `sensor_name, channel, category, severity, lifecycle, since, last_seen, action_required`. Severity is one of `none | info | warning | high | critical`.
  - `{station}_incident`: binary sensor (`problem`), on while any incident is open.
  - `{station}_{sensor}_analysis`: severity, plus attributes `summary, findings, recommendations, generated_at, source, should_alert, environment_score`.
  - `{station}_{sensor}_air_quality_index`: 0–100, with attributes `band, limiting_pollutant`.
  - Entities become unavailable when the sensor is inactive or the value is older than 2 h.
- **Events:**
  - `hydronode_incident`: `incidentId, sensorId, stationId, severity, lifecycle, transition{…}, …`
  - `hydronode_analysis`: `analysisId, stationId, severity, summary, findings, recommendations, airQuality{value, band, limitingPollutant}, environmentScore, …`

## 17. Open risks

| Risk | Mitigation |
|---|---|
| No Pi or touch hardware: budgets and gestures unproven | Pi limits enforced everywhere; ZimaBoard numbers; claims marked "unverified"; owner checkpoint once hardware exists |
| wgpu/egui release cadence (wgpu majors every 3–4 months; winit 0.31 coming) | pin versions; upgrade deliberately per release |
| Web over plain HTTP gets no WebGPU | WebGL2 fallback; documented HTTPS path |
| egui on mobile web (text input, IME, feel) | on-screen keyboard reused; early owner test on a phone in phase 3 |
| HA registry commands may need admin | manual entity list fallback |
| V1 size grew (hub + web) | strict phase order; vertical slice first; budget gates |
