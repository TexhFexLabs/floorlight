# Phase 7+ – Extras (after V1)

This file only sets the direction. Each item is broken into detailed to-dos, with numbers for its acceptance criteria, when it is scheduled.

Legend: see [phase 1](phase-1-foundation.md).

---

## WP7.1 More device kinds

### P7.1.1 cover · M
- **What it does:** a blind slab moves with `current_position`, and the panel has a position slider.
- **Garage doors:** ask for confirmation before acting.

### P7.1.2 climate + fan · M
- **Climate panel:** setpoint and actual temperature, plus the mode.
- **Fan:** an animated blade spins at a speed that follows `percentage`. While it spins, the animation keeps redrawing; it stops completely when the fan is off.

### P7.1.3 lock · S
- **3D:** a pin is shown at the door.
- **Interaction:** every lock or unlock asks for confirmation first.

### P7.1.4 scene / script / button · S
- **Where:** trigger buttons, placed in a room or in a trigger bar.

## WP7.2 RoomPlan import · 👤

### P7.2.1 Spike: real scans · M · 👤
- **Input:** the owner provides 2–3 USDZ files from their LiDAR device, plus a CapturedRoom JSON export if available.
- **Spike:** read them with `openusd` 0.9, which needs MSRV 1.96, so the MSRV would have to be raised.
- **Output:** a report on what is extractable (walls, openings, objects) and on the cost of the MSRV bump.

### P7.2.2 RoomPlan importer · M
- **Input formats:** USDZ and/or JSON, depending on the spike outcome.
- **Mapping:** walls, doors, windows and objects become house items.

## WP7.3 Presence

### P7.3.1 LD2450 targets · M
- **Input:** ESPHome `x`/`y` sensors.
- **Conversion:** the sensor's pose and FOV turn the readings into house coordinates.
- **Display:** a person marker in the dynamic layer, which never triggers a mesh rebuild.

### P7.3.2 Aqara FP2 zones · S
- **Mapping:** zones are mapped to rooms.
- **Display:** room occupancy is highlighted.

## WP7.4 WiFi coverage map

### P7.4.1 Measurement mode · M
- **Data:** RSSI points from the HA companion app or ESP sensors.
- **Placement:** each point is placed on the plan; the `measurements` layer already exists.
- **Display:** values are interpolated with IDW into the per-floor scalar field.

### P7.4.2 Simulation (optional) · M
- **Inputs:** access-point objects and an attenuation value for each wall material.
- **Model:** a simple path-loss model.

## WP7.5 More data sources
- **P7.5.1 Prometheus** (PromQL, range queries) · M
- **P7.5.2 Glances** (REST, containers) · S
- **P7.5.3 Uptime Kuma** (status) · S

## WP7.6 Editor comfort
- **P7.6.1 Roof:** flat or gable, toggleable · M
- **P7.6.2 Wall view:** elevation editing · M
- **P7.6.3 Active house picker** (carried over from P6.1.1, phase 6 review I7): `HubSettings.house` and `houses`, a picker in the settings that switches the hub's house without a restart · S
- **P7.6.4 Assign from the device list** (carried over from P6.6.2, phase 6 review I7): `ListAction::Assign` in the editor, the entity picker merged into the shared list widget · S

## WP7.7 Distribution
- **P7.7.1 `.deb` and tarballs:** amd64 and arm64, built with `cargo-deb` and `cargo-dist`, released through GitHub Releases. Includes systemd units for the kiosk and the hub. The packaging builds run `cargo xtask web-build` and set `FLOORLIGHT_REQUIRE_WEB=1` (phase 3 review N2) · M
- **P7.7.2 macOS `.app`:** unsigned, distributed through a Homebrew tap (`TexhFexLabs/homebrew-tap`) · M

## WP7.8 Platform evolution
- **P7.8.1** Upgrade to wgpu 31, winit 0.31 and the matching egui release, as soon as egui supports them · M
- **P7.8.2** Multiple HA instances (`SourceId` already exists) · M
- **P7.8.3** Native mobile apps (iOS/Android via wgpu and winit), evaluated against the PWA · L

## WP7.9 Pi hardware validation · 👤 🧪
- **P7.9.1** Once a Pi 5 is available, the owner runs the bench suite. Afterwards SPEC and the README drop "unverified". If a Pi 4 is available, the same applies to it. This item may be pulled earlier, as soon as hardware exists.
