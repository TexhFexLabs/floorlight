# 0022. Media, weather station and HydroNode
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (feature scope); Claude (binding, profile mechanism, caching)

## Context
- The owner uses Sonos, Apple TV and TVs.
- The owner also uses weather stations, optimised for HydroNode.
- All data reaches floorlight through HA.

## Options considered
- [C] **HydroNode via HA only** (chosen) vs a direct HydroNode API: the direct API is out of V1.
- [C] **HydroNode as a widget profile** (chosen): other station types can add profiles the same way.
- [C] Station binding to an **HA device** (all its sensor entities, with the user choosing a subset) **or a manual entity list** (both chosen).

## Decision
- [U] The media card shows title, artwork, play/pause, next/prev, volume and source. It also offers Sonos groups (join/unjoin) and an Apple TV remote (d-pad, menu, home via `remote.send_command`).
- [U] The weather station shows current values only, from the chosen sources. The user picks which values appear.
- [C] The HydroNode profile shows:
  - an open-incident count and severity badge (`{station}_incidents_open`, `{station}_incident`)
  - the AQI band colour
  - an analysis summary in the detail panel
  - live `hydronode_incident` / `hydronode_analysis` events via `subscribe_events`
- [C] Album art is fetched through the HA media proxy with `ureq`. It is cached at 256×256 in an LRU of at most 16 entries (~4 MB).

## Rationale
Going through HA keeps one integration surface and one credential.

## Consequences
- The `WidgetProfile` trait is an extension point (see 0027).
- Registry access for device binding may need admin rights. The manual entity list is the fallback.
- [C] The HydroNode contract (entities, attributes, events) is documented in the SPEC appendix from the public integration README. Fixtures are captured from the owner's real HA at a phase 4 owner checkpoint.
