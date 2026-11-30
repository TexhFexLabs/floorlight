# Extending floorlight

Extensions are compiled in (ADR 0027). Each trait below has a runnable example that CI builds (`cargo build --examples --workspace`).

## A device kind — `floorlight_ui::DeviceKind`

How an entity looks, what a tap does and what its detail panel shows. Register it in a `DeviceRegistry`; kinds are tried in order, the display-only `generic` kind is the fallback.

Example: [`crates/ui/examples/custom_device_kind.rs`](../../crates/ui/examples/custom_device_kind.rs) — a button that runs a `script.*`.

Rules: `visual` and `matches` run per frame — no allocation, no locks. `on_tap` returns a `Command`; give it an `OptimisticPatch` when the result is predictable, so the next frame shows it.

## An overlay — `floorlight_ui::overlay::OverlayWidget`

A 2D card anchored at a 3D point (room badges, media cards, sensor badges). The layout fades by distance and resolves collisions by `priority`.

Example: [`crates/ui/examples/custom_overlay.rs`](../../crates/ui/examples/custom_overlay.rs).

Rules: `size_hint` is constant on screen; `entities` lists what it shows, so the redraw policy redraws only when those change; use the design tokens (`floorlight_ui::style`) for colours.

## A data source — `floorlight_sources::DataSource`

Feeds 24 h history series (dashboards, sparklines) from somewhere other than Home Assistant (Prometheus, Glances, …).

Example: [`crates/sources/examples/custom_source.rs`](../../crates/sources/examples/custom_source.rs).

Rules: sans-io — `poll_or_push` gets the clock and returns when to call again; the host does the I/O.

## An importer — `floorlight_house::import::Importer`

Turns a file into a `House` (Sweet Home 3D today; RoomPlan later).

Example: [`crates/house/examples/custom_importer.rs`](../../crates/house/examples/custom_importer.rs).

Rules: validate everything (the result goes through `floorlight_house::model::validate`), report what was skipped in `ImportReport`, never trust paths inside the file.

## Strings

Every user-facing string is a Fluent key in `crates/ui/i18n/{en,de}/main.ftl`; `cargo xtask i18n-check` fails otherwise.
