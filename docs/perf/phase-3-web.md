# Phase 3 – web client on real devices (P3.3.4)

Filled in by the owner (👤 🧪). Nothing here is verified until a row has numbers.

## How to measure

1. Build the hub with the client: `cargo xtask web-build && cargo build --release -p floorlight-app --features web`.
2. Start it as `--role hub` or `--role hub+app` and mint a code: `floorlight hub pair --role controller`.
3. Open the hub in the browser (HTTPS through Tailscale or Caddy, see `docs/guide/remote-access.md`, or plain `http://<hub>:7420`) and pair with the code.
4. Open `/?stats=1`. The overlay at the top right shows the **graphics API** (WebGPU or WebGL2) and the **p95** frame time of the last 300 frames. Since the review (I7) this is the time between presented frames (what you see), not the CPU time of one frame.
5. Orbit continuously for about 10 s (one finger), then read the p95 and take a screenshot.

The budget is p95 ≤ 33 ms for orbit on a phone over HTTPS (phase 3 plan). A missed budget is reported, never loosened.

## Results

| Date | Device / OS | Browser | Transport | API | Orbit p95 (ms) | Toggle seen next frame | Text input in the editor | Notes |
|---|---|---|---|---|---|---|---|---|
| | | | HTTPS | | | | | |
| | | | plain HTTP | WebGL2 | | | | |
| | Mac | Safari 26+ | | | | | | opens and orbits |
| | Mac | Firefox | | | | | | opens and orbits |

## Local checks done by Claude (not a device measurement)

- Chrome on macOS (M4 Pro), DevTools, 500 × 844 CSS px at 2×: WebGPU and `?backend=webgl2` render the same picture as the native snapshot; idle draws 0 animation frames in 2 s; double-tap room focus and the wheel work.
- Pairing through `/pair`, the cookie and the WebSocket session against a local `hub+app` with `cargo xtask mock-ha`.
- Web first load 2.48 MiB gzip (budget 5 MiB); release binary with the client 23.0 MiB on macOS arm64 (budget 40 MiB).
