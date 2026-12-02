# 0040. UI design system on egui
- Status: Accepted (owner decision, 2026-11-30, redesign planning)
- Date: 2026-11-30
- Decided by: Owner (technology, icons, motion modes, test policy); Claude (module layout, mechanisms)
- Refines: [0003](0003-renderer-wgpu-winit-egui.md) (egui stays the UI layer); [0025](0025-testing-strategy-ci-and-msrv.md) for phase 8 visual code (test policy below)

## Context
The owner's Claude Design redesign ([docs/design/](../design/README.md)) asks for:
- glass panels
- Geist typography with light display weights
- stroke icons
- segmented controls, gradient sliders, KPI tiles and charts
- smooth animations
- the same look on macOS, Linux, the web client and the kiosk

Today's UI uses stock egui widgets, egui's default fonts and emoji glyphs as icons. Some glyphs render as boxes on macOS.

## Options considered
- [U] **egui + an own design system** (chosen). It keeps the 21 600 lines of UI, about 300 UI tests, the web client, the kiosk, the OSK and the gestures. egui can draw everything in the design except backdrop blur ([0042](0042-scene-cache-and-backdrop-blur.md)) and flexbox (replaced by a small layout module).
- Iced 0.14: a full rewrite, weak web support, the 3D view as a shader widget.
- Slint: a full rewrite; its royalty-free licence excludes embedded use (the Pi kiosk), which clashes with an MIT/Apache project; wgpu and web integration are immature.
- A webview UI (wry, HTML/CSS over the 3D view): +150–300 MB RAM (WebKitGTK) breaks the 250 MB budget; no transparent webview under `cage`; two stacks.
- Xilem/Vello: experimental, and Vello needs compute shaders (no WebGL2, no Pi 4 GLES).

## Decision
- [U] A new module `crates/ui/src/ds/` holds:
  - tokens
  - colour maths (OKLab mixing)
  - typography
  - icons
  - motion
  - layout (breakpoints, density, columns)
  - every component

  Screens use only `ds` components and tokens; no raw egui widget styling outside `ds`.
- [U] **Fonts:** Geist Light/Regular/Medium/SemiBold and Geist Mono Regular/Medium as static TTFs (SIL OFL 1.1), embedded with `include_bytes!` and registered as named families. egui's `default_fonts` and `monochrome_emoji_fonts` features are turned off.
- [U] **Icons:**
  - vendored SVGs (a Lucide subset under ISC, plus our own), converted by `cargo xtask icons` into flattened polylines in `ds/icons_gen.rs`
  - egui strokes them, so they stay sharp at any size and stroke width, in any colour
  - no emoji and no Unicode symbols as icons; a test scans the UI strings and Fluent files
- [U] **Motion modes:**
  - Subtle (default) and Expressive
  - plus Reduced: automatic at quality Low, selectable in Settings
  - animations request repaints only while they move
- [U] **Test policy for phase 8:**
  - TDD for logic (theme parsing and migration, contrast, icon converter, layout breakpoints, alerts, search, protocol, sources, motion settling).
  - Existing UI tests are adapted, plus a few new flow tests (navigation, settings draft Save/Discard, panel prev/next, palette actions).
  - The look is verified by the owner in preview checkpoints against `docs/design/ref/*.png`, not by per-widget pixel tests.
  - Render snapshot tests stay for the 3D look.
- [C] A component gallery (`floorlight --gallery`, web `?gallery=1`) shows every component in every state and theme. It is the first preview and stays as a developer tool.

## Consequences
- Fonts and icons are assets, not crates. ADR 0031 addendum 19 records their licences and versions.
- The web bundle loses egui's emoji fonts and gains Geist. The 5 MiB gzip budget stays (checked by `cargo xtask web-size-check`).
- `crates/ui/tests/glyphs.rs` changes from "every glyph exists in egui's fonts" to "only typographic characters Geist covers; icons come from `ds::icon`".
- Every screen is rebuilt, so phase 8 touches most of `crates/ui`. It runs on one branch with stop-and-ask previews (plan: [phase 8](../plan/phase-8-ui-redesign.md)).

## Addendum 1 (2026-12-02): legacy windows exempt from the ds-only rule
- Decided by: Owner (answer Q3 in PR #56: record M7 as an exemption); Claude (the list)
- The phase 8 review (`docs/reviews/phase-8.md`, M7) found raw egui widgets in screens the redesign did not rewrite. They are **legacy and exempt** from "UI code uses only `ds/` components and tokens" until each is rewritten; a rewrite moves it to `ds::widgets` / `ds::icon` in the same change:
  - the tap-confirm dialog (`egui::Button`, `app/shell.rs`)
  - the trigger bar (`egui::Button`, `trigger_bar` in `app/shell.rs`)
  - the house picker's `Button::selectable` (`app/shell.rs`)
  - the settings window inside the editor (`panels/settings.rs`, the legacy window path)
  - the dashboard setup (`dashboard/setup.rs`: `ComboBox`, `DragValue`, `small_button("×")` as a remove icon)
  - the editor's objects list (`lists.rs`, with "•"/"·" markers)
  - the fan speed chips (`devices/fan.rs`, `selectable_label`)
- The exemption covers only these places. New UI code, and any new widget added to them, follows the rule.
