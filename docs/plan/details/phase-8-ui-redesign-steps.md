# Phase 8 – UI redesign: step-level plan

> **For agentic workers:** execute with superpowers:executing-plans, one to-do after another, as the master prompt's mode D says. Preview to-dos (👁) are stop-and-ask points (mode P).
>
> **Approved by the owner on 2026-11-30 (chat).** All owner decisions are in [docs/design/README.md §3](../../design/README.md) (U1–U20). Calls marked D below are Claude's.

**Goal:** the app looks like `docs/design/ref/*.png` on every platform and keeps every feature and budget.

**Architecture:**
- A design-system module `crates/ui/src/ds/` (tokens, fonts, icons, motion, layout, components) carries every screen.
- The renderer gets a scene cache (UI-only frames = blit + egui) and an optional backdrop blur.
- The new data (alerts, HA info, device identity, Glances metrics) flows core host → protocol → replica → UI, as everything else does.

**Tech stack:** Rust 2024, egui 0.37 / egui-wgpu / egui-winit, wgpu 30.0.2, winit 0.30.13. No new crate (ADR 0031 addendum 19); fonts and icons are vendored assets.

**Spec:** [docs/design/README.md](../../design/README.md), with ADRs 0040–0043.

## Global constraints

- **Branch:** `wp/8-redesign` only. Commit per to-do (Conventional Commits, scope = crate without the prefix), push after every to-do. **Do not open the PR before P8.R.2.** Branch pushes do not run CI.
- **Before every commit:** `.superpowers/check.sh`. It runs fmt, clippy `--workspace --all-targets --all-features -D warnings`, `test --workspace --all-targets`, the wasm check, and has a disk guard.
- **Test policy (U11, ADR 0040):**
  - TDD for logic.
  - Adapt existing UI tests when a widget changes; add a flow test per new flow.
  - No per-widget pixel tests; the look is judged at the 👁 previews. Render snapshots stay for the 3D look.
