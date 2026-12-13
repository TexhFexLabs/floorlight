# 0056. Themes v3: Neon, Fjord, Sand, and the theme per device
- Status: Accepted (owner decision, 2026-12-05: the three new themes, edge glow for Neon at High/Ultra only, the theme as part of the device profile)
- Date: 2026-12-05
- Decided by: Owner (theme set, glow only at High/Ultra, theme per device); Claude (values within the contrast rules, wire format, fallback order)
- Supersedes: the theme-set line of [0041](0041-themes-v2.md) (six built-ins). Extends [0054](0054-device-profiles.md) (device profiles) and [0055](0055-protocol-4.md) (protocol 4), which announced the theme payload change.

## Context
1.1 had one hub-wide theme choice (`theme`, `theme_dark`, `theme_light` in `hub.toml`) and sent clients exactly two palettes. 1.2.0 makes every screen a device with its own settings (ADR 0054); the owner wants the theme picked on a device to stay on that device, and three new themes from the candidates sheet (`docs/design/v1.2/themes-candidates.html`): **Neon** (dark), **Fjord** (dark) and **Sand** (light). Raster, Moos and Nebel were not picked.

## Decision
- [O] **Nine built-in themes**: Obsidian, Papier (the defaults, first), Graphit Lime, Terminal, Ember, Blueprint Nacht, **Neon**, **Fjord**, **Sand**. Files in `crates/app/themes/`, same format and rules as ADR 0041.
- [C] **Values** are the candidate sheet's entries `neon`, `fjord`, `sand` (all 19 colour keys; the sheet's `bg` is `background`). `outdoor_floor` is the ADR 0051 derivation from `floor`, written into the file like every built-in.
- [C] **Contrast nudges** (every built-in keeps `dim` ≥ 4.5:1 and `faint` ≥ 3:1 on `panel`, `card` and `surface`, ADR 0041):
  - Fjord `faint` `#5f6c7c` → `#647180` (was 2.89:1 on `card`);
  - Sand `faint` `#a3978b` → `#8f8479` (was 2.43:1 on `card`).
  - Neon needs none; every `dim` passes as given. The files carry the nudged values (with the candidate value in a comment), so the file is what the screen shows.
- [O] **Preview P10.4.2 changes** (owner, 2026-12-05): Neon `wall` `#7d6cff` → `#4a3d9c` (darker, so the cyan edges and later the glow carry the look); Sand gets its own glass tint `glass = "#fbf8f3db"` (the panel at 0.86 instead of the light default 0.72), so the scene behind does not grey its pills. Fjord and the nudges stay.
- [C] **`glass`** is an optional theme colour with alpha (`#rrggbbaa`): the tint over blurred glass. It travels as a named extra colour (`ThemePalette::extra`, ADR 0051), so it needs no protocol change; themes without it keep the derived tint (dark 0.55, light 0.72 of `panel`).
- [O] **Edge glow**: a theme file may set `edge_glow` (top-level key, 0–1, default 0). Neon sets `0.5` (owner at the P10.4.3 preview: 0.8 was too strong, the edges went white). It is drawn only at quality High and Ultra (P10.4.3, see addendum 1); since addendum 2 only at Ultra.
- [C] **Wire format** (protocol 4, still unreleased, so no version bump): `ThemeSpec { palettes, default_mode, default_dark, default_light }` replaces `{ mode, dark, light, available }`. `palettes` holds every built-in and user theme (built-in defaults first); the defaults are the admin defaults (`hub.toml` `[device_defaults]`, ADR 0054), already resolved by the core host to names that exist with the right base.
- [O] **The theme is part of the device profile**: `theme_mode`, `theme_dark`, `theme_light` (`FieldKey::ThemeMode/ThemeDark/ThemeLight`) are device fields with an admin default and an optional lock. The client keeps them in `DeviceSettings.theme` (`ThemeChoice`) and in its local start cache (`config.toml` `[device]` / browser settings), so the first palette after a start is already this device's.
- [C] **Picking** (`ThemeSpec::pick`, `app::theme::active_palette`): mode = the device's mode, else the admin default mode; Auto is light by day and dark at night or without a sun. Theme of that base = the device's theme, else the admin default, else the first built-in of that base (Obsidian / Papier), else any palette. A name of the wrong base is skipped. So a removed user theme or a bundle without it never leaves a device without a palette (phase 10 review focus 3).
- [C] **Migration**: the 1.1 hub-wide theme becomes the admin default only (ADR 0054); a device's first upload never carries theme keys.

