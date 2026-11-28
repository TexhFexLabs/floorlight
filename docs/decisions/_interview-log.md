# Interview log (working file, becomes ADRs after approval)

Legend: **[U]** = decided by user · **[C]** = decided by Claude (user may object) · **[P]** = pre-decided in project brief

## Pre-decided (brief §3)
- [P] Rust stable, native binary, no webview
- [P] Own renderer on wgpu, winit, egui (egui-wgpu/egui-winit) in same window
- [P] Own floor-plan editor; import RoomPlan + Sweet Home 3D as add-on
- [P] HA WebSocket API, subscribe_entities, call_service, local cache, optimistic UI
- [P] Render on demand
- [P] Lamp glow as cheap effect; sun = one directional light + shadow map
- [P] V1 = phases 1–4 incl. server dashboards → superseded in round 13: V1 = phases 1–6 incl. hub + web; old "Phase 5+" = new "Phase 7+"
- [P] Linux x86_64 + aarch64, desktop + kiosk, Pi 5 target / Pi 4 minimum
- [P] RAM target < 500 MB, hard < 2 GB, aim 100–150 MB

## Round 1 – Hardware & display
- [U] Input: touch first, mouse/keyboard fully equivalent
- [U] Displays: landscape + portrait, 800×480 up to 2560×1440; reference 1920×1080
- [U] Kiosk: cage (Wayland kiosk compositor) + systemd unit
- [U] Test hardware available: Linux PC x86_64 only (no Pi, no touch display) → follow-up
- [C] Multiple screens = multiple instances (one window each, own config). Reason: simplest, no multi-window code.
- [C] (superseded round 2) macOS = unofficial dev platform (wgpu/winit run on Metal); only Linux officially supported.
- [C] Repo name proposal: `floorlight` (repo TexhFexLabs/floorlight already exists, private, empty)

## Round 2 – Home Assistant + hardware follow-up
- [U] Test hardware: ZimaBoard (Intel N-series, 4 cores, 8 GB) + Linux PC; no Pi, no touch for now
- [U] macOS must work as a runnable app for testing → [C] macOS = supported dev/test platform (CI build + tests), kiosk Linux only; packaging see round 11 (unsigned .app)
- [C] Pi 4/5 status = "target, unverified" until real hardware measurement; Pi GPU limits enforced on all platforms (see crate research)
- [U] Auth: both long-lived token AND login (OAuth) → [C] token in phase 1; native login form via HA `/auth/login_flow` (user/pass + MFA, no browser) + refresh token later in V1
- [U] TLS: ws:// + wss:// via rustls, system roots + optional custom CA file
- [U] HA areas/floors: ignore; house file owns rooms/floors, entities assigned manually
- [C] Disconnect: exp. backoff 1 s→30 s + jitter, banner, last states greyed out, controls disabled, no command queue, full resync after reconnect
- [C] Single HA instance in V1; entity refs carry a source id for later multi-instance

