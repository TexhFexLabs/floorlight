# Architecture Decision Records

Decisions for floorlight, derived from [`../SPEC.md`](../SPEC.md) and the maintainer's interview notes (not published). See [0001](0001-record-architecture-decisions.md) for how ADRs work here.

Markers: **[U]** Owner · **[C]** Claude (lead dev, open to objection) · **[P]** Project brief.

| # | Title | Decided by | Status |
|---|---|---|---|
| 0001 | [Record architecture decisions](0001-record-architecture-decisions.md) | Claude (lead dev, open to objection) | Proposed (pending owner approval) |
| 0002 | [Language, platforms and hardware targets](0002-language-platforms-and-hardware-targets.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0003 | [Renderer: wgpu, winit and egui](0003-renderer-wgpu-winit-egui.md) | Mixed: Project brief, Claude (see bullets) | Proposed (pending owner approval) |
| 0004 | [Hub/client architecture: one binary, several roles](0004-hub-client-architecture-single-binary-roles.md) | Owner (approach, V1 timing); Claude (role details) | Proposed (pending owner approval) |
| 0005 | [Web client in Rust/WASM](0005-web-client-rust-wasm.md) | Owner (WASM client, same renderer and UI); Claude (fallback, web rules, performance target) | Proposed (pending owner approval) |
| 0006 | [Sans-io core, client replica and threading](0006-sans-io-core-replica-and-threading.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0007 | [Home Assistant WebSocket and optimistic UI](0007-home-assistant-websocket-and-optimistic-ui.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0008 | [Home Assistant authentication](0008-home-assistant-authentication.md) | Owner (support both methods); Claude (method and phasing) | Proposed (pending owner approval) |
| 0009 | [Connectivity, TLS and remote access](0009-connectivity-tls-and-remote-access.md) | Owner (HA transport, internet via VPN/proxy, hub auth + optional TLS); Claude (native cert pinning, plain-HTTP rules) | Proposed (pending owner approval) |
| 0010 | [Behaviour on connection loss](0010-connection-loss-behaviour.md) | Claude (lead dev, open to objection) | Proposed (pending owner approval) |
| 0011 | [Device scope for V1](0011-device-scope-v1.md) | Owner (scope); Claude (representation details, deferrals) | Proposed (pending owner approval) |
| 0012 | [Interaction model and detail panel](0012-interaction-model-and-detail-panel.md) | Owner (gestures, panel layout); Claude (panel contents) | Proposed (pending owner approval) |
| 0013 | [House model: wall graph, floors, no roof](0013-house-model-wall-graph-floors-no-roof.md) | Mixed: Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0014 | [File formats: RON for houses, TOML for config](0014-file-formats-ron-house-toml-config.md) | Owner (formats); Claude (layout, paths, versioning) | Proposed (pending owner approval) |
| 0015 | [Editor scope: desktop vs touch](0015-editor-scope-desktop-vs-touch.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0016 | [Importers: Sweet Home 3D in V1, RoomPlan later](0016-importers-sweet-home-3d-v1-roomplan-later.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0017 | [Visual style and themes](0017-visual-style-and-themes.md) | Owner (themes); style direction from SPEC §1 (no marker) | Proposed (pending owner approval) |
| 0018 | [Wall cutaway and floor views](0018-wall-cutaway-and-floor-views.md) | Owner (cutaway, floor modes, exploded view); Claude (exploded-view details) | Proposed (pending owner approval) |
| 0019 | [Lighting: lamp glow and sun shadows](0019-lighting-glow-and-sun-shadows.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0020 | [Camera and gestures](0020-camera-and-gestures.md) | Claude (lead dev, open to objection); touch/mouse equivalence by Owner | Proposed (pending owner approval) |
| 0021 | [Overlays, markers and heatmap](0021-overlays-markers-and-heatmap.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0022 | [Media, weather station and HydroNode](0022-media-weather-station-and-hydronode.md) | Owner (feature scope); Claude (binding, profile mechanism, caching) | Proposed (pending owner approval) |
| 0023 | [Server dashboards and history](0023-server-dashboards-and-history.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0024 | [Performance budgets and measurement](0024-performance-budgets-and-measurement.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0025 | [Testing strategy, CI and MSRV](0025-testing-strategy-ci-and-msrv.md) | Mixed: Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0026 | [Configuration, backups and secrets](0026-configuration-backups-and-secrets.md) | Owner (in-app config, secrets storage); Claude (bundle, backup policy) | Proposed (pending owner approval) |
| 0027 | [Extensibility: compile-time only](0027-extensibility-compile-time-only.md) | Owner (compile-time only); Claude (extension points) | Proposed (pending owner approval) |
| 0028 | [Localisation with Fluent](0028-localisation-fluent.md) | Owner (languages); Claude (mechanism) | Proposed (pending owner approval) |
| 0029 | [Kiosk mode](0029-kiosk-mode.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0030 | [Distribution](0030-distribution.md) | Owner | Proposed (pending owner approval) |
| 0031 | [Dependency policy and crate selection](0031-dependency-policy-and-crate-selection.md) | Claude (lead dev, open to objection) | Proposed (pending owner approval) |
| 0032 | [Git workflow, releases and community](0032-git-workflow-releases-and-community.md) | Mixed: Project brief, Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0033 | [Hub protocol, pairing and roles](0033-hub-protocol-pairing-and-roles.md) | Owner (hub has its own auth); Claude (protocol, pairing, roles, bootstrap, editing rights) | Proposed (pending owner approval) |
| 0034 | [Future-proofing: presence, WiFi map, multiple instances](0034-future-proofing-presence-wifi-multi-instance.md) | Mixed: Owner, Claude (see bullets) | Proposed (pending owner approval) |
| 0035 | [Texture limit: 2048 for content, 4096 for window-sized targets](0035-texture-limit-for-window-sized-targets.md) | Claude | Accepted under delegation; supersedes the texture clause of 0003 |
| 0036 | [Scope of the per-frame allocation rule](0036-allocation-rule-scope.md) | Claude | Accepted under delegation; refines SPEC §8.3 |
| 0037 | [Certificate pinning at pairing](0037-certificate-pinning-at-pairing.md) | Owner (option A); Claude (mechanism) | Accepted; supersedes the pinning sentence of 0009 and 0033 |
| 0038 | [History cap](0038-history-cap.md) | Owner (option A); Claude (numbers) | Accepted; supersedes the ~3 MB cap of 0023 and SPEC §11 |
| 0039 | [System keyring scope](0039-system-keyring-scope.md) | Owner (option a); Claude (mechanism) | Accepted; supersedes the keyring clauses of SPEC §10 and §14 |
| 0040 | [UI design system on egui](0040-ui-design-system-on-egui.md) | Owner (technology, icons, motion, test policy); Claude (mechanisms) | Accepted; refines 0003 and 0025 for phase 8; addendum 1: legacy windows exempt |
| 0041 | [Themes v2](0041-themes-v2.md) | Owner (theme set, defaults); Claude (format, derivation, migration) | Accepted; supersedes the theme bullet of 0017 |
| 0042 | [Scene cache and backdrop blur](0042-scene-cache-and-backdrop-blur.md) | Owner (blur at High only); Claude (mechanism, budget) | Accepted; extends 0003 and 0024 |
| 0043 | [Notifications (alerts)](0043-alerts.md) | Owner (own rules, scope); Claude (model, protocol) | Accepted |
| 0044 | [Floor views v2: lifted floors, faded hidden markers, earlier cutaway, wall end caps](0044-floor-views-v2.md) | Owner (lift, fade, angle); Claude (numbers, mechanism) | Accepted; supersedes parts of 0018 |
| 0045 | [Quality level Ultra](0045-quality-ultra.md) | Owner (Ultra contents); Claude (numbers, budget) | Accepted; extends SPEC §8 and 0024 |
| 0046 | [Object shape kit and catalogue](0046-object-shape-kit.md) | Owner (shapes in code, style, catalogue, neutral names); Claude (mechanism, schema) | Accepted; extends 0013 |
| 0047 | [Media bar and quick access bar](0047-media-bar-and-quick-access.md) | Owner (pills, seconds tick, quick list scope); Claude (rules, storage) | Accepted; extends 0022 and 0033 |
| 0048 | [Home Assistant add-on with ingress](0048-home-assistant-add-on.md) | Owner (add-on in 1.0, roles, settings, repo); Claude (mechanism, trust) | Accepted; extends 0030 and 0033 |
| 0049 | [Auto quality on low-power iGPUs](0049-auto-quality-on-low-power-igpus.md) | Owner (no loss on good systems, 1024² shadows on weak iGPUs); Claude (measurements, detection) | Accepted; supersedes the shadow line of 0019 for low-power iGPUs |
| 0050 | [`ui-anim` budget on low-power iGPUs](0050-ui-anim-budget-on-low-power-igpus.md) | Owner (option A: no dropped frame at 60 Hz on weak iGPUs); Claude (mechanism) | Accepted; supersedes the `ui-anim` line of 0042 for low-power iGPUs |
| 0051 | [Outdoor areas (terrace)](0051-outdoor-areas.md) | Owner (option A: a room marked outdoors); Claude (O1–O6, mechanism) | Accepted; extends 0013 and 0041, protocol 3 |
| 0052 | [Room lighting: face light, lamp light, contact shadows](0052-room-lighting.md) | Owner (face light, room-bound lamp light, contact shadows at High); Claude (L1–L3 mechanism, numbers, tiers) | Accepted; supersedes the lamp-light line of 0019 and the SSAO line of 0045 |
| 0053 | [Demo site showcase: idle turn, tour, link preview](0053-demo-site-showcase.md) | Owner (idle turn, tour video, preview, title); Claude (mechanism, timings) | Accepted; extends 0005 and 0024 for the demo site only |
| 0054 | [Device profiles on the hub](0054-device-profiles.md) | Owner (profiles, layers, rights, locks, one device per browser); Claude (storage, sync, migration) | Accepted; extends 0033 and 0048; supersedes the hub-wide theme storage of 0041 |
| 0055 | [Protocol 4: device profile messages](0055-protocol-4.md) | Owner (device profiles, rights); Claude (wire format) | Accepted; extends 0033, protocol 4 |
| 0056 | [Themes v3: Neon, Fjord, Sand, and the theme per device](0056-themes-v3.md) | Owner (theme set, glow at Ultra (addendum 2), theme per device); Claude (values, wire format, fallback order) | Accepted; supersedes the theme-set line of 0041; extends 0054 and 0055 |
| 0057 | [App icon and brand assets](0057-app-icon.md) | Owner (artwork V2 +7); Claude (small master, platform variants, generator) | Accepted |
| 0058 | [Protocol 5: TTS voices and the test announcement's answer](0058-protocol-5-tts-voices.md) | Owner (engine, then language by name; common first; search); Claude (wire format, matching rule) | Accepted; extends 0055, protocol 5 |
| 0059 | [No contact shadows under Auto on low-power Intel iGPUs](0059-no-contact-shadows-on-low-power-igpus.md) | Owner (fix and release 1.2.3); Claude (mechanism, numbers) | Accepted; supersedes the contact-shadow line of 0052 for Auto on 0049's adapters |
| 0060 | [Design system v2: a clean, Vercel-like web-app style](0060-design-system-v2.md) | Owner (style, rebuild every page); Claude (tokens, components, shell) | Accepted; supersedes the look of 0040, the default themes of 0041/0056 and the blur of 0042 |
| 0061 | [Navigation history, modal dialogs and the page scaffold](0061-navigation-modals-page-scaffold.md) | Owner (web-app behaviour, phone fixes, media pill hidden); Claude (mechanism) | Accepted; extends 0060 |
| 0063 | [Wall outlines from the footprint union, cutaway per wall chain, house validator](0063-wall-outlines-cutaway-chains-validator.md) | Owner (E4 A, E5 A: clean outlines, cutaway per chain, calm interior walls, validator); Claude (mechanism, numbers) | Accepted; supersedes the edge bullet of 0013 for walls and floors and the per-wall cutaway of 0018/0044 |
| 0064 | [Lines, x-ray pass, lamp symbols and the lamp look](0064-lines-and-lamp-look.md) | Owner (E4 A, E6 A: CSS-pixel AA lines, x-ray pass, footprints, lamp outlines, plan symbol, ceiling look, spot minimum size); Claude (mechanism, numbers) | Accepted; supersedes preview 5b's "no edge lines" for lamps only and the Ultra-only AA edges of 0045 |
| 0065 | [Quality tier Mobile, faster Auto, and the web phone budget](0065-mobile-quality-tier-and-phone-budget.md) | Owner (E7 A: Mobile tier, phone budget 33 ms); Claude (tier, detection, steps, web profile) | Accepted; supersedes the web line of 0024, Auto's start in 0049, the Low floor of the step-down and the web `opt-level "z"` |
| 0067 | [Feature package 1.3 and house schema 2](0067-feature-package-and-house-schema-2.md) | Owner (E10, E12: feature scope); Claude (data model, schema, mechanism) | Accepted; extends 0011, 0013, 0021, 0029, 0034, 0046, 0053 |
| 0068 | [Protocol 6: camera snapshots and the asset store](0068-protocol-6.md) | Owner (E10, E12); Claude (wire format, limits) | Accepted; extends 0055 and 0058, protocol 6 |
| 0071 | [iOS app: Swift host, Rust renderer, C ABI](0071-ios-app-architecture.md) | Owner (thin Swift host, egui UI everywhere, phased); Claude (crate layout, FFI, lifecycle, input, build) | Accepted; extends 0033, 0037, 0040 |
| 0072 | [Native remote access through Home Assistant's ingress](0072-remote-access-through-ha-ingress.md) | Owner (remote access through HA login and ingress); Claude (protocol steps, tokens, fallback order) | Accepted; extends 0008 and 0048 |
| 0073 | [Deep link contract](0073-deep-link-contract.md) | Owner (iOS app, quick access from notifications); Claude (parameters, parser, resolution rules) | Accepted; extends 0047 |
| 0074 | [RoomPlan import](0074-roomplan-import.md) | Owner (RoomPlan capture in the iOS app); Claude (format, mapping, tolerances) | Accepted; extends 0016 and 0027; supersedes the RoomPlan bullets of 0016 |
| 0075 | [Cutaway: facades by the side they face, inside walls by the floor they hide](0075-cutaway-by-hidden-floor.md) | Owner (walls must follow the view); Claude (cause, rule, numbers) | Accepted; supersedes the mixed chains and the inside-wall rule of 0063 |
| 0076 | [Auto quality climbs back up, ignores the warm-up and hitches](0076-auto-quality-climbs.md) | Owner (Auto must use the headroom); Claude (mechanism, numbers) | Accepted; supersedes "never back up" of 0065 and P5.3.2 |
| 0077 | [The neon plan look: an edge halo at every level, dark bodies, brighter pools](0077-neon-plan-look.md) | Owner (a neon 3D floor plan, also in the default black theme and on phones); Claude (technique, numbers, which themes glow) | Proposed; supersedes the Ultra-only glow of 0056 addendum 2 for the halo; Mono Dark of 0060 gets a glow |
| 0078 | [Lightweight Svelte 5 + Three.js (WebGL2) web client served by the Rust hub](0078-svelte-webgl2-web-client.md) | Owner (lightweight web client, Svelte 5 + Three.js, Design System v3, v2.0.0); Antigravity (hub `/ws/web` + `/api/web/geometry` architecture) | Accepted; supersedes 0005 and the web-stack clause of 0040/0060 for the browser client |
