# 0053. Demo site showcase: idle turn, tour, link preview
- Status: Accepted (owner decision, 2026-12-04: an idle turn on the demo page, an automatic tour for the video, a new preview image and title)
- Date: 2026-12-04
- Decided by: Owner (what); Claude (mechanism, timings)
- Extends: [0005](0005-web-client-rust-wasm.md) (web client) and [0024](0024-performance-budgets-and-measurement.md) (idle = 0 frames), for the static browser demo (`demo-site` feature) only.

## Context
The browser demo on GitHub Pages is the first thing people see from a post on X. A still page that waits for input looks like a screenshot, and a video of it had to be recorded by hand. Its link preview still showed the old two-floor house.

## Decision
- [U] **Idle turn:** on the demo site only, after 6 s without a press, a wheel step or a key, the house turns at 4°/s (a full turn in 90 s) at 30 FPS. Any input stops it until the next quiet spell; it waits while another page, a panel, the palette or a camera flight is active. Everywhere else (hub web client, apps, kiosk) idle stays at 0 frames: only the `demo-site` host starts the showcase.
- [U] **Tour (`?tour`):** a fixed 26 s loop for recordings: home view, one full turn, a flight into the room with the most lamps, two lamps off and on, back home, the temperature heatmap under a slow turn, heatmap off, home. Input ends it. The demo badge hides in tour mode.
- [U] **`?lang=en|de`** on the demo site picks the language (it ignores local storage, so a link decides it).
- [C] **Mechanism:** `floorlight_ui::showcase` is sans-io (time in, turn and cues out, no allocation per frame); the shell turns the camera through `OrbitCamera::spin` (only when nothing else moves it, keeps the window fit) and wakes like the fan animation (`showcase_wake_at`).
- [U] **Link preview:** `crates/web/demo-preview.png` (1200×630, one floor, English, dark), published as `og-preview.png` (a new name, so link caches fetch it again); title "floorlight · Your smart home in 3D, live demo".

## Rationale
- A moving house tells a visitor at once that the page is live and 3D. The cost (30 FPS while nobody touches it) is acceptable on a demo page, not on a wall display or a phone in a pocket, so it stays out of every real client.
- A scripted tour makes the release video repeatable: record the canvas with `?lang=en&tour`, no hand on the mouse.

## Consequences
- The 0 frames idle budget of 0024 does not apply to the demo site; the bench and every real client are unchanged.
- The README screenshots come from the demo site (`?lang=en`, 1280×800).