- **Rules that stay:**
  - sans-io crates stay wasm-clean
  - no per-frame heap allocation in render, core and replica (`alloc_orbit` must stay green); egui may allocate but must not grow
  - idle = 0 frames after any animation settles
  - Pi limits; ≤ 2048 content textures, ≤ 4096 window-sized targets
  - every UI string in both `.ftl` files (German follows the mockups' wording)
- **Protocol:** `PROTOCOL_VERSION` stays 1; new fields and messages are **appended** (no release yet). House schema stays 1 (`#[serde(default)]`). Hub and clients are always deployed from the same commit.
- **Assets:**
  - fonts in `crates/ui/assets/fonts/` with `OFL.txt` and a README that records the source tag
  - icons in `crates/ui/assets/icons/` with Lucide's `LICENSE` and a README listing the source tag and our own icons
- **No emoji or Unicode symbol as an icon anywhere** (ADR 0040).
- **Status:** after each to-do, set ☑ in `docs/plan/README.md` and add a CHANGELOG line under `[Unreleased]` → "Redesign".

## Decisions (Claude, under the owner's delegation)

| # | Question | Decision | Why |
|---|---|---|---|
| D1 | Where `ds` lives | `crates/ui/src/ds/{mod,tokens,color,text,icon,icons_gen,motion,layout}.rs` + `ds/widgets/{button,segmented,switch,slider,stepper,field,code,check,swatch}.rs` + `ds/surfaces/{card,section,glass,bar,popover,sheet,banner,toast,dirty,empty}.rs` + `ds/data/{spark,chart,cells,table,kpi}.rs` + `ds/nav/{rail,tabbar,header,sidenav,palette}.rs` | One responsibility per file; screens import `crate::ds::*` |
| D2 | How components get tokens | `ds::tokens(ctx) -> Tokens` reads the tokens stored by `ds::apply(ctx, &Tokens)` (today's `style::apply`/`style::tokens` move here; `style.rs` becomes a thin re-export and is then deleted in P8.8.5) | Keeps call sites short; one source |
| D3 | Font family names | `FontFamily::Name("geist-300" / "geist-400" / "geist-500" / "geist-600" / "mono-400" / "mono-500")`; `Proportional` → geist-400, `Monospace` → mono-400. With `font = "mono"` every name maps to the mono files | egui has no weights, so families stand in for them |
| D4 | Letter spacing | `egui::text::TextFormat::extra_letter_spacing` (eyebrow 0.16 em × size) through `ds::text::eyebrow` | Built into egui |
| D5 | Icon data format | `pub enum Icon { … }` + `const PATHS: &[&[IconPath]]`, where `IconPath { closed: bool, pts: &'static [[f32; 2]] }` in the 0–24 box | No allocation to read; the painter scales |
| D6 | Icon stroke drawing | `ds::icon::paint(painter: &egui::Painter, icon: Icon, rect: egui::Rect, color: Color32, width: f32)`: per polyline `Shape::line` (open) or `Shape::closed_line` (closed), stroke width scaled by `rect.width() / 24` (the passed width is in 24-box units) | Round joins come from egui's feathering at these widths |
| D7 | Motion API | `ds::motion::anim(ctx, id, target: f32, kind: Anim) -> f32`, where `Anim` = `Fast` (120) / `Std` (160) / `Panel` (200) / `Sheet` (220) / `Fly` (450). It uses `ctx.animate_value_with_time` with linear time, then applies the easing (`emath::easing::cubic_out`, Expressive: a critically damped spring with ζ = 0.7). Reduced: duration ≤ 120 and linear | egui already repaints only while a value moves |
| D8 | Breakpoints | `ds::layout::Breakpoint::of(size: egui::Vec2) -> Breakpoint {Desktop, Compact, Phone}` with Phone `w < 600`, Compact `w < 1000 \|\| h < 560`, else Desktop. `Density::{Mouse, Touch}` from `kiosk \|\| Phone \|\| last_pointer_was_touch` | The spec §4.5 |
| D9 | Page routing | `crate::dashboard::Page` moves to `crate::app::page::Page { Scene3d, Dashboard, List, Editor, Settings(SettingsTab) }`. The editor stays an `Option<Editor>` on `Shell`; `Page::Editor` opens it (admin) and leaving the page closes it (with the existing unsaved-changes prompt) | Matches the rail |
| D10 | Settings as a page | `SettingsPanel` keeps its state and drafts; only its frame changes from `egui::Window` to the page body. `DirtyBar` uses the existing per-form `draft != stored` | Least churn |
| D11 | Scene cache mechanics | `Renderer::render` targets `self.scene_tex` (created in `resize`, format = surface format, sample count 1, the MSAA resolve). The new `Renderer::present(&self, encoder, surface_view)` draws a full-screen triangle sampling `scene_tex`. `Shell::redraw` calls `render` only when `FrameNeeds::scene` is set (camera moving, slot/instance changes, sun, heat, quality, resize, editor plan camera change); otherwise `present` + egui only | The blit is cheap and the scene stays correct |
| D12 | What counts as a scene change | Today's `prepare_frame` already knows camera motion, `changes`, `slot_changes`, sun, heat and quality. Add `FrameNeeds { scene: bool }` set by each of them; everything else (egui repaint, hover, panel) is UI-only | Explicit and testable |
| D13 | Blur placement | `floorlight-render/src/blur.rs`: `BlurChain::new(gpu, size)`, `record(&mut self, encoder, src: &wgpu::TextureView)`, `view() -> &wgpu::TextureView` (the ¼-size result). Registered once per resize via `egui_wgpu::Renderer::register_native_texture` (re-register with `update_egui_texture_from_wgpu_texture` on resize); its id is stored in the tokens context as `ds::glass::BackdropTex(Option<egui::TextureId>)` | Only the egui host knows the texture; `ds` stays render-agnostic |
| D14 | Glass with blur | `GlassPanel` adds an `egui::Mesh` (a rounded rect fan) with `texture_id = backdrop`, UVs = the screen rect / the screen size, colour white; then the tint rect (`glass` at 55 % over the blur, 88–90 % without) and the `line2` stroke | The rounded clip is done by the fan, so no shader is needed |
| D15 | Ground grid | A new pipeline in `render/src/grid.rs`: one quad on the active floor's elevation, a fragment shader drawing 1-m lines in `line2`-equivalent alpha with `smoothstep` AA and a radial fade from the house centre (fade radius = 0.7 × bounds radius). It draws before the walls with depth test on and depth write off | Cheap and no texture |
| D16 | Wall faces | `walls.wgsl`: side faces colour = `mix(bg, wall, 0.18)`, top faces = `wall`, edges = `edge` at 0.6 alpha. The face orientation comes from the normal's z | The design-near look with no sorting |
| D17 | Overlay candidates | `overlay::layout::Candidate` gains `alts: [Option<Vec2>; 1]` (the mirrored offset). `solve` tries the primary, then the alt, then hides; hysteresis as today | The minimal change |
| D18 | Alerts timing | `Alerts::evaluate(&mut self, cache: &EntityCache, house: &AlertBindings, dash: &[TileLevel], now_ms: u64) -> bool` (true = the list changed); called on each entity batch and from a 30 s timer on the core host | No per-frame work |
| D19 | Palette scoring | Subsequence match over the lowercased, umlaut-folded label + aliases. Score = 100 for a prefix, +15 per consecutive run, −1 per gap, +20 for a word start, then by kind priority (Room > Object > Entity > Page > Action). At most 50 results, the index rebuilt on `house_rev` / `entities_rev` | No dependency, predictable |
| D20 | Demo source | `floorlight-sources/src/demo.rs` (sans-io): `DemoSource::new(seed) -> Self`, `fn tick(&mut self, now_ms) -> Vec<(EntityRef, EntityState)>`, `fn command(&mut self, cmd: &Command) -> Vec<(EntityRef, EntityState)>`, `fn backfill(&self, now_ms, minutes: u32) -> Vec<(EntityRef, HistoryBucket)>`. The house is `crates/app/assets/demo.house.ron` (embedded). The app wires it like a poll source under `SourceId(0)` with no HA | It reuses the phase 7 source path; deterministic |
| D21 | Glances endpoints | `/api/4/network` (pick the interface with the highest total bytes, excluding `lo`), `/api/4/load`, `/api/4/uptime`, `/api/4/sensors` (first `label` matching `Package id 0`, `Tctl`, `CPU` or `coretemp`), `/api/4/containers` (`uptime` field), `/api/4/system` + `/api/4/core` for the kind line | Glances API v4 |
| D22 | Device name | `DeviceSettings.device_name: Option<String>`. `None` means the hostname: the app reads `/etc/hostname` on Linux and `scutil --get ComputerName` on macOS at startup, falling back to "floorlight"; the web client uses its pairing name. Clients show the hub's `DeviceInfo.name` from `Welcome` | No new crate |
| D23 | Phone safe area | The web host reads `env(safe-area-inset-*)` through a CSS variable on `<body>` (`getComputedStyle`) on resize and passes `Insets` to `Shell::set_insets` | Notch-safe on the iPhone |
| D24 | `ui-anim` bench | 10 s: the pointer sweeps across the tool column at 60 Hz and the detail panel opens and closes every 1 s; records frame times and asserts `scene_renders == 1` | The budget of ADR 0042 |
| D25 | Overlay fade distance (preview 2) | `OVERLAY_MAX_DIST_M` 30 → 50 m (fade 30–50 m); the demo's home views move to pitch 55°, 25 m | The owner asked for the mockup's whole-house view; at 25 m the old fade dimmed most callouts. Fully zoomed out (≈ 49 m) they mostly fade out |
| D26 | Pairing page fonts (P8.6.5) | The hub serves the vendored Geist **TTF** files at `/fonts/geist-{300,400,500}.ttf` and `/fonts/geist-mono-400.ttf` (`Cache-Control: public, max-age=31536000, immutable`) instead of WOFF2 | WOFF2 needs a Brotli encoder in `xtask web-build`, a new dependency (ADR 0031 addendum 19 says none); every supported browser reads TrueType. The four files add ~0.4 MB to the hub binary, not to the web bundle |
| D27 | Floor lift in "All" (P8.9.3) | `views::ALL_FLOORS_GAP_M = 0.5`; `floor_states_into` gives floor *i* `z_offset = i × gap` for `Normal { active: None }`. The floor-switch tween already animates `z_offset` | One constant, one branch; tuned at preview 6 |
| D28 | Hidden-marker test (P8.9.3) | `views::occluded(eye: Vec3, anchor: Vec3, anchor_floor: usize, slabs: &[SlabPoly], out: &mut Vec<bool>)`, where `SlabPoly { floor, z, pts: Range<u32> }` points into one shared point buffer built on house change. The UI keeps `Vec<f32>` alphas per marker and recomputes on `camera_rev`, `view_rev` or `house_rev` | Allocation-free per frame; pure maths, testable |
| D29 | End caps (P8.9.1) | `house/src/walls.rs` emits, per wall end, a quad across the mitre line from `base_z` to `top_z` with the outward normal of that end. `house/src/edges.rs` adds the cap outline to the feature edges. The caps carry the wall's slot, so the cap's top follows `cap_z` like the wall | Closes the cut with no shader change |
| D30 | Floor stack drawing (P8.9.4) | `ui/src/scene_chrome.rs` → new `ui/src/floor_stack.rs`: each plate is a parallelogram path (skew 0.35, 44 × 14 px on Desktop, 36 × 12 on Compact) stacked 6 px apart. The active plate is filled with `accent`, the others get a `line2` stroke. Hover shows a `Pill` with the floor name to the left. Click picks the floor; a click on the top tile picks "All"; a double-click anywhere toggles exploded. The stack animates its spread with `ds::motion` (Std) | Reads as "floors" at a glance; no new component kind |
| D31 | Halftone (P8.9.5) | In `common.wgsl` `heat_tint` (called by `walls.wgsl`), replace the flat mix: `cell = fract(world.xy / 0.22) - 0.5`, `r = mix(0.12, 0.42, v) × 0.22`, dot mask by `smoothstep` on `length(cell × 0.22)`, colour = the ramp at `v`, alpha 0.85 inside the dot, 0.06 between dots. The dashed outline uses `edges.wgsl` with a new `dash` uniform (0.18 m on, 0.12 m off) on the room boundary lines, built into a separate small line buffer on house change | Everything in existing pipelines; the cost is a few ALU ops on the floor fragments |
| D32 | Mini legend (P8.9.5) | `ui/src/heat.rs::legend` becomes `mini_scale(ui, value, rooms: &[(RoomId, f32)], hovered: &mut Option<RoomId>)` painted in the title block; the room highlight reuses the room focus outline | The distribution in 120 px |
| D33 | Ultra (P8.9.6) | `Quality::Ultra` in `render/src/quality.rs` (`scale 1.5`, 1.25 when the scale factor is ≥ 2, then capped to 4096 per side, `ssao true`, `pcf_taps 16`, `edge_quads true`); `render/src/ssao.rs` (half-res depth → AO texture → 4×4 blur, sampled in `blocks.wgsl` and `walls.wgsl` behind a uniform flag); `shadow.wgsl` gets a PCF loop over a const tap table; `edges.wgsl` gains an expand-to-quad vertex path. `ui` hides "Ultra" when `cfg!(target_arch = "wasm32")` or kiosk | Each part switchable, so a budget miss can drop one |
| D34 | Shape kit (P8.10.1) | `house/src/shapes.rs`: `pub enum ShapeDef { RoundedBox { size: Vec3, r: f32, seg: u8 }, Lathe { profile: &'static [[f32; 2]], seg: u8 }, Extrude { outline: &'static [[f32; 2]], h: f32, bevel: f32 } }`, `fn build(def, lod: Lod, out: &mut MeshData)`. A preset becomes `&'static [(ShapeDef, Mat4-like placement, PartRole)]`. `render/src/atlas.rs` builds all shapes at startup into one vertex buffer + one index buffer (u16 per range, base vertex per draw) and draws instances grouped by `(shape, lod)` | The instancing model of today, with more shapes |
| D35 | Media pill state (P8.11.1) | `ui/src/media_bar.rs`: `MediaBar { pinned: Option<EntityRef>, extra: Vec<EntityRef>, shown: Option<EntityRef> }`, `fn pick(&self, replica, house) -> Option<EntityRef>`, `fn position_s(state, now_ms) -> Option<(f32, f32)>`. The tick uses `ctx.request_repaint_after(1 s)` only from the pill's paint, when visible and `playing` and not dimmed | egui's repaint timer is the existing idle-safe path |
| D36 | Quick access storage (P8.11.2) | `protocol::HubSettings.quick: Vec<EntityRef>` (appended, `#[serde(default)]`, the admin's edit path) and a new appended `ServerMsg::QuickList(Vec<EntityRef>)` sent to every role after the welcome and on change (`GetHubSettings` is admin-only, `hub/src/roles.rs`); the replica keeps it; `DeviceSettings.quick: QuickChoice { Hub, Hidden, List(Vec<EntityRef>) }` (default `Hub`); `ui/src/quick_bar.rs` resolves the list and paints the chips; the picker reuses `editor/picker.rs` filtered to the allowed domains | Same split as the other settings |
| D37 | Placement ghost (P8.12.1) | `Editor.ghost: Option<Ghost>` with `Ghost::Object(kind) / Opening(kind)`; the plan view paints it from `hover` through the same snap function the click uses (`snap.rs`); in the 3D editor view the ghost is a dimmed instance in the dynamic layer | One snap path, so the ghost and the click always agree |
| D38 | macOS title bar (P8.12.2) | `app/src/macos_window.rs` (`#[cfg(target_os = "macos")]`): winit attrs `with_titlebar_transparent(true)`, `with_fullsize_content_view(true)`, `with_title_hidden(true)`; after creation and on `Resized` / `Occluded` / fullscreen change, make the buttons' superview (`NSTitlebarContainerView`, about 28 px tall) 56 px tall first, then move `standardWindowButton(Close/Miniaturize/Zoom)` so that their centre y = 28 logical px from the top and x starts at 20 (otherwise they are clipped and cannot be clicked; Electron's `trafficLightPosition` does the same). `ui` gets `ChromeInsets { traffic_lights: Option<Rect> }` so the rail head leaves the space and moves the logo down. Header empty area → `Window::drag_window()`; a double-click → `set_maximized(!is_maximized())` | Clean look with winit's own attrs; AppKit only for the button frames |
| D39 | Add-on mode (P8.13.1–2) | `app/src/addon.rs`: `AddonEnv::detect() -> Option<AddonEnv { token, ingress_port }>` from `SUPERVISOR_TOKEN`; the HA URL becomes `ws://supervisor/core/websocket` with the token as the access token; `paths` root becomes `/data`. `hub/src/server/ingress.rs`: an axum router on 7421 behind a `ConnectInfo` peer check (`172.30.32.2`), a middleware that reads `X-Remote-User-Id`, looks up the role through `IngressRoles` (a 5-minute cache filled by the core host over `config/auth/list`, or the `admin_users` option) and attaches a session; paths are served under the `X-Ingress-Path` prefix | Keeps 7420 and pairing exactly as they are |
| D40 | Add-on image (P8.13.4) | `deploy/addon/Dockerfile` (`debian:bookworm-slim`, copies the release binary for `$TARGETARCH`, `ENTRYPOINT ["floorlight", "--role", "hub"]`); `.github/workflows/release.yml` gains a matrix job (HA arch `amd64` ← `linux/amd64`, `aarch64` ← `linux/arm64`) that builds and pushes one image per arch, `floorlight-addon-<ha-arch>:<version>`, to GHCR on a tag. The add-on repo's `config.yaml` uses `arch: [amd64, aarch64]`, `image: ghcr.io/texhfexlabs/floorlight-addon-{arch}` and `version` = the release | Reuses the release binaries; no Rust build in HA |

## Tasks

Each task, unless it is a 👁 preview:
1. write the failing test(s)
2. write the code
3. run `.superpowers/check.sh`
4. commit and push
5. set ☑ and add the CHANGELOG line

The look of every visual task is checked against `docs/design/ref/*.png` and the mockup HTML before its commit: run the app (`cargo run -p floorlight-app -- --demo`) and compare it yourself. Screenshot with `screencapture -l <window id>`; never capture the whole screen (other windows hold private data).

### Task 8.0.2 Demo mode (P8.0.2)
- **Files:**
  - create: `sources/src/demo.rs`, `app/assets/demo.house.ron`
  - modify: `app/src/args.rs` (`--demo`), `app/src/sources.rs` (wiring), `app/src/history_host.rs` (backfill on start)
- **House:** the mockup's ground floor, using the coordinates in `Floorlight 3D.dc.html` (rooms, walls, windows, furniture blocks), plus an upper floor with two rooms so "All / EG / OG" works.
  - 9 lamps with the mockup's names
  - a TV (`media_player.wohnzimmer`), front door contact, room climate sensors
  - a server object bound to the demo Glances entities (`homelab`)
  - 3 dashboards: Homelab-Server, NAS, Raspberry Pi
- **Tests:**
  - `demo_is_deterministic` (same seed → same tick output)
  - `demo_toggle_confirms` (a `light.toggle` command returns the new state)
  - `demo_backfill_fills_1440_buckets`
  - `demo_house_loads_and_validates`
  - app: `demo_flag_needs_no_config`, `demo_works_as_hub_and_hub_app` (a web client of a `--demo` hub gets the demo entities)
- **Accept:** `floorlight --demo` shows the house with values, and the dashboard shows 24 h charts at once.

### Task 8.1.1 Themes v2 (P8.1.1)
- **Files:**
  - `app/themes/{obsidian,graphit-lime,terminal,ember,blueprint-nacht,papier}.toml` (values from `mockups/theme.js`; delete the two blueprint files)
  - `app/src/themes.rs` (optional keys, derivation, migration)
  - `protocol/src/theme.rs` (`ThemePalette` fields `surface, card, dim, faint, on_accent, ok, alert, info, glow: [f32; 4]`, `mono: bool`, appended)
  - `ui/src/app/theme.rs`
- **Interfaces:**
  - Produces: `ThemePalette` with the fields above
  - `fn migrate_theme_name(name: &str) -> &str` ("Blueprint dark" → "Blueprint Nacht", "Blueprint light" → "Papier")
- **Tests:**
  - `builtin_themes_parse_with_mockup_values` (Obsidian `bg` == #050506 → linear)
  - `missing_optional_keys_are_derived` (the old blueprint-dark file content → `card` == oklab mix(panel, text, 0.06))
  - `old_blueprint_setting_migrates`
  - `terminal_is_mono`
  - `palette_roundtrips_postcard`
  - `defaults_are_obsidian_and_papier`
- **Accept:** the hub with an old `hub.toml` naming "Blueprint dark" starts in Blueprint Nacht and logs the migration once.

### Task 8.1.2 Tokens v2 (P8.1.2)
- **Files:** `ui/src/ds/{mod,tokens,color}.rs`; `ui/src/style.rs` re-exports `ds::tokens::*` for now.
- **Interfaces:**
  - Produces: `pub struct Tokens` with
    - colours: `bg, surface, panel, card, text, dim, faint, accent, on_accent, ok, warn, alert, info, line, line2, glass, glass_blur, shade, glow`
    - `space: [f32; 7]` = 4, 8, 12, 16, 20, 24, 28
    - `size: TypeScale { eyebrow: 11., small: 12., body: 13.5, title: 15., section: 22., display_s: 28., display_l: 36. }`
    - `radius: Radii { chip: 6., button: 8., input: 10., section: 14., panel: 16., large: 18. }`
    - `density: Density`, `motion: MotionMode`, `mono: bool`, `dark: bool`
  - `Tokens::from_palette(&ThemePalette, Density, MotionMode) -> Tokens`
  - `fn pill(&self, status: Color32) -> PillColors { fill, stroke, text }` (12 %, 35 %, 100 %)
  - `ds::color::{mix_oklab(a, b, t) -> Color32, contrast(a, b) -> f32}`
- **Tests:**
  - `oklab_mix_endpoints_and_midpoint` (reference value from a CSS `color-mix` of #050506/#ededef at 50 %)
  - `all_builtin_themes_meet_contrast` (text ≥ 7, dim ≥ 4.5, faint ≥ 3 on panel)
  - `pill_colors_are_12_and_35_percent`
- **Accept:** the crate builds; the old `style::Tokens` users compile through the re-export.

### Task 8.1.3 Fonts (P8.1.3)
- **Files:**
  - `ui/assets/fonts/{Geist-Light,Geist-Regular,Geist-Medium,Geist-SemiBold,GeistMono-Regular,GeistMono-Medium}.ttf`, `OFL.txt`, `README.md` (source tag)
  - `ui/src/ds/text.rs`
  - `ui/Cargo.toml` (egui features: drop `default_fonts`, `monochrome_emoji_fonts`)
  - `ui/tests/glyphs.rs` (rewrite)
- **Interfaces:**
  - `ds::text::install_fonts(ctx: &egui::Context, mono: bool)`
  - `ds::text::{eyebrow, display, title, body, small, mono}(text, &Tokens) -> egui::RichText` (or a `LayoutJob` for the eyebrow with letter spacing)
  - `ds::text::font(weight: Weight, size: f32, t: &Tokens) -> FontId`, where `Weight = Light | Regular | Medium | SemiBold | Mono | MonoMedium`
- **Tests:**
  - `fonts_install_all_six_families`
  - `mono_theme_maps_every_family_to_mono`
  - `ui_strings_use_only_covered_typographic_glyphs` (non-ASCII chars allowed: `· – — … ° ² ₂ → ← ä ö ü Ä Ö Ü ß € ×`)
- **Accept:** `cargo xtask web-build && cargo xtask web-size-check` passes (≤ 5 MiB gzip); record the number in the CHANGELOG line.

### Task 8.1.4 Icons (P8.1.4)
- **Files:**
  - `xtask/src/icons.rs` (+ `main.rs` command `icons [--check]`)
  - `ui/assets/icons/*.svg` + `LICENSE` + `README.md`
  - `ui/src/ds/{icon,icons_gen}.rs`
  - every UI file that uses a symbol glyph (list in the gap analysis: `panel.rs`, `osk.rs`, `lists.rs`, `touch_ui.rs`, `profiles/hydronode.rs`, `shell.rs`, `overlay/media.rs`, `overlay/station.rs`, `editor/station_form.rs`, `editor/floors.rs`, `devices/media.rs`, `devices/climate.rs`)
- **Icon set (Lucide names, plus our own `fl-cube` logo):**
  - navigation: box, layout-grid, list, pencil-ruler, sliders-horizontal, palette, link, sun, search, bell
  - controls: chevron-left/right/down/up, x, plus, minus, compass, rotate-ccw, house, layers, panels-top-left, eye, eye-off
  - devices: lightbulb, lamp, power, play, pause, skip-back, skip-forward, volume-2, tv, speaker, door-open, door-closed, blinds, fan, thermometer, droplets, wind, lock, lock-open, zap, cpu, memory-stick, hard-drive, activity, clock, network, server
  - status: triangle-alert, circle-alert, circle-check, info, battery-low, wifi-off
  - editor: mouse-pointer-2, square-dashed, door-closed, app-window, box-select, move, rotate-3d, scaling, undo-2, redo-2, save, trash-2, arrow-up, arrow-down, arrow-left, corner-down-left, delete, keyboard, qr-code, shield-check, download, upload, history, file-archive, monitor, smartphone, tablet
- **Converter:** supports
  - `path` with M/m L/l H/h V/v C/c S/s Q/q T/t A/a Z/z
  - `circle`, `ellipse`, `rect` (rx), `line`, `polyline`, `polygon`
  - flattening tolerance 0.05 units

  Output is sorted by name, so it is deterministic.
- **Tests:**
  - xtask: `relative_and_absolute_paths_match`, `arc_flattens_within_tolerance`, `circle_is_closed`, `rect_with_rx_has_rounded_corners`
  - ui: `icons_gen_is_current` (runs the converter in check mode on the asset dir), `no_symbol_glyph_in_ui_sources` (part of glyphs.rs)
- **Accept:** a grep for the old glyph list finds nothing; panels show the new icons.

### Task 8.1.5 Motion (P8.1.5)
- **Files:** `ui/src/ds/motion.rs`, `ui/src/app/settings.rs` (`DevicePrefs.motion: MotionMode`, default `Subtle`)
- **Interfaces:**
  - `enum MotionMode { Subtle, Expressive, Reduced }`
  - `enum Anim { Fast, Std, Panel, Sheet, Fly }`
  - `fn anim(ctx, id: egui::Id, target: f32, kind: Anim) -> f32`
  - `fn anim_bool(ctx, id, on: bool, kind) -> f32`
  - `fn effective(mode, quality_level) -> MotionMode` (Low → Reduced)
- **Tests:**
  - `anim_reaches_target_after_duration`
  - `settled_anim_requests_no_repaint` (run passes past the duration; `ctx.has_requested_repaint()` is false)
  - `reduced_caps_duration`
  - `expressive_overshoots_less_than_8_percent`
- **Accept:** `idle` bench unchanged.

### Task 8.1.6 Layout and density (P8.1.6)
- **Files:** `ui/src/ds/layout.rs`
- **Interfaces:**
  - `Breakpoint::of(Vec2)`
  - `Density::of(kiosk: bool, bp: Breakpoint, touch_seen: bool)`
  - `fn columns(avail: f32, min: f32, gap: f32) -> (usize, f32)`
  - `fn row(ui, label: &str, help: Option<&str>, control: impl FnOnce(&mut Ui))` (wraps the control under the label below 520 px)
  - `fn touch(t: &Tokens, h: f32) -> f32` (max(h, 44) at Touch)
- **Tests:** `breakpoints_800x480_is_compact`, `phone_is_under_600`, `columns_fit_min_width`, `touch_density_raises_targets`

### Task 8.1.7 Input components (P8.1.7)
- **Files:** `ui/src/ds/widgets/*.rs`
- **Interfaces (each returns `egui::Response`; `.changed()` when the value changed):**
  - `Button::new(label).icon(Icon).kind(Primary|Secondary|Ghost|Danger).size(S|M|L).show(ui)`
  - `IconButton::new(Icon).glass().size(28|40|44).tooltip(&str).show(ui)`
  - `Segmented::new(id, &mut value, &[(V, &str)]).head(&str).show(ui)` and `SegmentedBar` (heads + separators, for the 3D bottom bar)
  - `Switch::new(&mut bool).show(ui)`
  - `Slider::new(&mut f32, range).style(Thin | BrightnessBar | Gradient(&[Color32])).suffix(&str).show(ui)`
  - `Stepper::new(&mut f32, step, range, fmt).show(ui)`
  - `TextField::new(&mut String).mono().password().placeholder(&str).show(ui)` (keeps the existing OSK focus hook)
  - `CodeInput::new(&mut [u8; 6]).show(ui)`
  - `Checkbox::new(&mut bool, label).show(ui)`
  - `SwatchRow::new(&mut Option<Color32>, &[Color32]).show(ui)`
- **Tests (headless, `ui/tests/ds_widgets.rs` with the existing helpers):**
  - `segmented_click_sets_value`
  - `switch_click_toggles`
  - `slider_drag_sets_value_and_does_not_orbit` (keeps the P5.F.4 guarantee)
  - `stepper_clamps`
  - `code_input_advances_and_backspaces`
  - `text_field_opens_osk_in_kiosk`
  - `touch_density_buttons_are_44`

### Task 8.1.8 Surface and data components (P8.1.8)
- **Files:** `ui/src/ds/{surfaces,data,nav}/*.rs`
- **Interfaces:**
  - `Card::new().show(ui, |ui| …)`, `Section::new(eyebrow).show(ui, |ui| …)`
  - `GlassPanel::new(id).rect(Rect).show(ctx, |ui| …)` (uses `BackdropTex`, D13/D14)
  - `FloatingBar`, `Popover::new(id, anchor).show`, `Sheet::new(id, &mut SheetState).show` (`SheetState { snap: Half | Full | Closed }`)
  - `Banner::new(kind, text).action(label)`, `Toast`, `DirtyBar::new(dirty).show(ctx) -> DirtyAction { None, Save, Discard }`
  - `EmptyState`, `Skeleton`, `Chip`, `Pill::new(text, status_color)`, `StatusDot`, `Avatar::new(initials)`, `KeyValueGrid`
  - `Sparkline::new(&[f32]).color(c).size(w, h)`
  - `AreaChart::new(id, &Series).band(true).dots(true).threshold(Some(v)).x_labels(&[..])`, where `Series { mean: &[f32], min: &[f32], max: &[f32], rev: u64 }`
  - `CellBar::new(pct, cells: 40)`, `Table::new(&[Col]).rows(n, |row, i| …)`, `KpiTile::new(label, Icon, value, unit).sub(..).spark(..).status(..)`
  - `NavRail`, `TabBar`, `Header`, `SideNav` (they take item slices and return the clicked id)
- **Tests:**
  - `area_chart_dot_mesh_is_cached_per_rev` (two passes, same rev → mesh rebuilt 0 times; tracked with a counter in debug builds)
  - `sheet_snaps_half_full_closed_by_drag`
  - `dirty_bar_returns_actions`
  - `table_columns_align_right_for_numeric`

### Task 8.1.9 Component gallery (P8.1.9)
- **Files:** `ui/src/ds/gallery.rs`, `app/src/args.rs` (`--gallery`), `web/src/lib.rs` (`?gallery=1`)
- **Content:** every component from 8.1.7 and 8.1.8 in default, hover, pressed, disabled and focused states; a theme picker (all six) and a motion picker; Desktop/Compact/Phone frames side by side.
- **Tests:** `gallery_renders_without_panic_in_all_themes` (headless pass per theme).

### Task 8.1.10 👁 Preview 1 (P8.1.10)
- Follow [docs/dev/preview.md](../../dev/preview.md): deploy, then start `--gallery` on the Mac; the iPhone opens `https://<hub>/?gallery=1`.
- Ask the owner (AskUserQuestion, options with ratings) about typography, icons, components, colours; record the answers in `docs/design/README.md` §10 "Preview log" and fix before moving on.

### Task 8.2.1 Scene cache (P8.2.1)
- **Files:**
  - `render/src/renderer.rs` (`scene_tex`, `present`, `scene_renders`)
  - `render/src/shaders/blit.wgsl`
  - `ui/src/app/shell.rs` (`FrameNeeds.scene`, D11/D12)
  - `app/src/bench.rs` + `args.rs` (`BenchScenario::UiAnim`, D24)
  - `budgets.toml` (`ui_frame_p95_ms`: zimaboard 8.3, pi5 16.7, pi4 16.7)
  - `xtask/src/budget.rs`
- **Interfaces:**
  - `Renderer::render(&mut self, gpu, camera) -> wgpu::CommandBuffer` (now always into `scene_tex`)
  - `Renderer::present(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView)`
  - `Renderer::scene_renders(&self) -> u64`
  - `Renderer::scene_view(&self) -> &wgpu::TextureView`
- **Tests:**
  - ui: `hover_does_not_render_scene`, `panel_open_does_not_render_scene_when_stage_static`, `camera_move_renders_scene`
  - render: `present_matches_direct_render` (offscreen; pixel diff ≤ 1)
  - bench: `ui_anim_renders_scene_once`
- **Accept:** `alloc_orbit` green; `cargo xtask bench --scenario ui-anim` locally; ZimaBoard numbers at P8.8.6.

### Task 8.2.2 Backdrop blur (P8.2.2)
- **Files:** `render/src/blur.rs`, `render/src/shaders/kawase.wgsl`, `render/src/quality.rs` (`backdrop_blur`), `ui/src/app/shell.rs` (register the texture, D13), `ui/src/ds/surfaces/glass.rs` (D14)
- **Tests:**
  - `blur_chain_runs_only_after_scene_frames` (counter)
  - `high_quality_enables_blur_medium_disables`
  - render snapshot `glass_blur_bench_house` (Metal + lavapipe sets)
  - `glass_falls_back_to_opaque_without_texture`
- **Accept:** the orbit budget holds with blur on at High (Mac report; ZimaBoard at P8.8.6).

### Task 8.2.3 Scene look v2 (P8.2.3)
- **Files:** `render/src/grid.rs` + `shaders/grid.wgsl` (D15), `shaders/walls.wgsl` (D16), `render/src/glow.rs` (theme `glow`), snapshot sets.
- **Tests:**
  - `grid_fades_to_zero_at_radius` (a shader maths unit test on the CPU mirror function)
  - `wall_side_is_premixed` (uniform values)
  - snapshots regenerated: `cargo test -p floorlight-render --features offscreen -- --ignored update`
- **Accept:** a visual compare of the demo house to `ref/3d.png` in the session; budgets hold.

### Task 8.2.4 3D overlays v2 (P8.2.4)
- **Files:** `ui/src/overlay/{mod,layout,climate,media,server,sensor,station}.rs` (callouts), `ui/src/app/shell.rs` (lamp markers, room labels)
- **Tests:** `mirrored_candidate_used_before_hiding`, `selected_lamp_has_accent_ring` (a shape inspection in the headless output), `room_label_shows_climate_sub_line`, and the existing overlap tests.

### Task 8.3.1 Navigation and pages (P8.3.1)
- **Files:** `ui/src/app/page.rs` (new, D9), `ui/src/ds/nav/*`, `ui/src/app/shell.rs` (layout: rail, header, page body), `ui/src/dashboard/mod.rs` (`Page` moved)
- **Tests:**
  - `rail_switches_pages`
  - `editor_item_hidden_for_viewer_and_kiosk`
  - `phone_shows_tab_bar_not_rail`
  - `compact_rail_is_56`
  - `theme_popover_switches_theme_live`
  - `leaving_editor_with_changes_asks`

### Task 8.3.2 3D view chrome (P8.3.2)
- **Files:** `ui/src/app/shell.rs` (title block, tool column, bottom bar, status text), `render/src/camera.rs` (`zoom_step(&mut self, dir: i8)`: factor 0.8/1.25 animated with `animate_to`; `face_north(&mut self)`: yaw → 0 animated)
- **Tests:**
  - `zoom_buttons_change_distance`
  - `north_sets_yaw_zero_after_animation`
  - `layers_popover_has_markers_roof_exploded_views_quality`
  - `bottom_bar_floor_selects_floor`
  - `walls_button_cycles_auto_high_low`

### Task 8.3.3 Identity and HA info (P8.3.3)
- **Files:**
  - `ha/src/client.rs` (keep `ha_version`)
  - `protocol/src/msg.rs` (`ServerMsg::HaInfo { version: Box<str>, entity_count: u32 }` appended; `Welcome` gains `device: Option<DeviceInfo>`, appended)
  - `core/src/replica.rs` (`ha_info()`, `this_device()`)
  - `app/src/settings` (`device_name`, D22)
  - `ui` header
- **Tests:**
  - `ha_version_reaches_replica` (mock HA reports "2026.11.0")
  - `welcome_carries_device`
  - `postcard_roundtrip_new_messages`
  - `header_shows_name_and_role`

### Task 8.3.4 Banners and HUD (P8.3.4)
- **Files:** `ui/src/hud.rs`
- **Tests:** the existing HUD tests adapted; `auth_failed_banner_links_settings_ha`.

### Task 8.3.5 👁 Preview 2 (P8.3.5)
- Demo vs `ref/3d.png` and `ref/3d-narrow.png`, the real house, the iPhone, at High and Medium. Questions: scene look, glass, chrome placement, tool column contents.

### Task 8.4.1 Panel frame v2 (P8.4.1)
- **Files:** `ui/src/panel.rs`, `ui/src/app/state.rs` (`kind_cycle(&self, current: ObjectId, dir: i8) -> Option<ObjectId>`: same kind, visible floors, sorted by floor then room name then object name)
- **Tests:**
  - `prev_next_cycles_same_kind_and_wraps`
  - `position_label_counts_kind`
  - `room_rows_list_bound_sensors_of_room_only`
  - `changed_ago_uses_last_changed`
  - `desktop_docks_left_and_shifts_stage` (the free rect starts at x ≥ 360)
  - `compact_uses_sheet`

### Task 8.4.2 Device panels (P8.4.2)
- **Files:** `ui/src/devices/{light,switch,contact,generic,cover,climate,fan,lock,trigger}.rs`
- **Tests:** the existing device tests pass after updating their selectors to the new widget labels; new `light_kelvin_range_from_attributes`.

### Task 8.4.3 Media panel (P8.4.3)
- **Files:** `ui/src/devices/media.rs`
- **Tests:** existing media, remote and group tests.

### Task 8.4.4 Floating card, station, server (P8.4.4)
- **Files:** `ui/src/overlay/{server,media,station}.rs`, `ui/src/profiles/hydronode.rs`, new `ui/src/info_card.rs`
- **Tests:** `callout_click_opens_card`, `hide_closes_card`, `open_dashboard_switches_page`.

### Task 8.5.1 Alerts (P8.5.1)
- **Files:** `core/src/alerts.rs` (D18), `protocol/src/msg.rs` (`ServerMsg::Alerts(Vec<Alert>)`, `Alert`, `Severity`, `AlertRule`), `app/src/config.rs` (`[alerts]` `open_min = 10`, `unavailable_min = 2`, `battery_pct = 15`), core host wiring, `replica.rs` (`alerts()`)
- **Tests:**
  - `door_open_longer_than_threshold_alerts`
  - `door_closed_clears`
  - `threshold_warn_and_crit`
  - `unavailable_after_2_min`
  - `battery_below_15`
  - `unchanged_list_sends_nothing`
  - `garage_cover_open_alerts`

### Task 8.5.2 Notifications UI (P8.5.2)
- **Files:** `ui/src/ds/nav/header.rs` (bell), new `ui/src/alerts_ui.rs`
- **Tests:** `bell_count_matches`, `click_alert_flies_to_object`, `threshold_alert_opens_dashboard`, `hide_is_local_until_key_changes`.

### Task 8.5.3 Command palette (P8.5.3)
- **Files:** `ui/src/search.rs` (index + scoring, D19), `ui/src/ds/nav/palette.rs`
- **Tests:**
  - `prefix_beats_subsequence`
  - `umlauts_fold` ("kuche" finds "Küche")
  - `room_ranks_before_entity_on_tie`
  - `enter_on_light_toggles`
  - `enter_on_room_flies`
  - `settings_page_result_navigates`
  - `ctrl_k_opens`
  - `index_rebuilds_on_house_rev_only`

### Task 8.6.1 Glances extensions (P8.6.1)
- **Files:** `sources/src/glances.rs` (D21), fixtures in `sources/tests/fixtures/glances/`
- **Tests:** `parse_network_picks_busiest_non_lo`, `parse_load`, `parse_uptime`, `parse_sensors_cpu_temp`, `parse_containers_uptime`, `parse_system_kind_line`.

### Task 8.6.2 Dashboard page v2 (P8.6.2)
- **Files:** `ui/src/dashboard/{mod,tiles,chart,metrics,setup}.rs`
- **Tests:** the existing dashboard tests adapted; `tiles_without_data_hidden`, `server_tabs_switch`, `thresholds_button_opens_setup`, `services_table_sorted_by_status_then_name`.

### Task 8.6.3 Settings page v2 (P8.6.3)
- **Files:** `ui/src/panels/{settings,hub_settings,devices,pairing}.rs` (D10)
- **Tests:**
  - `dirty_bar_appears_on_change`
  - `discard_restores`
  - `save_sends_settings`
  - `leaving_dirty_asks`
  - `every_pre_phase8_setting_present` (one list test over field names)
  - `alert_thresholds_admin_only`
  - `motion_setting_applies_live`

### Task 8.6.4 List page (P8.6.4)
- **Files:** `ui/src/lists.rs` (becomes the page body)
- **Tests:** existing list tests adapted; `show_in_3d_switches_page_and_opens_panel`, `unplaced_tab_lists_unbound`, `inline_switch_toggles`.

### Task 8.6.5 Pairing and first run (P8.6.5)
- **Files:** `hub/web/pair.html`, `hub/web/fonts/*.woff2` (converted from the vendored TTFs in `xtask web-build`), `hub/build.rs` (asset list), `ui/src/panels/pairing.rs`, new `ui/src/first_run.rs`
- **Tests:** `hub_serves_fonts_with_cache_headers`, `pair_page_contains_six_boxes_and_fallback_input`, `first_run_shows_three_paths_without_house_and_ha`.

### Task 8.6.6 👁 Preview 3 (P8.6.6)
- Demo vs `ref/dashboard*.png`, `ref/settings*.png`, `ref/pairing*.png`; panels for every kind; the bell and the palette; the real house; the iPhone pairing page.

### Task 8.7.1 Editor shell (P8.7.1)
- **Files:** `ui/src/editor/{mod,tools}.rs`, `ui/src/app/shell.rs` (editor layout)
- **Tests:** the existing editor tests adapted; `tool_rail_selects_tool`, `inspector_shows_selected_wall_fields`, `context_bar_view_switch_plan_3d_wall`, `save_shows_dirty_state`.

### Task 8.7.2 Editor forms and touch input (P8.7.2)
- **Files:** `ui/src/editor/{room_form,station_form,floors,triggers,picker,gizmo,elevation,symbols}.rs`, `ui/src/app/touch_ui.rs`, `ui/src/osk.rs`, the import dialog in `ui/src/app/shell.rs` (SH3D/RON/bundle import from P2.4.2)
- **Tests:** existing; `osk_keys_are_44_at_touch`, `pin_pad_layout_fits_800x480`.

### Task 8.7.3 👁 Preview 4 (P8.7.3)
- The editor in plan, 3D and wall views; the touch editor with PIN; the OSK at 800×480.

### Task 8.8.1 Phone layout (P8.8.1)
- **Files:** `ui/src/app/shell.rs`, `ui/src/panels/settings.rs` (list → detail), `ui/src/dashboard/mod.rs`, `ui/src/lists.rs`, `web/src/lib.rs` (D23)
- **Tests:** `phone_390x844_nothing_clipped` (all areas inside the screen rect), `settings_phone_navigates_list_to_detail`, `insets_shift_tab_bar`.

### Task 8.8.2 Kiosk and touch density (P8.8.2)
- **Tests:** `kiosk_800x480_nothing_clipped`, `all_interactive_rects_ge_44_at_touch` (iterate the egui widget rects from the headless output).

### Task 8.8.3 Motion pass (P8.8.3)
- **Tests:** `every_anim_kind_settles_to_idle` (panel, sheet, pill, switch, count-up, fly, stagger, pulse), `pulse_stops_after_3`, `quality_low_forces_reduced`.

### Task 8.8.4 Theme audit (P8.8.4)
- **Tests:** `contrast_all_themes_all_surfaces` (text, dim and faint on panel and card; status text on pill fill).

### Task 8.8.5 Strings, docs, screenshots (P8.8.5)
- Remove `style.rs`; `cargo xtask i18n` check; `docs/guide/*` paths ("Settings → …"); README screenshots from `--demo` (window captures only); `docs/architecture.md` gets a design-system section.

### Task 8.8.6 Performance verification (P8.8.6) · 🧪
- ZimaBoard: every scenario including `ui-anim` via `cargo xtask bench --venue zimaboard` (or the bench workflow by hand); Mac report; `web-size-check`; RSS. Write `docs/perf/redesign.md`. A miss goes to the owner with numbers (never loosen a budget).

### Task 8.8.7 👁 Preview 5 (P8.8.7)
- Everything, on every venue; the owner's go for the additions WP8.9–WP8.14 (design §11).

### Additions after preview 4 (owner, 2026-12-01)

Design [§11](../../design/README.md), ADRs 0044–0048, ADR 0031 addendum 21; decisions D27–D40 above. Same global constraints. **No new crate except `objc2-app-kit` and `objc2` for macOS** (addendum 21; both already in the tree through winit).

### Task 8.9.1 Wall end caps and clean wall lines (P8.9.1) · 👤
- **First:** ask the owner for the screenshot of the see-through corner (if it is not in the chat yet) and reproduce it in the demo with Walls Auto.
- **Files:** `house/src/walls.rs`, `house/src/edges.rs`, `house/tests/floors_edges.rs`, `render/tests/snapshots.rs` (D29)
- **Tests:** `mitre_has_end_cap`, `free_end_has_end_cap`, `cap_follows_wall_slot`; a snapshot `corner_low_high` (Metal + lavapipe).

### Task 8.9.2 Earlier cutaway (P8.9.2)
- **Files:** `render/src/views.rs`
- **Tests:** `cutaway_dot_lowers_wider_arc` (a wall at 90° to the eye direction drops; one at 110° stays); the existing cutaway tests are adapted.

### Task 8.9.3 Lifted floors and faded hidden markers (P8.9.3)
- **Files:** `render/src/views.rs` (D27, D28), `ui/src/overlay/{mod,lamps,callout,room}.rs` (alpha and scale per marker), `ui/src/app/state.rs` (revs)
- **Tests:** `all_floors_are_lifted`, `marker_under_upper_slab_is_hidden`, `marker_beside_upper_slab_is_not`, `hidden_marker_full_on_hover`, `exploded_uses_same_fade`; `alloc_orbit` stays green.

### Task 8.9.4 Right-side chrome (P8.9.4)
- **Files:** new `ui/src/floor_stack.rs` (D30), `ui/src/scene_chrome.rs` (walls and heatmap tools with popovers; the bottom bar removed), `ui/src/app/shell.rs`
- **Tests:** `floor_stack_selects_floor`, `floor_stack_all_and_exploded`, `walls_popover_sets_mode`, `heatmap_popover_sets_value`; the scene-chrome tests are adapted; `kiosk_800x480_nothing_clipped`, `phone_390x844_nothing_clipped`.

### Task 8.9.5 Halftone rooms and mini legend (P8.9.5)
- **Files:** `render/src/shaders/walls.wgsl`, `render/src/shaders/edges.wgsl`, `render/src/heat.rs` (the room outline line buffer), `ui/src/heat.rs` (D31, D32)
- **Tests:** snapshot `heat_halftone_two_rooms`; `legend_dots_one_per_room_with_value`, `legend_hidden_when_heatmap_off`, `legend_hover_highlights_room`.

### Task 8.9.6 Quality Ultra (P8.9.6) · 🧪
- **Files:** `render/src/{quality,ssao,renderer,shadow}.rs`, `render/src/shaders/{shadow,edges,blocks,walls}.wgsl`, new `render/src/shaders/ssao.wgsl`, `ui/src/panels/settings.rs`, `app/src/bench.rs` + `budgets.toml` (`orbit-ultra`, Mac venue) (D33)
- **Tests:** `ultra_preset_values`, `ultra_scale_capped_at_4096`, `auto_never_picks_ultra`, `ultra_hidden_on_web_and_kiosk`, `unknown_quality_falls_back_to_auto`; snapshot `ultra_demo` (Metal).
- **Measure:** `cargo xtask bench --scenario orbit-ultra` on the Mac (report-only venue, 1440×900 logical on Retina, see ADR 0045); the numbers go into `docs/perf/redesign.md` and to the owner if p95 > 16.7 ms.

### Task 8.10.1 Shape kit and mesh atlas (P8.10.1)
- **Files:** new `house/src/shapes.rs`, `house/src/presets.rs`, `house/src/parts.rs`, new `render/src/atlas.rs`, `render/src/scene.rs`, `render/src/pick.rs` (the AABB from the shape bounds) (D34)
- **Tests:** `rounded_box_is_closed_and_bounded`, `lathe_profile_revolves`, `extrude_l_outline`, `low_lod_has_fewer_triangles`, `atlas_ranges_fit_u16`; the existing render snapshots are unchanged or updated on purpose; `alloc_orbit` green.

### Task 8.10.2 Object drafts and gallery tab (P8.10.2)
- **Files:** `house/src/presets.rs` (draft ids `draft_*`, removed again in 8.10.4), `ui/src/ds/gallery.rs` (tab "Objects", one offscreen orbit per draft through the existing offscreen renderer)
- **Tests:** `gallery_objects_tab_lists_every_draft`; a snapshot per group.
- **Done (2026-12-01), deviations:** 30 drafts (2–5 per group). `PresetBox` gains `shape` and `turn` (`Up`, `AlongX`, `AlongY`; each maps the unit cube onto itself, so the pick box still bounds the part) and `Preset` a `group`; `kit_shapes()` now collects the kit shapes from the presets. The gallery's Objects page paints each draft as flat-shaded egui triangles from the same kit meshes (`ds::object_view`) instead of one offscreen orbit per draft: the offscreen renderer reads back synchronously and is test-only, so it cannot run in the browser. The real look is judged in the demo house at preview 5b. `--gallery-objects` / `?gallery=objects` open that page. Snapshots `drafts_<group>` (Metal; lavapipe with the other pending ones).

### Task 8.10.3 👁 Preview 5b: object drafts (P8.10.3)
- Mac High + Ultra, the web gallery, and the demo house furnished with drafts. Ask, with the question tool: one draft per group, detail level, edge lines.

### Task 8.10.4 Full catalogue (P8.10.4)
- **Files:** `house/src/model.rs` (`Object.look: Option<Box<str>>`, `#[serde(default)]`, for lamps, sensors and the server; ADR 0046), `house/src/presets.rs` (≈ 45 ids per design §11.3, the old-id map, the look table per kind), `ui/src/editor/tools.rs` (library groups), `app/assets/demo.house.ron`, `ui/i18n/{de,en}/main.ftl`
- **Tests:** `every_catalogue_id_builds_within_u16`, `old_preset_ids_map`, `catalogue_has_every_group`, `demo_house_loads_with_new_ids`, `look_must_match_kind`, `missing_look_uses_kind_default`, `old_build_ignores_look`.
- **Done (2026-12-01):** 52 ids (design §11.3), `presets::{CATALOGUE_IDS, catalogue, OLD_IDS, default_look, look_fits, looks_for}`; `preset()` resolves old and `draft_*` ids. Default looks: pendant, slim floor lamp, bloom table lamp, spot, temperature and motion sensor, contact, server; ceiling, LED strip and generic lamps, generic sensors and stations keep their own parts (an LED strip with a polyline always does). New `EditCommand::SetLook` (refuses a look of another group) and `edit::library_groups()`; the object form has a "Look" select. The thermostat stays a device preset (its dial is lit by the device) and is listed under Sensors. Extra tests: `set_look_checks_the_kind`, `library_groups_cover_the_catalogue`. The Metal snapshots with lamps changed on purpose (new looks); the lavapipe ones are regenerated with the others before P8.R.2.

### Task 8.11.1 Media pill (P8.11.1)
- **Files:** new `ui/src/media_bar.rs` (D35), `ui/src/devices/media.rs` (shared commands, `media_seek`), `ui/src/app/settings.rs` (`media_bar`, `media_pin`, `media_extra`), `ui/src/panels/settings.rs`, `app/src/bench.rs` (`ui-anim` playing case)
- **Tests:** `active_player_is_last_started`, `pinned_player_wins`, `tick_only_while_playing_and_visible`, `tick_off_when_dimmed`, `position_interpolates`, `seek_only_with_feature`, `group_popover_joins_and_unjoins`, `source_popover_selects`, `hidden_pill_frees_space`.
- **Done (2026-12-01), deviations:** the settings live in `DeviceSettings.media: MediaBarSettings { show, pin, extra }` (native `[media]`, web pairs `media_bar`, `media_pin`, `media_extra`), not in the `Copy` `DevicePrefs`; the settings page offers "show" and the pinned player (extra players are stored but have no editor yet). The seconds tick runs only while the shown player plays **with a known duration** (no seconds to show otherwise, e.g. live TV). `ui-anim` paints the pill in every frame (its cost is in the numbers); the 1-per-second rule is covered by the unit tests. The window check of the look was not possible (screen locked); it is part of preview 6.

### Task 8.11.2 Quick access pill (P8.11.2)
- **Files:** `protocol/src/msg.rs` (`HubSettings.quick`, `ServerMsg::QuickList`), `core/src/replica.rs`, `hub/src/fanout.rs`, `app/src/config.rs` (`hub.toml [quick]`, device `quick`), new `ui/src/quick_bar.rs` (D36), `ui/src/panels/{settings,hub_settings}.rs`, `ui/src/editor/picker.rs` (domain filter)
- **Tests:** `hub_settings_quick_round_trip`, `quick_list_reaches_viewer_and_controller`, `quick_list_resent_on_change`, `quick_device_override_hidden_and_list`, `quick_rejects_unsupported_domain`, `quick_max_10`, `toggle_chip_is_optimistic`, `select_chip_sets_option`, `run_chip_calls_service`.

- **Done (2026-12-01), deviations:** the list editor is a small shared one (`quick_bar::list_editor`: rows with remove, "Add …" select over the allowed entities) instead of the editor's picker. The core host sends `QuickList` with the themes (start and every hub settings change). The media pill moves left so both pills are centred as a pair while they fit; the right 96 px stay free for the floor stack.

### Task 8.12.1 Placement ghost (P8.12.1)
- **Files:** `ui/src/editor/{mod,tools}.rs` and `house/src/snap.rs` (the snap function the click uses), `ui/src/editor/symbols.rs` (D37)
- **Tests:** `ghost_follows_pointer_snapped`, `ghost_opening_snaps_to_nearest_wall`, `esc_drops_ghost`, `click_places_where_ghost_was`.
- **Done (2026-12-01), deviations:** `Editor::ghost()` and the click share `object_point` / `opening_at`; `house/src/snap.rs` was not touched (the object tool snaps to the grid, openings to the wall under the pointer, as before). The ghost is drawn in the plan view only; the 3D editor view has no hover placement today, so no 3D ghost there. Esc or a right click returns to the select tool.

### Task 8.12.2 macOS unified title bar (P8.12.2) · 👤
- **Spike first (≤ ½ day):** with the full-size content view and the taller title-bar container, check that egui still gets mouse-downs on the header's widgets (search, bell, avatar) and that AppKit does not start a window drag there. If AppKit takes them, keep the container only as wide as the traffic lights, or set `movableByWindowBackground = false` and drag only through `drag_window()`. Record the result in D38.
- **Files:** `Cargo.toml` + `crates/app/Cargo.toml` (`[target.'cfg(target_os = "macos")'.dependencies]` `objc2 = "=0.5.3"`, `objc2-app-kit = { version = "=0.2.2", default-features = false, features = [...] }`), new `app/src/macos_window.rs`, `app/src/shell.rs`, `ui/src/ds/nav/{rail,header}.rs` (D38)
- **Tests:** `header_drag_area_excludes_widgets`, `rail_head_reserves_traffic_lights_on_macos`, `no_inset_off_macos`.
- 👤 The owner checks the look, dragging, double-click zoom and fullscreen on the Mac.
- **Done (2026-12-01), spike result and deviations:** with the full-size content view the title-bar container would cover the whole width, so it is kept only 90 px wide and 56 px tall (D38's fallback); a hit test along the header (`FLOORLIGHT_TITLEBAR_PROBE=1` logs it) gives the close button at x = 30 and `WinitView` (egui) everywhere right of it, also at y = 10, so search, bell and the HA chip get their clicks. `movable_by_window_background` is off; the drag starts in the app's `MouseInput` handler (`Window::drag_window()` while AppKit's current event is the mouse-down), not from egui, from the header rects of the last frame (`HeaderOut::drag_at`, a fixed array, no heap). The buttons are laid out again on `Resized`, `Focused` and `Occluded`. AppKit's getters and frame setters are `unsafe` in objc2-app-kit 0.2, so `macos_window.rs` has the workspace's only `#[allow(unsafe_code)]`, on `TitleBar::layout` and the probe, with SAFETY notes. Extra tests: `breadcrumb_leaves_the_traffic_lights_free`, `lights_are_centred_on_the_header_row`, `double_click_needs_two_close_presses`. In the rail head the separator stops at 56 px and the header's bottom line continues across the rail, so the top row reads as one bar.

### Task 8.12.3 Pairing polish (P8.12.3)
- **Files:** `ui/src/panels/devices.rs`, `ui/src/ds/nav/rail.rs` (connection popover entry), `ui/src/search.rs` (palette action)
- **Tests:** `countdown_ticks_only_while_code_shown`, `copy_puts_code_on_clipboard`, `pair_entry_admin_only`.
- **Done (2026-12-01), deviations:** the connection dot in the rail is now clickable and opens a small popover (state line; "Pair a device" for admins). "Pair a device" (popover and palette, `search::Target::PairDevice`) opens Settings → Devices, where the role is picked, rather than issuing a code of a fixed role. The code shows a copy button (new Lucide icon `copy`), a 200-px expiry bar (accent, `warn` below 20 %) and a live m:ss; the repaint is asked for at the next whole second only while a valid code shows (`devices::next_tick`). `devices-code-valid` became `devices-code-for` (the minutes moved into the countdown). The look is checked at preview 6 (the demo has no hub, so no codes).

### Task 8.13.1 Hub add-on mode (P8.13.1)
- **Spike first (≤ ½ day):** in a throwaway HA OS VM or the owner's HA (with the owner's OK), check whether the Supervisor token may call `config/auth/list`. Record the result in ADR 0048 as an addendum.
- **Files:** new `app/src/addon.rs` (D39), `app/src/paths.rs`, `app/src/config.rs`, `ha` (the token as the access token is already supported), `testkit` (a mock Supervisor WebSocket path)
- **Tests:** `addon_mode_uses_supervisor_ws`, `addon_paths_under_data`, `admin_list_cached`, `admin_users_fallback`.
- **Done (2026-12-01), deviations:** the spike against a real HA OS is still open (it needs the owner's HA or a VM, and the owner's OK); both paths are built, so the result only decides which one is used. `floorlight_ha::Input::AuthList` sends `config/auth/list` and maps users to `HaUser { id, admin }` (owner or `system-admin`, system users left out). `floorlight_hub::roles::IngressRoles` caches the admins for 5 minutes, adds the `admin_users` option, and after a refusal asks again only after the TTL. `app/src/addon.rs`: `AddonEnv::detect` (from `SUPERVISOR_TOKEN`), `/data/options.json` (`log_level`, `web`, `direct_port`, `admin_users`), `Paths::with_root("/data")`; the add-on always runs `--role hub`, and with `direct_port` off the hub port binds to 127.0.0.1 only. The mock HA already accepts any WebSocket path, so the testkit needed no change; `addon_connects_through_supervisor_path` checks the session. Feeding the list into the ingress sessions is P8.13.2. Extra tests: `auth_list_maps_admins`, `options_parse_with_defaults`.

### Task 8.13.2 Ingress listener and auth (P8.13.2)
- **Files:** new `hub/src/server/ingress.rs`, `hub/src/server/mod.rs`, `hub/src/roles.rs`
- **Tests:** `ingress_rejects_other_peers`, `ingress_maps_admin_and_user`, `ingress_paths_are_prefixed`, `ingress_websocket_upgrades`, `direct_port_still_requires_pairing`.
- **Done (2026-12-01), deviations:** no axum middleware and no `IngressRoles` lookup in the server: every ingress handler asks the I/O loop through `HubEvent::IngressRole { user, reply }`, and the I/O loop owns `IngressRoles` (it fetches `config/auth/list` on its tick, only while HA is connected). The proxy strips its prefix, so the router serves plain paths and the page gets `<base href="<X-Ingress-Path>/">` (`server::ingress_index`; a prefix with anything but path characters is ignored, as it lands in the HTML). Ingress sessions use `INGRESS_DEVICE` (no registry entry, not revocable from the device list), count as neither secure nor local, and skip the same-origin check (the page runs on HA's origin; HA's own session cookie guards the proxy). `/pair` and `/local/code` do not exist on 7421. The listener binds `0.0.0.0:7421` and refuses every peer but `172.30.32.2`. Extra: the mock HA answers `config/auth/list` (`Scenario.auth_list`, empty = refused), and `tests/addon_ingress.rs` checks the roles end to end.

### Task 8.13.3 Web client under ingress (P8.13.3)
- **Files:** `web/src/lib.rs` (base-URL builder, `localStorage` house cache), `crates/web/index.html` (relative asset URLs)
- **Tests:** `relative_urls_under_prefix`, `cached_house_shows_before_connect`; wasm check.
- **Done (2026-12-01), deviations:** the pure parts live in `web/src/bridge.rs` (native tests): `ws_url(protocol, host, pathname)`, `base_path`, `page_url` (the page's directory is `/` on the hub's port and the ingress prefix in HA, so `ws`, `auth` and `pair` stay below it), `cached_house` and `should_cache` (≤ 1 MiB; `localStorage` item `floorlight.house`, written on every `House` from the hub, read at start with rev 0 so the hub's house replaces it). `index.html`, the manifest (`start_url`/`scope` `.`, relative icons) and the service worker (paths relative to its scope) no longer use absolute paths. The hub's ingress page also carries `<base href>` (P8.13.2). A browser check through an ingress-like proxy is part of P8.13.4.

### Task 8.13.4 Image, add-on repo and docs (P8.13.4) · 👤
- **Files:** new `deploy/addon/Dockerfile`, `.github/workflows/release.yml` (D40), `docs/guide/home-assistant-addon.md`; the new repo `TexhFexLabs/floorlight-ha` (`repository.yaml`, `floorlight/config.yaml`, `DOCS.md`, `icon.png`, `logo.png`, `translations/{de,en}.yaml`).
- **Check:** `docker run` with a mock Supervisor from the testkit; the panel loads through a local ingress-like proxy.
- 👤 **Ask the owner before** creating the public repo and the public GHCR package. Then the owner installs the add-on on HA OS and tests the panel (Mac, iPhone HA app, Nabu Casa; admin and non-admin user).
- **Done in the repo (2026-12-01), open parts:** `deploy/addon/Dockerfile` (no RUN step, binary copied per `TARGETARCH`), the release job `addon` (downloads the Linux tarballs from the draft, `docker buildx build --push` per arch with the runner's docker; no new actions), `docs/guide/home-assistant-addon.md`, and the add-on repo's content as a template in `deploy/addon/repo/` (`repository.yaml`, `floorlight/{config.yaml,DOCS.md,icon.png,logo.png,translations/{de,en}.yaml}`; icon and logo are the app icon resized). **Not done yet:** creating the public repo `TexhFexLabs/floorlight-ha` and the public GHCR packages (owner's OK pending), and the local `docker run` check with an ingress-like proxy (it needs a Linux release binary with the web client; it runs with the first RC image, P8.R.3). The to-do stays ☐ until the repo exists.
- **Repo created (2026-12-01, evening):** `TexhFexLabs/floorlight-ha` is public with the template's content (store slug `4ddba393_floorlight`), and the GHCR packages `floorlight-addon-{amd64,aarch64}` are public. The to-do is ☑; the `docker run` + proxy check and the HA OS install move to P8.R.3/P8.R.4 (they need the first RC image).

### Task 8.14.1 Strings and docs (P8.14.1)
- `cargo xtask i18n`; `docs/guide/*`; README screenshots from `--demo`; `docs/architecture.md` (shape kit, add-on mode).
- **Done (2026-12-01):** there is no `xtask i18n` (the DE/EN key parity is a UI test, green); every new key exists in both languages. `docs/guide/hub-and-web.md` (pairing entries, copy, countdown), `docs/guide/home-assistant-addon.md` (P8.13.4), `docs/architecture.md` (shape kit, Ultra, add-on mode), README `docs/img/3d.png` from `--demo` (window capture with the macOS title bar, media and quick pills). Seen in the capture: a quick chip was clipped at the pill's edge; fixed: `quick_bar::fit_width` ends the pill after the last whole chip and the rest scroll in (`pill_ends_after_the_last_whole_chip`).

### Task 8.14.2 Performance of the additions (P8.14.2) · 🧪
- ZimaBoard: every scenario with the furnished demo house plus `ui-anim` playing; Mac `orbit-ultra`; `web-size-check`; RSS. Appended to `docs/perf/redesign.md`. A miss goes to the owner with numbers.
- Before it (owner, preview 5): bring `ui-anim` on the ZimaBoard to ≤ 8.3 ms p95 without a visible change. Start from the bench's `ui_cpu_p95_ms` split (egui CPU vs blit + GPU); candidates: egui shadow tessellation of glass panels, the scene-cache blit, the panel's text layout.
- **Done (2026-12-01), budget miss reported:** every budget holds on the ZimaBoard with `bench.ron` and the demo house, except `ui-anim` (p95 9.1–9.4 ms, 12.9 in earlier runs). The bench workflow samples the GPU clock and takes a list of houses; new knobs `noblit`, `noegui`, `nopanel`. Cause: the i915 governor keeps the HD 500 at 150–450 MHz during UI-only frames (700 in orbit); a second blit costs +0.5 ms and a texture copy as much as the blit, so no code cost is left to cut. Options A–C are in `docs/perf/redesign.md`; the question goes to the owner in the phase 8 PR. The texture-copy present was tried and removed.

### Task 8.14.3 👁 Preview 6 (P8.14.3)
- Everything from WP8.9–WP8.13 on every venue, including the HA panel. Tune `CUTAWAY_DOT` and `ALL_FLOORS_GAP_M` live with the owner. The owner's go for the review.

### Task 8.R.1 Phase review (P8.R.1)
- Mode B with this plan, the spec (incl. §11) and ADRs 0040–0048; the report goes to `docs/reviews/phase-8.md`; fixes on the branch.

### WP8.F Follow-ups from the owner's answers in PR #56 (2026-12-02)
Order: 8.F.8 → 8.F.2 → 8.F.1 → 8.F.3 → 8.F.4 → 8.F.6 → 8.F.5 → 8.F.7 → 8.F.9. Each test-first on `wp/8-redesign`, `.superpowers/check.sh` before every commit, push after each to-do (CI runs on PR #56).
- **8.F.1** `docs/decisions/0050-ui-anim-budget-on-low-power-igpus.md` (supersedes the `ui-anim` line of ADR 0042; refers to ADR 0049's adapter class and the GPU-clock measurements in `docs/perf/redesign.md`). `budgets.toml`: a separate `ui-anim` limit for the low-power iGPU class (16.7 ms) next to 8.3 ms; `xtask/src/budget.rs` picks it by the report's adapter (the bench report has the adapter name; reuse the ADR 0049 classifier). Test in `budget.rs`: ZimaBoard report 9.4 ms passes, a non-low-power adapter at 9.4 ms fails.
- **8.F.2** the protocol version constant in `crates/protocol` (search `PROTOCOL_VERSION`/`version` in `Hello`/`Welcome`) 1 → 2; the hub's refusal and the client's message on a mismatch exist already (check, else add); tests for both directions. ADR addendum or CHANGELOG line that phase 8 changed the wire format.
- **8.F.3** review M1 (`crates/app/src/config.rs` `QuickConfig`, `HubConfig::apply`, `refs`): store `"<source>:<id>"` (plain id = source 0 for old files); test with a source-1 entry.
- **8.F.4** review M2 (`navigate_to` in `crates/ui/src/app/shell.rs`: Settings→Settings sets only the tab) and M3 (`HubSettingsPanel::sync` keeps a draft that differs from the old base; `is_dirty` covers it); flow tests in `crates/ui/tests/settings_v2.rs`.
- **8.F.5** review M5: extend `crates/app/tests/alloc_orbit.rs` with glass regions + `blur_backdrop` and a few UI-only frames (`present` without `render`).
- **8.F.6** review M6: do **not** change `controls_enabled()` (it greys the scene and gates panels); add a role check for the command paths (quick chips, media pill, info-card actions, `send_command` refuses for `Role::Viewer` without an optimistic flip) and show them disabled; flow test with `Role::Viewer`.
- **8.F.7** ADR 0040 addendum: the windows of review M7 are legacy and exempt until rewritten.
- **8.F.8** `crates/app/Cargo.toml` `[package.metadata.deb]`: for the arm64 build set `depends` explicitly (`libc6 (>= 2.31)`), e.g. a cargo-deb variant used by `release.yml` for aarch64, or `--deb-depends`-style override in the job; check the control file of the built `.deb`.
- **8.F.9** bump `1.0.0-rc.N` (Cargo.toml + `deploy/addon/repo/floorlight/config.yaml`), tag, release run green, copy the version to `TexhFexLabs/floorlight-ha`, update the add-on on the owner's HA (`~/.config/floorlight-dev/ha-test-access.md (owner-local, not in the repo)`; logs via `curl -H "Authorization: Bearer $HA_TOKEN" http://<HA>:8123/api/hassio/addons/4ddba393_floorlight/logs`), re-run the Mac pairing check (`/tmp/rc4`-style own XDG dirs) and the couch spot, update PR #56's body (questions answered, new RC), comment on the PR, stop for the owner's go.
- **Done (2026-12-02):** P8.F.1–P8.F.8 committed test-first. rc.6 (release green; the arm64 `.deb` now says `Depends: libc6 (>= 2.31)`, checked by the job) installed on the owner's HA by a store update. The re-check found: the rc.5 Mac client against the rc.6 hub shows "The hub speaks another protocol version … Update floorlight …" and stops (the refusal works); but a web panel left open across an add-on update would show the same message, although a page reload is all it needs → the web client reloads once on a mismatch (guard: once a minute, `sessionStorage`; 3e72717). rc.7 carries it; installed the same way, the add-on log shows add-on mode, HA connected, the panel roles, and the Mac app (the rc.7 binary from the draft, own XDG dirs) reconnected with its pairing. The couch spot was switched off and on from the rc.6 app with the state checked in HA (left as found). One CI run failed on `bench_idle_live` (6 frames in 5 s at 17 % CPU on the runner; 4 frames locally, 3 runs); the next run on 3e72717 was green.

### WP8.G Feedback on rc.7 in the HA panel (owner, 2026-12-02 late morning)
Order: 8.G.1 → 8.G.2 → 8.G.3 → 8.G.4 → 8.G.5 → 8.G.6, test-first on `wp/8-redesign`, push after each.
- **8.G.1** `crates/app/src/artwork.rs` `http_base`: keep the path before `/websocket` / `/api/websocket` (`ws://supervisor/core/websocket` → `http://supervisor/core`); the picture path `/api/media_player_proxy/…` is appended. Test cases for HA, Nabu Casa and the Supervisor URL. The add-on log showed `artwork not available … http status: 403`.
- **8.G.2** `crates/ui/src/media_bar.rs`: `MediaBar.seek_anchor: Option<SeekAnchor { id, pos_s, at_s, base_updated }>`, set when the pill sends `media_seek`; `position_s` takes it while the state's `media_position_updated_at` is not newer than `base_updated` (and the anchor is under 30 s old); cleared on a newer update or another player. Tests: anchor wins after a seek, HA's newer update wins.
- **8.G.3** `HubSettings.addon: bool` (appended; protocol stays 2, RCs are test builds), set by the hub in add-on mode (`crates/app/src/addon.rs`). The HA tab shows a status card "Connected through Home Assistant (add-on)" with version and entity count, and hides the sign-in and access sections. Fluent keys DE/EN. Flow test in `crates/ui/tests/settings_v2.rs`.
- **8.G.4** `EntityInfo.platform: Option<Box<str>>` from the entity registry (`crates/ha/src/client.rs`), shown in the picker row ("Sonos", "Alexa Devices"; the integration domain prettified). Sort: within one name match, a `media_player` whose platform is a voice assistant twin (`alexa_devices`, `alexa_media`, `google_assistant_sdk`) goes after the others. Test in `crates/ui` picker, registry parsing test in `crates/ha`.
- **8.G.5** `ClientMsg::GetDeviceControls { of: EntityRef }` (allowed for every role, read-only) → `ServerMsg::DeviceControls { of, controls: Vec<DeviceControl { id, name, kind: Number { min, max, step } | Switch | Select { options } }> }`; the core host answers from the entity registry (same device id, `entity_category: config`, not hidden or disabled; `number`, `switch`, `select`). The player panel asks once when it opens, shows a collapsed "Sound" row; expanded: sliders (`number.set_value`, throttled like volume, final value sent), switches (`switch.turn_on/off`, optimistic), selects (`select.select_option`). A viewer sees them disabled (M6). Tests: registry filter in `crates/ha` (mock HA), role rule in `crates/hub/src/roles.rs`, panel flow test with a mocked `DeviceControls`.
- **8.G.6** `1.0.0-rc.8`, tag, release, `floorlight-ha`, add-on update on the owner's HA, logs (artwork fetch OK, no 403), Mac client; the owner tests seek, cover art and the Sound section on the Arc (`media_player.fernseher`). PR #56 body and comment.
- **Done (2026-12-02):** 8.G.1–8.G.5 test-first; rc.8 on the owner's HA. The owner's Supervisor log then showed two more things: every add-on stop/update ended in `exit code 137` (the hub as PID 1 ignored SIGTERM) → 8.G.7, signal handler, process test; and "No changelog found" in HA's update dialog → 8.G.8, `CHANGELOG.md` in the add-on repo. rc.9 installed: a restart from the Supervisor logs "stop signal; the hub ends" and stops in 0.05 s, no 137. No 403 for cover art since rc.8 (the player was on the TV input during the check, which has no picture). The Sound section and seek were tested against the mock HA only (the Arc is the owner's to control).

### Task 8.R.2 PR, CI, merge (P8.R.2)
- `gh pr create --base main --head wp/8-redesign` (template checklist, to-do IDs, screenshots, the 👤 checkpoint list). Fix red CI; merge when green.
- Before the PR: regenerate the **lavapipe** render snapshots (`cargo xtask docker-test` with `UPDATE_SNAPSHOTS=1`); the Metal ones were regenerated during the previews.

### Task 8.R.3 Release candidate (P8.R.3)
- **Ask the owner in the chat** for the OK to push the tag (outward-facing). Then:
  - `.github/workflows/release.yml`: accept `v*-rc.*` and create the draft with `--prerelease`
  - the add-on image job tags `1.0.0-rc.1`
  - push the add-on repo's `version`
- **Check:** `gh release view v1.0.0-rc.1` lists the `.deb` (amd64, arm64), the tarballs and the macOS zip; `docker pull ghcr.io/texhfexlabs/floorlight-addon-amd64:1.0.0-rc.1` works without login.

- **Done (2026-12-02):** `v1.0.0-rc.1` already existed (the release workflow's test tag of 2026-11-30, a draft; left alone), so the RCs started at rc.2. rc.2: the new image check found that `ubuntu-latest` builds the amd64 binary against glibc 2.43 (it loaded neither in the image nor on Debian) → both Linux targets build with `cross`. rc.3: a broken trust-store check in the job (`test -s` on a pipe). **rc.4 complete** (draft pre-release with tarballs, `.deb`s, macOS zip; images `floorlight-addon-{amd64,aarch64}:1.0.0-rc.4`, anonymous pull checked; one GHCR push hiccup re-run). Known: the arm64 `.deb` has no `Depends` (dpkg-shlibdeps cannot see the arm64 libc on the amd64 runner).

### Task 8.R.4 👤 Owner acceptance: clean install (P8.R.4) · hard wait
- **Write first:**
  - `docs/guide/clean-slate.md`. **ZimaBoard:**
    - `pkill -f 'floorlight --role hub'`
    - `rm ~/.local/bin/floorlight`
    - `rm -rf ~/.config/floorlight ~/.local/share/floorlight ~/.cache/floorlight ~/floorlight-src`
    - the CI runner and its work dir stay
    - check with `pgrep -fa floorlight` and `ls ~/.config/floorlight`
  - `docs/guide/clean-slate.md`. **Mac:**
    - quit the app
    - `rm -rf /Applications/floorlight.app`
    - remove the config, data and cache dirs that `crates/app/src/paths.rs` uses on macOS (list the exact paths from the code)
    - delete the keyring items (`security delete-generic-password -s floorlight …` for every service name the code uses)
    - check with `ls` and `security find-generic-password`
  - `docs/guide/home-assistant-addon.md`, five steps with screenshots of the HA dialogs:
    1. Settings → Add-ons → Add-on store → ⋮ → Repositories → paste `https://github.com/TexhFexLabs/floorlight-ha`
    2. floorlight → Install
    3. Start (with "Show in sidebar" on)
    4. open "floorlight" in the sidebar
    5. on the first-run page: "Draw a new house" or "Import a house"

    Plus a "Connect the Mac app" section: in the panel, Settings → Devices → New code (role admin) → copy; on the Mac, first start → "Connect to a hub" → `<HA host IP>:7420` → enter the code → check the fingerprint.
- **Then** send the owner a German checklist in the chat and wait. Fixes go on `wp/8-rc-fixes` (test-first, PR, CI, merge), then `-rc.N+1`, until the owner's go.
- After the go: P6.5.3 (release 1.0.0; the owner switches the repo to public).
- **Done by Claude (2026-12-02, owner decision 2026-12-01 evening):** `docs/guide/clean-slate.md` written (the session does not wipe the owner's machines). rc.4 from the public repository on the owner's HA OS (amd64): store reload → install → `ingress_panel` on → start; the log shows add-on mode, the Supervisor connection, the HA user list (2 users) and the first-start admin code. The Mac app (the rc.4 binary from the draft, own XDG dirs so the owner's client setup stays) paired to `<HA host>:7420` with `floorlight pair` and the fingerprint. **Found and fixed:** (1) a connected admin with no house saw only an empty grid (the first-run page needed a missing connection) → "Set up your house" with Draw/Import (5cc524b, flow test); (2) "Import a house" refused `.ron` (only Sweet Home 3D was wired) → `.ron` import (91cd723). With those: a house imported through the file dialog and saved by the add-on to `/data`, the couch spot switched on and off from the app (HA state checked). rc.5 carries both fixes. Not checked: the panel in a browser (it needs the owner's HA login; the hub side of ingress is covered by `tests/addon_ingress.rs`).

## Order

8.0.2 → 8.1.1 → 8.1.2 → 8.1.3 → 8.1.4 → 8.1.5 → 8.1.6 → 8.1.7 → 8.1.8 → 8.1.9 → **👁 8.1.10**
→ 8.2.1 → 8.2.2 → 8.2.3 → 8.3.3 → 8.3.1 → 8.3.2 → 8.2.4 → 8.3.4 → **👁 8.3.5**
→ 8.4.1 → 8.4.2 → 8.4.3 → 8.4.4 → 8.5.1 → 8.5.2 → 8.5.3 → 8.6.1 → 8.6.2 → 8.6.3 → 8.6.4 → 8.6.5 → **👁 8.6.6**
→ 8.7.1 → 8.7.2 → **👁 8.7.3**
→ 8.8.1 → 8.8.2 → 8.8.3 → 8.8.4 → 8.8.5 → 8.8.6 → **👁 8.8.7**
→ 8.9.1 → 8.9.2 → 8.9.3 → 8.9.4 → 8.9.5 → 8.9.6
→ 8.10.1 → 8.10.2 → **👁 8.10.3** → 8.10.4
→ 8.11.1 → 8.11.2 → 8.12.1 → 8.12.2 → 8.12.3
→ 8.13.1 → 8.13.2 → 8.13.3 → 8.13.4
→ 8.14.1 → 8.14.2 → 👁 8.14.3 (self-check) → 8.R.1 → 8.R.3 (RC) → 8.R.4 (Claude installs the RC on the owner's HA) → **8.R.2 PR, CI green, not merged: the final stop** → owner's go → merge → P6.5.3 release

Owner, 2026-12-01 (evening): the session runs to the end without the owner; the order of 8.R.2–8.R.4 changed so that the PR is opened last, once an RC works from the add-on button on the owner's HA. Before 8.R.3 the workspace version becomes `1.0.0-rc.1` (the release workflow checks the tag against it) and `release.yml` accepts `v*-rc.*` as a pre-release; the add-on repo's `floorlight/config.yaml` `version` follows each RC (source of truth: `deploy/addon/repo/`, copied to `TexhFexLabs/floorlight-ha` on every RC). GHCR: the packages `floorlight-addon-amd64` and `floorlight-addon-aarch64` exist since 2026-12-01 (a `placeholder` tag), are **public** (anonymous pull checked), and give `TexhFexLabs/floorlight` Actions write access, so the release job pushes the RC images with its `GITHUB_TOKEN`; the org allows public packages. Nothing for the owner left there.

The protocol changes (8.3.3) come before the first preview that needs them; 8.5.1 comes before 8.6.6. 8.9.1 waits for the owner's corner screenshot only for its check, not for the cap code; 8.13.4 waits for the owner's OK to create the public repo, so 8.14.1–8.14.2 may run before it.

## Review focus

1. **An old config after the upgrade:** a `hub.toml` naming "Blueprint dark", a user theme file without the new keys, an old `.floorlight` bundle. All of them load, migrate once and look right.
   - Tests: 8.1.1 `old_blueprint_setting_migrates`, `missing_optional_keys_are_derived`; add `old_bundle_with_blueprint_imports` to 8.1.1.
2. **Idle after interaction:** hovering, opening the palette, closing a sheet, a finished camera fly. Afterwards 0 frames and no scene render.
   - Tests: 8.1.5, 8.2.1, 8.8.3; add `palette_close_then_idle` to 8.5.3.
3. **Resizing across breakpoints while a panel or sheet is open** (window drag on the Mac, iPhone rotation): no lost state, no element off screen.
   - Add `resize_desktop_to_phone_keeps_panel_open_as_sheet` to 8.4.1.
4. **A client and a hub from different commits during previews:** must not happen. `docs/dev/preview.md` deploys both, and the existing hub version mismatch line must show if it does.
   - Add `version_mismatch_banner_visible_in_new_header` to 8.3.3.
5. **Blur at quality High with a window larger than 4096 px or a render scale below 1:** the chain stays within ADR 0035 and matches the scaled scene.
   - Add `blur_chain_respects_texture_cap_and_scale` to 8.2.2.
