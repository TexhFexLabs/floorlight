# 0061. Navigation history, modal dialogs and the page scaffold
- Status: Accepted (owner decisions 2026-12-12, E1 B and E7)
- Date: 2026-12-12
- Decided by: Owner (standard web-app behaviour, phone fixes); Claude (mechanism)
- Extends: [ADR 0060](0060-design-system-v2.md); supersedes the rail of the v1 shell (design spec §5.1)

## Context
The 1.2 UI had no back navigation (browser back left the app, the Android back gesture did nothing), dialogs were not modal (the tap-confirm prompt let taps through to the 3D scene), Esc closed the detail panel even while a dialog was open, pages stretched their rows over the whole window, and the HA Companion app showed big black bars above and below the app.

## Decision
- [C] **Router**: `app::router::Router` keeps the pages the user went through (capped at 32; settings tabs replace each other; going to the previous page pops). `UiState::set_page` is the only way a page changes, so the stack and `page` never disagree.
- [C] **Back**: Esc on an otherwise empty screen, the browser's back (a single history entry acts as a trap; `popstate` asks the shell, which re-arms the trap while the app has somewhere to go back to, else lets the browser leave), the Android back gesture (it is a browser back) and the mouse's back button call `Shell::go_back`. It closes the top-most layer first: palette, popover, detail panel or info card, the phone settings detail, then the page. A modal keeps back and Esc for itself.
- [C] **Address bar and deep links**: the web client mirrors the page in its address (`?page=dashboard`, other parameters stay). `DeepLink` parses `?page=&room=&show=&view=` and `floorlight://open?...`; the shell runs a link once the house is loaded (navigate, frame the room, fly to an object found by object id or entity id and open its panel, animate to a saved view). The web client applies the link in its address at start; the iOS app and HA notifications use the same contract. `web-sys` gains its `History` feature (no new crate).
- [C] **Modal dialogs**: `ds::Dialog` modal = scrim that takes every pointer event (black 60 % dark / 35 % light), Esc / X / scrim click close it when it has an `open` flag, the body scrolls past the screen height (or opts out with `no_scroll` when it has its own list), an optional footer holds the actions. The tap-confirm prompt uses it; the remaining `egui::Window`s move onto it page by page.
- [C] **Navigation chrome**: Desktop and Compact show the pages as tabs under the header (the rail is gone); the phone keeps its bottom tab bar.
- [C] **Page scaffold**: pages draw into `ds::layout::page_column` (breakpoint margin, at most 1200 px, centred); settings centre a 220 px side navigation plus an 820 px form column.
- [U] **HA Companion app**: inside a frame (the ingress panel) the client adds no safe-area insets: the embedding page keeps clear of the notch and the home indicator already.
- [U] **Media pill**: hidden by default; the layers menu switches it on (saved per device in its profile).

## Consequences
- The browser history gets one extra entry while floorlight is open.
- Tests that measured the rail or v1 page widths were adapted.
