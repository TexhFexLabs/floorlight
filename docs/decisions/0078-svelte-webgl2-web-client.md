# 0078. Lightweight Svelte 5 + Three.js (WebGL2) web client served by the Rust hub

- Status: Accepted (owner decision, 2026-12-26)
- Date: 2026-12-26
- Decided by: Owner (replace WASM/egui browser client with lightweight HTML/CSS/TS + Three.js web client targeting HA Companion app, desktop/mobile browsers and browser kiosks; release as 2.0.0); Antigravity (hub `/ws/web` JSON + geometry API, Svelte 5 + Three.js WebGL2 architecture, Design System v3)
- Supersedes: [ADR 0005](0005-web-client-rust-wasm.md) (Web client in Rust/WASM) and the browser/HTML-UI anti-goal clauses of [ADR 0040](0040-ui-design-system-on-egui.md) and [ADR 0060](0060-design-system-v2.md) for the web client. Native Rust clients (`floorlight-app`, `floorlight-mobile`) remain intact on `/ws` (postcard, `PROTOCOL_VERSION = 6`).

## Context

Live measurements against the owner's Home Assistant add-on (`floorlight 1.3.0-rc.3`) revealed structural bottlenecks in shipping a 10.1 MiB Rust/WASM (`egui` + `wgpu` + `naga` + 6 embedded TTF fonts) bundle as the HA ingress panel:

1. **HA Ingress proxy strips `Content-Encoding: gzip` on `application/wasm`**: Home Assistant's Python `aiohttp` ingress proxy streams `10.11 MB` uncompressed (`Transfer-Encoding: chunked`), taking 3.7–54.9 s over Tailscale while `index.html` shows a blank black screen.
2. **WKWebView caching & Service Worker limits**: In the Home Assistant Companion app on macOS and iOS (`WKWebView`), Service Workers do not register for non-App-Bound ingress origins and large chunked WASM responses frequently miss cache.
3. **WebGL2 `Quality::Low` lock & broken browser `AutoQuality`**: Over plain HTTP or in `WKWebView` without WebGPU, `wgpu` falls back to WebGL2 (`Backend::Gl`), which `auto_level` maps unconditionally to `Quality::Low`. Combined with browser `FrameClock` measuring inter-event intervals rather than GPU frame time and persisting `auto_step` in `localStorage`, Mac and iPhone clients stayed permanently stuck on `Low`.
4. **Immediate-mode canvas UI overhead**: Every `CursorMoved` event triggered a full WASM `egui` tessellation and full-screen scene blit (even on 2D pages like Dashboard, List and Settings); scrolling lacked native momentum and CoreText rendering; modals/popovers/safe-areas required hand-rolled workarounds.
5. **Unfiltered initial snapshot**: Every browser connect received all HA entities (837 on the owner's HA) instead of bound/relevant entities.

## Decision

1. **New lightweight web client (`web/`)**:
   - Built with **Svelte 5 + TypeScript + Three.js (WebGL2) + CSS custom properties** via Vite, outputting hashed static assets to `dist/` with pre-compressed `.gz` siblings, embedded by `crates/hub/build.rs` exactly as before.
   - Strict **render-on-demand** in Three.js: 0 FPS / 0 % GPU when idle or when viewing 2D pages (Dashboard, Devices, Settings).
   - Custom GLSL shaders preserving the **Neon Plan look** (ADR 0077), wall-chain cutaway (ADR 0075), room-bound lamp light pools (ADR 0052), cached sun shadows, diagonal heatmap hatching, door/window swing animations and exploded floor views.
   - Native web primitives (native `<dialog>`, `popover`, CSS Anchor Positioning with fallback, Container Queries, Subgrid, OKLab colour tokens, `content-visibility: auto`, WOFF2 Geist / Geist Mono fonts).
   - Design System v3: single-row 48 px header (`⌘K` on macOS, `Ctrl K` elsewhere), calm zoom-LOD 3D overlays with viewport clamping, right-docked Controls-first detail drawer (360 px) on desktop and Peek/Full bottom sheet on phones, unified sliders, smart devices first in the list, live GPU/quality status in Settings.

2. **Rust hub remains the single source of truth (`crates/hub`)**:
   - The existing binary `/ws` (postcard, `PROTOCOL_VERSION = 6`) stays untouched for native iOS (`floorlight-mobile`) and desktop (`floorlight-app`) clients.
   - Additive web endpoints on both the direct hub listener (`7420`, cookie/same-origin authenticated) and the HA ingress listener (`7421`, Supervisor-header authenticated):
     - `GET /ws/web`: JSON text frames for state, commands, alerts, profiles, themes, dashboards, settings, history, backups, HA login and house saves, plus raw binary frames for artwork/camera/asset/bundle payloads. Initial `Snapshot` and `EntityDelta` streams are filtered to entities bound in the house, dashboards, quick-access, alerts and media players (full entity list loaded on demand via `list_entities`).
     - `GET /api/web/geometry`: returns pre-built geometry computed by `floorlight-house` (walls, floors, ceilings, roofs, merged outlines, wall chains, opening pivots, shape-kit meshes and room metadata) as compact JSON with `Cache-Control: public, max-age=31536000, immutable` when `?rev=<N>` is given. Zero RON parsing, zero triangulation and zero WASM are needed in the browser.

3. **Budgets (`budgets.toml` / `xtask web-size-check`)**:
   - First-load budget (HTML + core JS + 3D chunk + CSS + manifest, gzipped): **≤ 350 KiB** (replacing the 5 MiB WASM budget; target ~200–280 KiB).
   - All text/JS/CSS/JSON assets compress cleanly through HA Ingress (`deflate`/`gzip`), eliminating the 10 MB uncompressed WASM transfer.
   - `cargo xtask web-build` builds `web/` via Vite and writes `dist/` + `.gz` + `dist/size.json`. The legacy WASM crate `crates/web` remains buildable for `--features demo-site` / CI `wasm` sans-io verification until retired.

## Consequences

- First load through HA Ingress drops from **10.11 MB** (uncompressed) to **~240–280 KiB** (~38× smaller), reducing cold start from 4–55 s to < 0.5 s.
- Desktop Macs over HTTP or inside the HA Companion `WKWebView` run smoothly at `High` (DPR up to 2.0, 60–120 FPS UI, 0 % idle GPU) with no `Quality::Low` lock.
- The release binary shrinks by ~3.5 MiB because `dist/` embeds ~300 KiB instead of 3.9 MiB.
- CI (`web` job) and `release.yml` use Node + Vite instead of compiling `wasm-bindgen-cli` + `binaryen` + full-LTO WASM.
- No new external Rust crates are added (`floorlight-house`, `serde_json` and `glam` are already pinned in the workspace).
