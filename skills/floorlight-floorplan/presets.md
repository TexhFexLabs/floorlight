# Furniture and device presets

Use as `kind: Preset("<id>")` with `size: (width, depth, height)` in metres. The sizes below
are the defaults; scale them to what the plan shows (a preset stretches to any size). At
`yaw: 0.0` the front faces -Y and the back +Y (see format.md, "Orientation of presets").
Source: `crates/house/src/presets.rs` (`PRESETS`, `CATALOGUE_IDS`, `OLD_IDS`); the shape kit
behind them is described in `docs/decisions/0046-object-shape-kit.md`.

## Catalogue (the editor's object library)

| Group | id | Default size (w, d, h) |
|---|---|---|
| Living | `sofa_2` | 1.7, 0.9, 0.82 |
| Living | `sofa_3` | 2.3, 0.95, 0.82 |
| Living | `sofa_l_left` | 2.6, 1.7, 0.82 |
| Living | `sofa_l_right` | 2.6, 1.7, 0.82 |
| Living | `sofa_u` | 3.2, 2.0, 0.82 |
| Living | `armchair` | 0.85, 0.85, 0.8 |
| Living | `coffee_table` | 1.1, 0.6, 0.4 |
| Living | `tv_lowboard` | 1.8, 0.42, 0.45 |
| Living | `tv` | 1.2, 0.08, 0.75 |
| Living | `rug` | 2.0, 1.4, 0.01 |
| Living | `plant` | 0.45, 0.45, 1.1 |
| Sleeping | `bed_single` | 1.0, 2.05, 0.9 |
| Sleeping | `bed_double` | 1.8, 2.1, 1.0 |
| Sleeping | `bed_box` | 1.8, 2.1, 1.15 |
| Sleeping | `nightstand` | 0.5, 0.4, 0.5 |
| Sleeping | `wardrobe` | 1.6, 0.6, 2.2 |
| Kitchen | `kitchen_run` | 2.4, 0.62, 0.92 |
| Kitchen | `kitchen_l` | 2.6, 2.0, 0.92 |
| Kitchen | `kitchen_island` | 2.0, 1.0, 0.92 |
| Kitchen | `fridge` | 0.6, 0.65, 1.85 |
| Kitchen | `hob` | 0.6, 0.52, 0.05 |
| Kitchen | `sink` | 0.8, 0.5, 0.35 |
| Kitchen | `dining_table` | 1.8, 0.9, 0.75 |
| Kitchen | `dining_table_round` | 1.2, 1.2, 0.75 |
| Kitchen | `chair` | 0.45, 0.52, 0.88 |
| Bath | `bathtub` | 1.7, 0.75, 0.58 |
| Bath | `shower` | 0.9, 0.9, 2.0 |
| Bath | `toilet` | 0.38, 0.6, 0.8 |
| Bath | `washbasin` | 0.6, 0.45, 0.85 |
| Work | `desk` | 1.4, 0.7, 0.75 |
| Work | `office_chair` | 0.65, 0.65, 1.1 |
| Work | `shelf` | 0.8, 0.35, 1.9 |
| Work | `server` | 0.6, 1.0, 2.0 (the editor places it as `kind: Server`) |
| Audio | `speaker_compact` | 0.12, 0.12, 0.16 |
| Audio | `speaker_tall` | 0.2, 0.28, 1.0 |
| Audio | `speaker_wide` | 0.3, 0.12, 0.12 |
| Audio | `soundbar` | 1.0, 0.1, 0.07 |
| Audio | `subwoofer` | 0.35, 0.35, 0.38 |
| Audio | `speaker_portable` | 0.1, 0.1, 0.18 |
| Sensors | `thermostat` | 0.08, 0.04, 0.08 |

`hob` and `sink` sit on a counter: `pos.2 ≈ 0.88`. A `tv` on a lowboard: `pos.2 ≈ 0.45`.

## Looks for lamps and sensors

These ids are not used as `Preset(...)` in practice; they dress a `Lamp(...)` or
`Sensor(...)` object through `look: Some("<id>")` (lamp looks only on lamps, sensor looks only
on sensors). Without `look`, each kind has a default look.

| Group | id | Default size | Default look of |
|---|---|---|---|
| Lamps | `pendant` | 0.4, 0.4, 0.9 | `Lamp(Pendant)` |
| Lamps | `ceiling_panel` | 0.6, 0.6, 0.05 | |
| Lamps | `spot` | 0.14, 0.14, 0.15 | `Lamp(Spot)` |
| Lamps | `floor_lamp_slim` | 0.28, 0.28, 1.5 | `Lamp(FloorLamp)` |
| Lamps | `table_globe` | 0.25, 0.25, 0.35 | |
| Lamps | `light_bar` | 0.08, 0.06, 0.25 | |
| Lamps | `light_strip` | 1.0, 0.02, 0.01 | |
| Lamps | `table_lamp_bloom` | 0.18, 0.18, 0.15 | `Lamp(TableLamp)` |
| Sensors | `sensor_temp` | 0.06, 0.025, 0.06 | `Sensor(Climate)` |
| Sensors | `sensor_motion` | 0.08, 0.08, 0.05 | `Sensor(Presence)` |
| Sensors | `contact` | 0.05, 0.02, 0.06 | `Sensor(Contact)` |
| Sensors | `smoke` | 0.12, 0.12, 0.05 | |

`Lamp(Ceiling)`, `Lamp(LedStrip)`, `Lamp(Generic)`, `Sensor(Generic)` and `Sensor(Station)`
keep their own shapes unless a `look` is set.

## Device presets (moving or lit parts)

| id | Default size | Bind to |
|---|---|---|
| `blind` | 1.2, 0.06, 1.4 | a `cover.*` (place it in front of a window, `pos.2` = window sill) |
| `garage_door` | 2.5, 0.08, 2.1 | a `cover.*` |
| `fan` | 1.0, 1.0, 0.4 | a `fan.*` |
| `lock` | 0.08, 0.05, 0.16 | a `lock.*` |

## Old ids

Older files may contain `sofa`, `bed`, `table`, `kitchen`, `cabinet`, `speaker`; they still
load and map to `sofa_3`, `bed_double`, `dining_table`, `kitchen_run`, `wardrobe`,
`speaker_tall`. Write the new ids.

## Which entity domains do what

The device kind is chosen from the bound entity's domain, whatever the object kind: `light`,
`switch`, `fan`, `cover`, `lock`, `climate`, `media_player`, `binary_sensor` (contacts),
sensors and generic entities. So a speaker preset bound to a `media_player.*` becomes a
media player, a `Box` bound to `switch.coffee` becomes a switch. For a speaker, bind the
real player (for example the Sonos integration's `media_player`), not a voice-assistant
twin of it.
