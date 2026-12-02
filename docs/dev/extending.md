# Extending floorlight

floorlight is extended at compile time: implement a trait, register it, rebuild. Built-in features use the same traits, so the built-ins are the best larger examples. Each trait below has a small, compiling example that CI builds with every run (`cargo clippy --all-targets`); run one with `cargo run -p <crate> --example <name>`.

Rules that apply to every extension (see the developer skill [skills/floorlight-developer/](../../skills/floorlight-developer/SKILL.md)):
- write the failing test first; anything that touches HA uses the mock HA in `floorlight-testkit`;
- code in `core`, `ha`, `protocol`, `house`, `render`, `ui` and `sources` must build for `wasm32-unknown-unknown`: no tokio, no `std::fs` outside feature gates;
- no heap allocation per frame in the render path, core and replica; things called every frame (`visual`, `resolve`, `anchor`, `entities`) must not allocate;
- every user-facing string is a Fluent key in both `crates/ui/i18n/de/main.ftl` and `en/main.ftl`;
- a new dependency needs an addendum to ADR 0031.

## A device kind (`DeviceKind`)

Example: [`crates/ui/examples/custom_device_kind.rs`](../../crates/ui/examples/custom_device_kind.rs), an HA `valve` that glows while open.

A kind decides, for an entity bound to an object:
- `matches(domain, state, object)`: whether it handles the entity; the registry asks the kinds in order and falls back to `generic`;
- `visual(state)`: colour, emissive glow and opening amount, read every frame;
- `on_tap(replica, id)`: the command a tap sends. Put an `OptimisticPatch` on it, so the next frame shows the new state before HA confirms it ("next frame" rule);
- `requires_confirmation(state)`: ask before acting (locks, garage doors);
- `panel(ui, ctx)`: the detail panel; return the commands its controls produced.

Register it in `DeviceRegistry::builtin()` (`crates/ui/src/devices/mod.rs`). Order matters: a more specific kind goes before a more general one. A house file can also pick a kind explicitly per object (`device: Some("valve")`).

Tests: `crates/ui/tests/` has headless tests that tap objects and open panels (`tests/common/mod.rs`).

## An overlay (`OverlayWidget`)

Example: [`crates/ui/examples/custom_overlay.rs`](../../crates/ui/examples/custom_overlay.rs), a fixed note above a point.

A widget says where it is (`anchor`, `floor`), how big it is (`size_hint`, in logical px), how important it is (`importance`, `priority` for collisions) and which entities it shows (`entities`, so live traffic redraws only what is visible). `ui` draws it; controls push commands into `ctx.commands`. `class()` returns `Numeric` for values that change continuously, so they refresh at most once per second.

Built-in overlays are created in `OverlaySet::from_house_with_dashboards` (`crates/ui/src/overlay/mod.rs`); add yours there, created from the house data.

## A widget profile (`WidgetProfile`)

Station widgets (weather stations, HydroNode) pick a profile that maps a device's entities to tiles. See `crates/ui/src/profiles/` for the HydroNode profile and its tests against captured fixtures (`cargo xtask capture-ha`).

## A data source (`DataSource`)

Example: [`crates/sources/examples/custom_source.rs`](../../crates/sources/examples/custom_source.rs), a counter that produces a sample every 10 s.

A source owns some series in the `HistoryStore` and produces `Sample`s:
- push sources (the HA entity source) hand over what arrived;
- poll sources return the time they want to be called again from `poll_or_push`.

The crate is sans-io: a poll source does not fetch anything itself. The host (`crates/app/src/history_host.rs`) does the HTTP request on the I/O thread and gives the response to the source to parse. Keep parsing in the source so it is testable and wasm-clean.

## An importer (`Importer`)

Example: [`crates/house/examples/custom_importer.rs`](../../crates/house/examples/custom_importer.rs), a line format of walls.

`import(bytes)` returns a `House` and an `ImportReport` (counts, and what was skipped and why). Validate the result with `floorlight_house::model::validate` before you return it. Real importers sit behind a cargo feature in `floorlight-house` (like `import-sh3d`) because they are native only; register the extension in `crates/app/src/import.rs` so the app, the CLI (`floorlight import`) and the import dialog pick it up. Bound the input size (`ImportError::TooLarge`).
