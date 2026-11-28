# 0005. Web client in Rust/WASM
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (WASM client, same renderer and UI); Claude (fallback, web rules, performance target)

## Context
Phones, tablets and other PCs should reach floorlight through a browser (Rounds 12 and 13). The native app already uses wgpu + egui, and both compile to wasm32.

## Options considered
- [U] **Rust → WASM, reusing the wgpu renderer and egui** (chosen, Round 13): one codebase, one look.
- No other options are recorded in the sources.

## Decision
- [U] The browser client is Rust compiled to WASM. It uses the same wgpu renderer and egui UI as the native app, WebGPU with a WebGL2 fallback, and the hub serves it (`+web` option, see 0004).
- Render on demand runs through `requestAnimationFrame`. It ships a PWA manifest.
- It runs single-threaded. WebSocket callbacks feed the replica (see 0006). The transport is `web-sys` WebSocket in `floorlight-web` (cdylib).
- Because the hub serves the web client, it always matches the hub's protocol version (see 0033).
- [C] WebGPU and PWA install need a secure context. Over plain HTTP the web client falls back to WebGL2. HTTPS via a reverse proxy or Tailscale is documented (see 0009).
- [C] A browser over plain HTTP cannot submit HA credentials and shows a hint instead (see 0033).
- [C] Target: orbit at ≥ 30 FPS p95 on a 2022+ phone or tablet, and a first load of ≤ 5 MB compressed.

## Rationale
- Reusing the wasm32-capable crates (`core`, `ha` core, `protocol`, `house`, `render`, `ui`, `sources`) avoids a second implementation.
- It follows the owner's "performance while swiping > efficiency".

## Consequences
- Plain-HTTP setups get a slower web client and no PWA install.
- egui on mobile web (text input, IME, feel) is a known risk. The on-screen keyboard is reused, and the owner tests early on a phone in phase 3.
- CI includes a wasm32 build (see 0025).