## Rationale
- Sending every palette (≈ 9 × 0.4 KB) once per change is cheap and lets each device switch without another round trip; the UI keeps reading only the replica.
- Writing nudged values into the files keeps one source of truth; the loader's nudge stays as the safety net for user themes.
- One fallback order in one function keeps native, web and the demo site consistent.

## Consequences
- The hub settings' theme pickers now set the admin defaults; a device with its own choice is not affected by them.
- The rail popover lists every theme with its real colours (user themes too).
- P10.4.2 makes the rail popover write the device profile instead of the hub settings; P10.4.3 draws `edge_glow`.

## Addendum 1 (P10.4.3, 2026-12-05): how the edge glow is drawn
- [C] **Technique**: the edge segments are drawn a second time as wide soft quads (`GLOW_HALF` = 7 px half-width, Gaussian falloff `exp(-4d²)`) with additive blend (colour One/One, alpha Zero/One), no depth write, in the same scene pass right after the edges. Strength = `edge_glow` × 0.55, carried in the colours uniform (`edge.w`).
- [C] **Not** the half-resolution blur chain the step plan suggested: no extra render targets, no extra passes, no extra memory, one extra draw call. The look is close enough for thin lines, and the Pi budget is untouched because it is only drawn at High/Ultra (`QualitySettings::edge_glow`; Low/Medium never draw it).
- [C] Drawn only when `quality.edge_glow` **and** the palette's `edge_glow > 0`; every other theme pays nothing. The dhat orbit test runs with glow on and stays allocation-free.
- **Measured** (Mac M4 Pro, 1920×1080, quality High, bench house; tweak `none` → `edgeglow`):
  - orbit frame p50 0.62 → 0.88 ms, p95 0.88 → 0.88 ms;
  - toggle frame p50 3.62 → 4.62 ms, p95 4.88 → 6.38 ms; input→present p95 5.12 → 6.12 ms;
  - ui-anim p95 0.38 → 0.38 ms.
  - All inside the budgets. ZimaBoard numbers come from the bench workflow on `wp/10-v1.2` (reported in the phase summary).

## Addendum 2 (owner at the P10.5.1 preview, 2026-12-05): the edge glow at Ultra only
- [O] The edge glow is drawn **only at quality Ultra** (`QualitySettings::of(Ultra).edge_glow`); High, Auto, Medium and Low draw plain edges. This narrows the owner decision above ("High and Ultra").
- **Why** (ZimaBoard, bench workflow run 47538322550, 1920×1080, forced High, bench house; tweak `none` → `edgeglow`): orbit frame p95 25.12 → 29.12 ms, toggle input→present p95 24.12 → 28.12 ms, ui-anim p95 9.12 → 9.12 ms. At forced High the ZimaBoard already misses the orbit (16.7 ms) and toggle (20 ms) budgets without the glow; Auto never picks High there. The owner chose to keep High devices free of the +4 ms instead of making the glow cheaper. Budgets unchanged.
- The bench tweak `edgeglow` now forces the glow at any level, so its cost stays measurable; the dhat orbit test forces it on at High; the Metal snapshot is `neon_glow_ultra`.

## Addendum 3 (phase 10 review I3, 2026-12-06): the theme rows in the device form
- [C] The device form (Settings → This device, and an admin's form of another device under Devices) has a **Themes** section with theme mode, dark theme and light theme, each with "Default (…)", "Use default" and a lock, like every other field (design §1: "the same choice editable in Settings → Device"). Before, the only place was the rail popover, so an admin could neither set nor lock another device's theme.
- The Defaults tab keeps no theme rows: the default theme stays in Settings → Hub (owner, 2026-12-05).

## Note (2026-12-13)
- [ADR 0077](0077-neon-plan-look.md) keeps this addendum for the wide glow pass only: a glowing theme now gets a narrow halo inside the edge pass, dark bodies and brighter pools at every level.
