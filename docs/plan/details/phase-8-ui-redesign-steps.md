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
- Everything, on every venue; the owner's go for the review.

### Task 8.R.1 Phase review (P8.R.1)
- Mode B with this plan, the spec and ADRs 0040–0043; the report goes to `docs/reviews/phase-8.md`; fixes on the branch.

### Task 8.R.2 PR, CI, merge (P8.R.2)
- `gh pr create --base main --head wp/8-redesign` (template checklist, to-do IDs, screenshots, the 👤 checkpoint list). Fix red CI; merge when green. Then P6.5.3.

## Order

8.0.2 → 8.1.1 → 8.1.2 → 8.1.3 → 8.1.4 → 8.1.5 → 8.1.6 → 8.1.7 → 8.1.8 → 8.1.9 → **👁 8.1.10**
→ 8.2.1 → 8.2.2 → 8.2.3 → 8.3.3 → 8.3.1 → 8.3.2 → 8.2.4 → 8.3.4 → **👁 8.3.5**
→ 8.4.1 → 8.4.2 → 8.4.3 → 8.4.4 → 8.5.1 → 8.5.2 → 8.5.3 → 8.6.1 → 8.6.2 → 8.6.3 → 8.6.4 → 8.6.5 → **👁 8.6.6**
→ 8.7.1 → 8.7.2 → **👁 8.7.3**
→ 8.8.1 → 8.8.2 → 8.8.3 → 8.8.4 → 8.8.5 → 8.8.6 → **👁 8.8.7** → 8.R.1 → 8.R.2

The protocol changes (8.3.3) come before the first preview that needs them; 8.5.1 comes before 8.6.6.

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