## Round 3 – Device types & interaction
- [U] V1 device scope (user's own answer):
  - lights incl. different lamp types
  - sensors: temperature, CO₂, humidity, generic numeric
  - weather station with overlay, user picks shown values
  - media: Apple TV, TVs, Sonos ("if it works cleanly")
  - door/window contacts
  - plus pre-set: switch, binary_sensor
- [C] cover, climate, fan, lock, scene/script/button not selected → Phase 5+ (user may object)
- [U] Tap = toggle, long press (~400 ms) / right click = detail panel; movement threshold prevents toggles while orbiting
- [U] Detail panel = side panel (landscape) / bottom sheet (portrait)
- [U] Door/window contacts: swing animation in V1 → editor needs hinge side + opening direction per door/window
- [C] Lamp kinds: ceiling/pendant (down cone + floor decal), floor/table (sphere glow), spot (narrow cone), LED strip (line glow along polyline), generic
- [C] Light color = real rgb/color_temp, brightness drives glow + decal; panel controls only per `supported_color_modes`
- [C] Unknown on/off entities → generic block with toggle; others display-only
- [C] Confirm before lock/garage actions (relevant once those types land)

## Round 4 – Media, weather, house model (1)
- [U] Media: standard controls (title, artwork, play/pause, next/prev, volume, source) + Sonos groups (join/unjoin) + Apple TV remote (d-pad/menu/home via `remote.send_command`)
- [U] Weather station: current values only, from chosen sources; optimized for HydroNode stations
- [C] Station widget binds to an HA *device* (all its sensor entities, user picks subset) or a manual entity list
- [C] HydroNode profile for the station widget, via HA only (no direct HydroNode API in V1):
  - open-incident count/severity badge (`{station}_incidents_open`, `{station}_incident`)
  - AQI band colour
  - analysis summary in the detail panel
  - live `hydronode_incident` / `hydronode_analysis` events
- [C] Implemented as a widget profile, so other station types can add profiles the same way
- [C] Risk: device/entity registry WS commands may need admin rights → fallback to manual entity list
- [U] Editor: draw walls (polyline, thickness, clean joins); double tap inside closed region → room
- [U] Roof: none; invisible per-floor ceiling slab = shadow caster only (sun enters only through windows)
- [C] Albumcover 256×256, LRU max 16 (~4 MB)
- [C] Units: stored in metres, displayed metric/imperial
- [C] Multiple floors in V1, per-floor elevation + ceiling height

## Round 5 – House model (2) & import
- [U] Import V1: Sweet Home 3D (.sh3: walls, doors, windows, rooms, furniture as boxes); RoomPlan (USDZ + JSON) in Phase 5 after spike
- [U] User has LiDAR iPhone/iPad → provides real RoomPlan test scans
- [U] Editor: full on desktop/mac (mouse); touch/kiosk limited to move objects + assign entities, PIN-protected
- [U] Formats: house file = RON, app config = TOML
- [C] Grid 10 cm (adjustable); snap to endpoints/walls/15° angles, right angles preferred; live length labels + numeric entry
- [C] Default wall thickness 24 cm exterior / 11.5 cm interior, per wall editable
- [C] Object library: primitives (box, cylinder) + multi-box presets (sofa, bed, table, kitchen, cabinet, TV, speaker, soundbar); rotate/scale/move 1 cm; lamps & sensors as own object kinds

## Round 6 – Rendering (Claude's calls, before questions)
- [C] Edges: precomputed feature-edge line meshes (crisp, cheap), no full-screen post-process edge detection (too costly on Pi)
- [C] AA: MSAA 4× (V3D is tile-based, so 4× is nearly free in tile memory); quality presets Low/Medium/High + Auto (MSAA on/off, shadow map 1024/2048, render scale 0.75–1.0)
- [C] Shadows: 1 directional sun light, 2048² map, 3×3 PCF; re-rendered only when sun moves > 0.25° or geometry changes, otherwise cached
- [C] Sun position: HA `get_config` lat/lon/elevation/time zone; house file stores north angle
- [C] Lamp glow: billboard glow + floor decal + optional cone, additive blend, no per-lamp dynamic light
- [U] Themes: Blueprint dark + light, optional auto switch at sunrise/sunset, manual override; palettes in theme files (custom themes possible)
- [U] Walls: cutaway – camera-facing walls lowered to ~30 cm plinth (short animation), toggle all-high / all-low
- [U] Floors: active floor (above hidden, below dimmed silhouette) + exploded stacked view
- [U] Sun: live only, no time scrubber → shadow map updates only every few minutes (cheap)

## Round 8 – Server dashboards
- [U] Data source V1: HA entities only (System Monitor, Proxmox, Unraid, … integrations); Prometheus/Glances/Uptime Kuma → later via `sources` trait
- [U] Layout: own dashboard page (tile grid, tab/swipe) + mini overlay on a server object placed in 3D (CPU/RAM bars, status; tap → page)
- [U] History: 24 h ring buffer in RAM, 1-min resolution, hard cap (~3 MB / 256 series), nothing written to disk
- [C] Backfill on startup from HA recorder via WS `history/history_during_period` (bounded) → restart is not empty
- [C] Default metrics: CPU %, load, temp, RAM, disk per mount, net rx/tx, uptime, services/containers up/down
- [C] Live tiles 5 s, history downsampled to 1 min; warn/crit thresholds per tile, warning marker on 3D server object
- [C] Charts drawn with egui painter (no chart crate)
- [C] HTTP (login flow, album art via HA proxy): `ureq` on a blocking worker, not reqwest (fewer deps)

## Round 9 – Performance & tests
- [U] Budgets: "looser" than first proposal → concrete looser table pending confirmation (round 10)
- [U] Measurement: locally in Docker (Linux, lavapipe, no GPU) + natively on MacBook Pro M4 Pro (Metal) + CI on ZimaBoard self-hosted runner
- [C] ZimaBoard runner only for pushes to main + manual dispatch, never fork PRs (security)
- [U] MSRV 1.95 (egui floor), raised deliberately with CHANGELOG entry; CI tests MSRV + stable
- [C] Mock HA WS server crate (auth, subscribe_entities, call_service, scripted faults)
- [C] Headless render snapshots via lavapipe with tolerance; property tests for wall geometry

## Round 10 – Budgets, config, security, extensibility, i18n
- [U] Budgets: looser table accepted "for now"; loosen further only if important features prove impossible (documented + user asked)
  - tap/HA → visible: next frame, ≤ 33 ms Pi 5 / ≤ 50 ms Pi 4 / ≤ 20 ms ZimaBoard
  - orbit p95: ≤ 33 ms Pi 5 (aim 60 FPS) / ≤ 33 ms @720p Pi 4 / ≤ 16.7 ms @1080p ZimaBoard
  - idle CPU < 2 % of one core, 0 frames
  - RAM ≤ 250 MB normal, ≤ 500 MB max (hard 2 GB)
  - start → first frame ≤ 3 s Pi 5 / ≤ 6 s Pi 4 / ≤ 2 s ZimaBoard
  - binary ≤ 40 MB
- [U] Secrets: `credentials.toml` 0600 (refuse to start if looser) + optional system keyring (Secret Service / macOS Keychain) on desktop
- [U] Config: in-app only (no hand-edit workflow, no live reload); export/import; clean local backups
- [C] Export/import = `.floorlight` bundle (zip: manifest+version, config.toml, houses/*.ron, themes); secrets excluded unless explicitly ticked
- [C] Backups: automatic before every save, rotating (last 20 + 1 daily for 14 days), hard size cap; restore in app
- [C] Files stay TOML/RON (readable, diffable) even though UI is the editing path
- [C] Kiosk first setup: built-in on-screen keyboard (egui) + HA login with user/password (short) + bundle import from USB/file; CLI `floorlight import <bundle>` for headless
- [U] Extensibility: compile-time only – traits + registries + Cargo features (user first chose declarative, then revised to this; no declarative type files)
- [C] Extension points: `DeviceKind` (3D representation + interaction + panel), `OverlayWidget`, `DataSource`, `Importer`, `WidgetProfile` (e.g. HydroNode); built-ins use the same traits; optional parts behind features
- [C] i18n: German + English via Fluent (`fluent-bundle`), .ftl embedded, system locale + override
- [C] Paths (XDG via etcetera): config `~/.config/floorlight/`, houses `~/.config/floorlight/houses/` (path configurable), cache `~/.cache/floorlight/`, backups `~/.local/share/floorlight/backups/`

## Round 11 – Distribution & later features
- [U] Distribution (Phase 5+): .deb + tarballs amd64/arm64 via GitHub Releases (cargo-deb/cargo-dist, incl. kiosk systemd unit) + macOS .app (unsigned) via Homebrew tap. V1: cargo build + kiosk guide (cage + systemd)
- [U] WiFi map: measurement first (RSSI points placed in plan, interpolated), simulation optional later
- [U] Multi-user: no; one device = one HA user; editor PIN; settings stored so profiles stay possible
- [C] Architecture hooks for later:
  - sensor objects carry pose (position + yaw) + FOV in house model (LD2450 x/y targets → house coords; FP2 zones → rooms)
  - dynamic marker layer separate from static geometry (moving persons never rebuild meshes)
  - per-floor scalar field overlay (bounded texture, e.g. 512²) shared by V1 heatmap and later WiFi map
  - measurement points as own layer in house file

## Round 12 – Project & Git
- [U] License: MIT OR Apache-2.0
- [U] Repo stays private until V1 → note: GitHub Actions minute quota on private repos (macOS runners count 10×) → macOS CI only on main/nightly; Linux heavy jobs on ZimaBoard self-hosted runner
- [U] Git: feature branch per work package, commit per to-do, auto-push branch per to-do, PR with green CI, merge by user or after user approval
- [U] Everything in repo English (code, comments, commits, docs); app UI DE/EN
- [C] CONTRIBUTING, Contributor Covenant 2.1, issue templates (bug/feature/hardware report), PR template, SECURITY.md, SemVer 0.x until V1, Keep a Changelog
- [U] NEW WISH: hub/client architecture – one device runs backend ("hub"), others connect; roles: hub only / hub + native app / hub + app + web frontend; macOS app either standalone (hub + app) or client of a remote hub; web app usable from all devices in network (and internet); performance while swiping > efficiency; "later add-on, switchable" → approaches pending (round 13)

## Round 13 – Hub architecture (follow-up to the new wish in round 12)
- [U] Approach A: embedded core, hub as a role of the single binary (standalone / hub / hub+app / client); only the core host holds HA credentials; clients pair
- [U] Timing: **Hub + web app in V1** (Claude recommended after V1; owner chose V1) → phases renumbered: 1 foundation · 2 switching+editor · 3 hub+web · 4 overlays+dashboards · 5 light+sun · 6 V1 completion · 7+ extras
- [U] Web frontend: Rust → WASM, same wgpu renderer + egui (WebGPU, WebGL2 fallback)
- [U] Internet: via VPN/reverse proxy only; hub has its own auth + optional TLS
- [C] Protocol postcard over WS, version handshake; pairing code 6 digits / 5 min; device tokens hashed; roles viewer/controller/admin
- [C] WebGPU + PWA need a secure context → plain-HTTP web falls back to WebGL2; HTTPS via reverse proxy/Tailscale documented

## Builder-check follow-ups (all Claude's calls)
- [C] Zero-allocation rule covers the 3D render path, core and replica; egui may allocate per frame but steady-state heap must not grow (soak test)
- [C] Redraw policy under live HA traffic:
  - an entity change redraws only if it is bound to something visible (current floor, visible overlay, open panel or dashboard page)
  - all changes arriving before a frame are coalesced into that frame
  - continuously changing numeric values (power, signal) refresh their display at most 1×/s
  - state flips (on/off, open/closed, playing) are never throttled
  - idle benchmark runs with realistic recorded noise traffic
- [C] Headless hub bootstrap:
  - first start prints a one-time **admin** pairing code to log/CLI (`floorlight hub pair --role admin` for more)
  - the hub generates a self-signed cert; native clients pin it at pairing (pairing code confirms the fingerprint), so native ↔ hub is always encrypted
  - HA credentials can be entered from a native client, a localhost browser, or a browser over HTTPS; a plain-HTTP browser cannot submit credentials (hint shown)
  - bundle import also works
- [C] Editor rights: house edits need the `admin` role; the touch-editor PIN is an extra local lock on top → wall kiosk that should edit = admin device + PIN
- [C] HydroNode contract documented in SPEC appendix from the public integration README; fixtures captured from the owner's real HA (owner checkpoint)

## Round 7 – Camera & overlays (Claude's calls, before questions)
- [C] Gestures: 1 finger / LMB drag = orbit · 2 fingers / RMB-MMB drag = pan · pinch / wheel = zoom · tilt clamped 20°–89°, zoom clamped to house bounds
- [C] Inertia with exponential damping (~300 ms), counts as running animation for render-on-demand
- [C] Double tap on room floor = animated focus on room; double tap outside = back to floor view
- [C] Saved views: home view per floor + named views in house file
- [C] Overlays (brief §2): media card with play/pause + volume directly on the card
- [C] Overlays anchored to object/room centroid, constant screen size, distance fade, priority-based collision hiding (lower priority hides)
- [C] Room names as small labels at higher zoom
- [C] Exploded view: walls forced low, only "important" overlays
- [U] Marker density: global None/Important/All + per device (always / only when active / never)
- [U] Heatmap (temp/humidity/CO₂ per room floor tint + legend), toggleable, in V1
- [U] Kiosk idle: 2 min → home view, 5 min → dim, night window → screen off, touch wakes; backlight via sysfs where present, else software dim

## Crate research (2026-11-28, crates.io)
- wgpu 30.0.2 · winit 0.30.13 · egui/egui-wgpu/egui-winit 0.37.0 (pins wgpu ^30, winit ^0.30.13) · glam 0.34
- tokio 1.54 · tokio-tungstenite 0.30 · rustls 0.23 + rustls-platform-verifier 0.7 · ureq 3.5 vs reqwest 0.13
- serde 1 · serde_json 1 · ron 0.12 · toml 1.2 (spec 1.1)
- tracing 0.1 · thiserror 2 · anyhow 1 · etcetera 0.11 (preferred over directories 6, low activity) · keyring 4.2 (headless caveat)
- Geometry: earcut 0.4 (georust; earcutr archived!) · i_overlay 9 (pure Rust booleans, pin) · spade 2 (CDT)
- Sun: solar-positioning 0.8 (NREL SPA, active; spa/sun dormant)
- Import: zip 9 · roxmltree 0.21 (SH3D Home.xml) · openusd 0.9 (pure-Rust USDZ, MSRV 1.96, untested on RoomPlan) · RoomPlan CapturedRoom JSON + serde = lower risk
- Test: insta 1.49 · criterion 0.8 · image 0.25 · dhat 0.3 (dormant but works)
- Pkg: cargo-deb 3.8 · cargo-dist 0.34 · cross (git only)
- MSRV floor: egui 1.95 (openusd 1.96)
- Pi gotchas: never `Limits::default()` (V3D: 15 inter-stage vars, 2048/4096 max texture); u16 indices unless FULL_DRAW_INDEX_UINT32; manual adapter pick with GL fallback; GLES safer on Pi 4, Vulkan fine on Pi 5
- Kiosk: winit has no KMS backend → cage confirmed
- HA `subscribe_entities` still documented: events `a`/`c`(+/-)/`r`, fields s/a/c/lc/lu

## Consistency pass (after ADR drafting)
- [C] Shadow-map update threshold 1° (~4 min) instead of 0.25°, to match "only every few minutes"
- [C] ZimaBoard runner also on PRs from in-repo branches (repo private, no forks); never fork PRs
- [C] Standalone = hub+app with listener off; `+web` is a hub option
- [C] Supersede rule: a changed decision gets a new ADR that supersedes the old one
