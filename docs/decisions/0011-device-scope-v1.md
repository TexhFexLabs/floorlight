# 0011. Device scope for V1
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (scope); Claude (representation details, deferrals)

## Context
V1 must be useful without trying to cover every HA domain. The owner listed what they actually use (Round 3).

## Options considered
- [U] **Owner's list** (chosen):
  - lights, including different lamp types
  - sensors: temperature, CO₂, humidity, generic numeric
  - a weather station
  - media: Apple TV, TVs, Sonos ("if it works cleanly")
  - door/window contacts
  - plus the preset switch and binary_sensor
- [C] Cover, climate, fan, lock and scene/script/button: not selected by the owner, so moved to phase 7+ (the owner may object).
- [U] Door/window as a plain marker vs a **swing animation in V1**: the owner chose the swing animation in V1. It adds hinge side and opening direction to the editor.

## Decision
| Kind | 3D | Tap | Panel |
|---|---|---|---|
| `light` | lamp object by type [C] | toggle | brightness, colour temperature, colour wheel (only what is supported) |
| `switch` / generic on-off | block with an emissive accent | toggle | state, last changed |
| `binary_sensor` door/window | leaf or sash **swings** [U] | – | state, history |
| `binary_sensor` other | marker colour | – | state |
| `sensor` | room or object badge; heatmap source | – | value, 24 h chart |
| `media_player` | glows while playing; media card | play/pause | full media panel (see 0022) |
| weather station | station widget | – | all values, HydroNode |
| server | object with a mini overlay | open dashboard | – |

- [C] Lamp types:
  - ceiling/pendant: down cone + floor decal
  - floor/table: sphere glow
  - spot: narrow cone
  - LED strip: line glow along a polyline
  - generic
- [C] Colour uses the real rgb or color_temp. Brightness drives the glow and the decal.
- [C] Unknown on/off entities can be placed as a generic block with toggle. All other entities are display-only.

## Rationale
- The scope follows the owner's real devices.
- Everything else either degrades to a generic block or stays display-only.

## Consequences
- Deferred kinds land in phase 7+ through the `DeviceKind` trait (see 0027).
- [C] Lock and garage actions will need confirmation once those kinds land.
- The owner's caveat "Sonos if it works cleanly" (Round 3) was settled in Round 4 [U]: standard controls plus Sonos groups plus the Apple TV remote.
