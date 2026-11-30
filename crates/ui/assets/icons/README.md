# Icons

Stroke icons in a 24 × 24 box. `cargo xtask icons` turns them into polylines in `crates/ui/src/ds/icons_gen.rs` (`--check` fails when that file is stale; a test in `xtask` runs the check). Add an SVG here, run the command, commit both.

- **Lucide** (ISC, `LICENSE`), tag **1.72.0**, files from `icons/<name>.svg`, unmodified. Five are stored under the name the design plan uses:

| File here | Lucide name |
|---|---|
| `triangle-alert.svg` | `triangle-exclamation-point` |
| `circle-alert.svg` | `circle-exclamation-point` |
| `trash-2.svg` | `trash` |
| `box-select.svg` | `square-dashed-mouse-pointer` |
| `history.svg` | `rotate-ccw-clock` |

- **Our own** (same license as the project): `fl-cube.svg`, the floorlight logo (an isometric cube).
