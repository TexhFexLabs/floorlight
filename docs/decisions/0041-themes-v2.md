# 0041. Themes v2
- Status: Accepted (owner decision, 2026-11-30, redesign planning)
- Date: 2026-11-30
- Decided by: Owner (theme set, defaults, replacing Blueprint); Claude (file format, derivation, migration)
- Supersedes: the theme bullet of [0017](0017-visual-style-and-themes.md) ("Blueprint dark and Blueprint light"). The style direction of 0017 (true-3D blocks, crisp edges, flat colours) stays.

## Context
The redesign ships six palettes (`docs/design/mockups/theme.js`). It also needs colours the theme file does not have today (`surface`, `card`, `ok`, `alert`, `info`, `glow`) and a font choice (the Terminal theme is monospace throughout).

## Decision
- [U] Built-in themes:

  | Theme | Dark |
  |---|---|
  | Obsidian | yes (default dark) |
  | Graphit Lime | yes |
  | Terminal | yes |
  | Ember | yes |
  | Blueprint Nacht | yes |
  | Papier | no (default light) |

  The files are `crates/app/themes/<id>.toml` with exactly the mockup's values.
- [U] The old built-in "Blueprint dark" and "Blueprint light" are removed. On load, a setting that names them is migrated to "Blueprint Nacht" and "Papier" (logged once and saved on the next settings write).
- [C] File format: the nine required `[colors]` keys stay as they are:
  - `background`, `wall`, `floor`, `block`, `edge`
  - `accent`, `text`, `panel`, `warn`

  New optional keys:
  - colours: `surface`, `card`, `dim`, `faint`, `on_accent`, `ok`, `alert`, `info`, `glow`
  - top level: `font = "sans" | "mono"` (default `"sans"`)
- [C] Derivation when an optional key is missing (OKLab mixing):

  | Key | Dark theme | Light theme |
  |---|---|---|
  | `surface` | mix(background, panel, 0.5) | same |
  | `card` | mix(panel, text, 0.06) | mix(panel, text, 0.04) |
  | `dim` | mix(text, panel, 0.35), then nudged until ≥ 4.5:1 on panel | same |
  | `faint` | mix(text, panel, 0.55), then nudged until ≥ 3:1 on panel | same |
  | `on_accent` | the higher-contrast of background and text against accent | same |
  | `ok` / `alert` / `info` | today's fixed per-mode defaults | same |
  | `glow` | #ffd59a | #ffb54d |

  A user theme file from before phase 8 still loads and looks as before.
- [C] `ThemePalette` (protocol) gains the new fields as linear RGBA plus `mono: bool`. They are appended to the struct; the protocol stays at version 1 because there is no release yet (as in phase 7). The `faint` value of Obsidian is nudged to pass the 3:1 rule (the mockup has ≈ 2.9:1); every built-in theme is contrast-tested.
- [C] Glass, line and shade are not theme keys. They derive from `panel`/`text` (`line` 7 %/8 % text, `line2` 13 %/15 %, `glass` panel at 88 % dark / 90 % light, `shade` black at 55 %/12 %).

## Consequences
- The renderer reads `glow` for lamp glows and `floor`/`wall`/`edge` as before. The scene's look changes with the themes (snapshot tests updated once).
- Theme files stay part of the `.floorlight` bundle (ADR 0026). Importing an old bundle with a "Blueprint dark" setting migrates it like a settings file.
- `docs/guide/` documents the new keys.
