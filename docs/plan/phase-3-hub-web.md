# Phase 3 – Hub and web

Goal: one device acts as the hub. Native and browser clients pair with it and work exactly like standalone, with the same "next frame" behaviour.

Legend: see [phase 1](phase-1-foundation.md). The step-level plan is written when the phase starts.

---

## WP3.1 Hub server · branch `wp/3.1-hub`

### P3.1.1 Hub server and protocol endpoint · M
- **Crates:** hub (`axum` 0.8), app.
- **Accept:**
  - `--role hub` and `--role hub+app` start the hub on port 7420 (configurable).
  - `GET /ws` upgrades to the protocol. The handshake checks `PROTOCOL_VERSION`; a major mismatch is answered with `Hello{error}` and the connection is closed.
  - Every client receives a `Snapshot` and then deltas.
  - Commands are routed into the core, and results go back to the sender.
  - In `hub+app`, the local UI still uses the in-process transport.
  - Integration test: 3 mock clients plus the mock HA. A toggle from client A reaches clients B and C.
- **Deps:** P1.7.1

### P3.1.2 Pairing, tokens and roles · M
- **Accept:**
  - Pairing codes are 6 digits and valid for 5 minutes. On the first start the hub prints a one-time admin code to the log and stdout.
  - `floorlight hub pair --role {viewer,controller,admin}` issues further codes.
  - Pairing returns a 256-bit random token; the hub stores only its SHA-256 hash in `hub/devices.toml` (0600).
  - Roles are enforced per message:
    - viewer: no commands
    - controller: commands
    - admin: `SaveHouse` and settings
  - Settings show a device list with a revoke action.
  - There is brute-force protection: 5 wrong codes lock pairing for 60 s.
  - Tests cover every role, an expired code, and a revoked token.
- **Deps:** P3.1.1

### P3.1.3 TLS and certificate pinning · M
- **Crates:** hub (`rcgen` for the self-signed certificate, which needs an ADR 0031 addendum), app.
- **Accept:**
  - On first start the hub generates a self-signed certificate. Native clients show its SHA-256 fingerprint during pairing, and the pairing code covers that fingerprint, so the pin is confirmed.
  - The pin is then stored and enforced.
  - User-supplied certificate and key files can be used for web HTTPS.
  - Test: a client with a wrong fingerprint refuses to connect.
- **Deps:** P3.1.2

### P3.1.4 House edits through the hub · S
- **Accept:**
  - `SaveHouse{base_revision, doc}` is accepted only if `base_revision == current`.
  - On success the hub sends `HouseRevision` to all clients, which reload.
  - On a conflict the client gets an error and reloads, losing nothing locally (the doc is offered as an export).
  - Test with two concurrent editors.
- **Deps:** P3.1.2, P2.2.8

### P3.1.5 Settings split · S
- **Accept:**
  - Hub-wide settings live on the hub and are editable by admin clients: HA connection, houses, dashboards, themes, thresholds.
  - Per-device settings stay local: role, hub address, language, quality, marker density, kiosk settings, default view.
  - Migrating from `standalone` to `hub+app` keeps all data.
- **Deps:** P3.1.1

### P3.1.6 Headless bootstrap and credential guard · S
- **Accept:**
  - An admin client can set the HA URL and token, or run the login flow, through the hub.
  - The hub refuses credential messages from web clients connected over plain HTTP unless the peer is localhost, and the UI shows a hint.
  - `floorlight import <bundle>` works on a headless hub.
- **Deps:** P3.1.3

## WP3.2 Native client role · branch `wp/3.2-client`

### P3.2.1 `--connect` client · M · 👤
- **Accept:**
  - `floorlight --role client --connect host[:port]` pairs on first run, then connects with the pinned TLS certificate.
  - The replica and UI are identical to standalone.
  - Losing the hub behaves like losing HA: backoff, banner, greyed-out states.
  - Toggle latency over the LAN adds no more than 5 ms p95 compared with standalone (bench `toggle --remote`).
  - 👤 Mac as a client of the ZimaBoard hub.
- **Deps:** P3.1.3

## WP3.3 Web client · branch `wp/3.3-web`

### P3.3.1 WASM application shell · L
- **Crates:** web, render, ui.
- **Accept:**
  - Uses the winit web backend, with wgpu on WebGPU and a WebGL2 fallback.
  - The same `render`/`ui` code; no forks of them.
  - Render on demand via `requestAnimationFrame`, requested only when dirty.
  - Touch, mouse and wheel mapping as on native.
  - Works in Chrome, Safari 26+ and Firefox (desktop).
- **Deps:** P3.1.1

### P3.3.2 Web transport and authentication · M
- **Accept:**
  - The WebSocket goes through `web-sys`.
  - A pairing page asks for the 6-digit code, then the hub sets an HttpOnly, SameSite=Strict cookie (`Secure` over HTTPS).
  - The reconnect policy is the same as native.
- **Deps:** P3.3.1, P3.1.2

### P3.3.3 Web build, embedding and PWA · M
- **Accept:**
  - `cargo xtask web-build` runs `wasm-bindgen` and `wasm-opt -Oz`, then writes `dist/`.
  - The hub feature `web-assets` embeds `dist/` and serves it with gzip or brotli.
  - A PWA manifest and icons are included; the service worker is active only over HTTPS.
  - CI fails if the compressed first load exceeds 5 MB.
  - The native binary, including the assets, stays at 40 MB or less.
- **Deps:** P3.3.2

### P3.3.4 Phone test · 👤 🧪
- **Accept:**
  - 👤 The owner opens the web client on their phone:
    - over HTTPS (Tailscale or reverse proxy): WebGPU, orbit p95 ≤ 33 ms
    - over plain HTTP: WebGL2 fallback, still usable
  - Toggling shows the change in the next frame.
  - Text input works (or the on-screen keyboard from P6.3.1 is pulled forward).
  - Findings go into `docs/perf/phase-3-web.md`.
- **Deps:** P3.3.3

### P3.3.5 Remote-access documentation · S
- **Accept:** `docs/guide/remote-access.md` covers Tailscale (with HTTPS certificates), a Caddy reverse proxy example, and why the hub must not be exposed directly.
- **Deps:** P3.3.3
