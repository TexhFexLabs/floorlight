# 0012. Interaction model and detail panel
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (gestures, panel layout); Claude (panel contents)

## Context
The same surface is used to orbit the model and to switch devices, by touch first and with mouse and keyboard as full equivalents (see 0002).

## Options considered
- [U] **Tap toggles, long press or right click opens details** (chosen): the fastest path for the most common action.
- No other options are recorded in the sources.

## Decision
- [U] A tap toggles the device.
- [U] A long press (~400 ms) or right click opens the detail panel.
- [U] A movement threshold stops a drag (orbit) from toggling.
- [U] The detail panel is a side panel in landscape and a bottom sheet in portrait.
- [C] The panel shows only the controls the entity supports. For lights, that follows `supported_color_modes`: brightness, colour temperature, colour wheel.
- A tap on a server object opens its dashboard page (see 0023).

## Rationale
- Toggle-on-tap gives the next-frame feedback the project is built around.
- Adapting the panel to the orientation covers both 800×480 landscape and portrait tablets.

## Consequences
- The tap → visible budget applies to this path (see 0024).
- Touch gestures stay unproven until touch hardware exists (owner checkpoint).
