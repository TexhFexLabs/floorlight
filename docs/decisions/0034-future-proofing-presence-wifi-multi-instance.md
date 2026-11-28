# 0034. Future-proofing: presence, WiFi map, multiple instances
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Owner, Claude (see bullets)

## Context
Several features are explicitly for phase 7+. V1 should not block them, and should not build them early either.

## Options considered
- [U] WiFi map: **measurement first** (RSSI points placed in the plan, interpolated), simulation (AP + wall attenuation) optional later (chosen).
- [U] Multi-user and profiles: **no** (chosen). One device is one HA user, with an editor PIN.

## Decision
- [C] Architecture hooks in V1:
  - sensor objects carry a pose (position + yaw) and an FOV in the house model (see 0013); LD2450 x/y targets map to house coordinates, FP2 zones map to rooms
  - a dynamic marker layer separate from static geometry, so moving persons never rebuild meshes (see 0003)
  - a per-floor scalar field (bounded texture, max 512²) shared by the V1 heatmap and the later WiFi map (see 0021)
  - measurement points as their own layer in the house file (`measurements: []`)
- [C] One HA instance in V1. Entity references carry a source id, so the data model is prepared for multiple instances.
- [U] User profiles are a non-goal: one device is one HA user.
- [C] The per-device settings layout doesn't block profiles later.
- Phase 7+:
  - presence (mmWave LD2450, Aqara FP2)
  - the WiFi coverage map
  - more data sources through `DataSource`: Prometheus, Glances, Uptime Kuma
  - multiple HA instances
  - native mobile apps (wgpu/winit on iOS/Android)

## Rationale
Cheap seams now avoid data-model breaks later, while V1 scope stays fixed.

## Consequences
- House schema migrations must keep these fields forward-compatible (see 0014).
- Profiles would need a new ADR that supersedes this non-goal (see 0001).
