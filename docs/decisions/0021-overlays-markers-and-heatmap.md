# 0021. Overlays, markers and heatmap
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
Overlays float above devices: media cards, room temperatures, station widgets. On a small screen they must not clutter the model.

## Options considered
- [U] **Global marker density None / Important / All, plus a per-device setting** (chosen).
- [U] **Heatmap in V1** (chosen): the owner included it.

## Decision
- [C] Overlays are anchored to an object or a room centroid and keep a constant screen size. They fade with distance and use priority-based collision hiding (the lower priority hides).
- [P] Media card controls sit directly on the card (brief §2): play/pause and volume.
- [C] Room names appear as small labels at higher zoom.
- [U] Marker density is set globally (None / Important / All) and per device (always / only when active / never).
- [U] The heatmap tints room floors by temperature, humidity or CO₂. It can be toggled and has a legend.
- [C] The heatmap uses a per-floor scalar field: a bounded texture of at most 512². The later WiFi map reuses it (see 0034).
- Room climate badges show temperature, humidity, CO₂ and generic numeric sensors.

## Rationale
- Constant-size overlays stay readable at any zoom.
- Density controls let a small 800×480 screen stay usable.

## Consequences
- The exploded view shows only important overlays (see 0018).
- Marker density is a per-device setting in hub mode (see 0033).
