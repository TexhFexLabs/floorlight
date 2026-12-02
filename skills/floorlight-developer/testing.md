# Checks, tests, benches and budgets

Toolchain: stable (`rust-toolchain.toml`, with the `wasm32-unknown-unknown` and `aarch64-unknown-linux-gnu` targets); MSRV `rust-version` in the workspace `Cargo.toml` (CI job `msrv` checks it).

## The checks (same as CI, `.github/workflows/ci.yml`)

```sh
cargo fmt --all                     # CI: cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo xtask i18n-check              # CI runs it in the clippy job
cargo test --workspace --all-targets
cargo test --workspace --doc
cargo check --target wasm32-unknown-unknown \
  -p floorlight-protocol -p floorlight-core -p floorlight-ha -p floorlight-house \
  -p floorlight-render -p floorlight-ui -p floorlight-sources -p floorlight-web
cargo check --target wasm32-unknown-unknown -p floorlight-ui --features winit
cargo deny check                    # licences, advisories (deny.toml)
```

The maintainer keeps a local wrapper, `.superpowers/check.sh` (fmt, clippy, test, wasm check of `floorlight-web`, logs to `.superpowers/check.log`). It is git-excluded, so a fresh clone or fork does not have it; run the commands above instead.

Linux CI suite including lavapipe render tests from macOS or any Docker host: `cargo xtask docker-test`.

CI skips runs that touch only `docs/**` and `*.md`.

## Test kinds

| Kind | Where | How |
|---|---|---|
| Unit tests | `#[cfg(test)]` in each crate | plain `cargo test -p <crate>` |
| HA integration | `crates/app/tests/*.rs` (e.g. `ha_integration.rs`, `hub_ws.rs`, `hub_auth.rs`, `house_api.rs`) | start `floorlight_testkit::MockHa::start(scenario)` → `MockHaHandle` (`set_state`, `service_calls`, `fire_event`, `kick_clients`, `token`, …). Never hit a real HA in tests. |
| UI flow tests | `crates/ui/tests/*.rs`, helpers in `crates/ui/tests/common/mod.rs` | headless `Shell` driven by `Shell::ui_pass_for_test(now_ms, host)` with a `FakeHost`; helpers `shell_with`, `click`, `mouse_drag`, `touch_drag`, `texts`, `text_pos`, `drain` (the `ClientMsg`s the UI sent), `settle`. Add one flow test per new user flow. |
| Render snapshots | `crates/render/tests/snapshots.rs`, references in `crates/render/tests/snapshots/` | rendered headless (lavapipe in CI). Missing reference for an adapter: run with `UPDATE_SNAPSHOTS=1` and review the new images. |
| Allocation (dhat) | `crates/app/tests/alloc_orbit.rs`, `crates/core/tests/alloc.rs`, `alloc_metrics.rs`, `history_alloc.rs` | fail on per-frame heap allocation in render path, core, replica |
| Soak | `crates/app/tests/soak.rs` | egui memory must not grow |
| Extension examples | `crates/ui/examples/`, `crates/house/examples/`, `crates/sources/examples/` | built by clippy `--all-targets`; run with `cargo run -p <crate> --example <name>` |
| HA fixtures | `cargo xtask capture-ha --out <file> [--entities <glob,…>] [--events …] [--minutes n]` (reads `FLOORLIGHT_HA_URL`) | records a redacted fixture from a real HA for profile tests |

UI look is judged by people (component gallery, screenshots), not by per-widget pixel tests; test logic with TDD and flows with flow tests.

A manual mock HA for clicking around: `cargo xtask mock-ha [--house <ron>]` prints a URL and token. `floorlight --demo` runs without HA; `floorlight --gallery` shows every ds component.

## Benches and budgets

- Budgets: `budgets.toml`, one `[venue.<name>]` table per venue (`zimaboard` absolute on real Intel hardware, `pi4`/`pi5` unverified until hardware, `lavapipe` and `mac` report-only). Keys like `tap_to_present_p95_ms`, `orbit_frame_p95_ms`, `ui_frame_p95_ms`, `idle_frames = 0`, `idle_cpu_percent`, `rss_mb`, `startup_ms`.
- Run a scenario: `cargo xtask bench --scenario <s> --venue <v> [--house <ron>] [--size WxH] [--bin <path>] [--repeat n] [--remote]` with scenarios `idle`, `idle-live`, `orbit`, `orbit-lit`, `orbit-ultra`, `toggle`, `startup`, `ui-anim`; venues `lavapipe`, `mac`, `zimaboard`, `pi4`, `pi5`. Reports go to `target/bench/<venue>/<scenario>.json`. Build the release binary first (`cargo build --release -p floorlight-app`).
- Compare: `cargo xtask budget-check --venue <v> [--dir <reports>] [--baseline <dir>]`.
- Size: `cargo xtask size-check <binary>`; web first-load: `cargo xtask web-size-check` (5 MiB budget, reads `dist/size.json` after `cargo xtask web-build`).
- Bench house: `examples/houses/bench.ron` (regenerate with `cargo xtask gen-bench-house`).
- Workflows: `ci.yml` job `bench` (lavapipe, report-only with regression check against main), `bench.yml` (self-hosted ZimaBoard runner, absolute; setup in `docs/dev/zimaboard-runner.md`), `nightly.yml` (scheduled: tests on macOS and Linux). Published results: `docs/perf/`.
- Never loosen a budget to make a check pass. Report the measurement and the venue instead.

## Other xtask commands

`cargo xtask help` lists all: `web-build [--dev]` (browser client into `dist/`), `dist --target <triple> --bin <path>` (release tarball), `macos-app --bin <path>` (unsigned `.app` + zip), `doc-links` (relative links in README and docs resolve), `icons [--check]`.
