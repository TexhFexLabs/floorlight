# 0023. Server dashboards and history
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Mixed: Project brief, Owner, Claude (see bullets)

## Context
- [P] V1 includes server dashboards.
- Homelab owners want server health next to their home.

## Options considered
- [U] **Data from HA entities only in V1** (chosen): System Monitor, Proxmox, Unraid and similar integrations.
- Prometheus, Glances, Uptime Kuma: later, through the `DataSource` trait.
- [C] **Charts drawn with the egui painter** (chosen) vs a chart crate: fewer dependencies.

## Decision
- [U] A dedicated dashboard page (tab or swipe) with a tile grid.
- [U] A mini overlay on a placed server object shows CPU/RAM bars and status. A tap opens the page.
- [U] History is a 24 h ring buffer in RAM at 1-minute resolution, with a hard cap (~3 MB / 256 series; superseded by [0038](0038-history-cap.md): 4.5 MiB / 256 series). Nothing is written to disk.
- [C] On startup, history is backfilled from the HA recorder via `history/history_during_period` (bounded), so a restart doesn't start empty.
- [C] Default metrics:
  - CPU %, load, temperature, RAM
  - disk per mount, net rx/tx, uptime
  - services/containers up/down
- [C] Live tiles refresh every 5 s, with history downsampled to 1 minute.
- [C] Warning and critical thresholds are set per tile. A warning marker appears on the 3D server object.

## Rationale
- HA already integrates the common homelab sources.
- Keeping history in RAM respects the RAM budget and avoids disk wear on SD cards.

## Consequences
- Thresholds and dashboards are hub-wide settings (see 0033).
- The history cap counts toward the RAM budget (see 0024).
- History older than the backfill window is lost on restart. This is accepted, because nothing is written to disk.
