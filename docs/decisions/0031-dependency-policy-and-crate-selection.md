# 0031. Dependency policy and crate selection
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Claude (lead dev, open to objection)

## Context
- floorlight must stay small (≤ 40 MB binary), build for wasm32 and aarch64, and avoid abandoned crates.
- wgpu releases majors every 3–4 months.
- Crate research was done on crates.io on 2026-11-28.

## Options considered
- `earcutr` vs **`earcut` 0.4** (chosen): earcutr is archived.
- `directories` 6 vs **`etcetera` 0.11** (chosen): directories shows low activity.
- `reqwest` 0.13 vs **`ureq` 3** on a blocking worker (chosen): fewer dependencies.
- `spa` / `sun` vs **`solar-positioning` 0.8** (chosen): the others are dormant.
- A chart crate vs **the egui painter** (chosen; see 0023).

## Decision
- Policy: only widely used, maintained crates, with minimal features. Versions are pinned in the workspace. `cargo deny` runs in CI.
- Selected:

  | Area | Crates |
  |---|---|
  | GPU / window / UI | `wgpu` 30, `winit` 0.30, `egui` / `egui-wgpu` / `egui-winit` 0.37, `glam` 0.34 |
  | Async / net | `tokio` 1 (current_thread), `tokio-tungstenite` 0.30, `rustls` 0.23 + `rustls-platform-verifier` 0.7, `ureq` 3, `axum` (hub) |
  | Data | `serde`, `serde_json`, `ron` 0.12, `toml` 1, `postcard` |
  | Infra | `tracing`, `thiserror` 2, `anyhow` (binaries only), `etcetera` 0.11, `keyring` 4 (feature) |
  | Geometry | `earcut` 0.4, `i_overlay` 9 (pinned), `spade` 2 if constrained triangulation is needed |
  | Sun | `solar-positioning` 0.8 (pinned; the API can break in minor versions) |
  | i18n | `fluent-bundle` 0.16 |
  | Import | `zip`, `roxmltree` 0.21; later `openusd` 0.9 (MSRV 1.96) |
  | Test | `insta`, `proptest`, `criterion`, `dhat` (dormant but works), `image` |
  | Packaging | `cargo-deb`, `cargo-dist` (phase 7+) |

## Rationale
egui 0.37 pins wgpu ^30 and winit ^0.30.13, so the GPU stack moves as one unit.

## Consequences
- GPU stack upgrades are deliberate, once per release (risk: winit 0.31 is coming).
- `postcard` follows from the hub protocol decision (Round 13, see 0033).
- [C] Versions checked on 2026-11-28: `axum` 0.8.9, `postcard` 1.2.0, `zip` 9.9.0 (pinned, because majors come often).

## Addendum 1 (2026-11-28, phase 1 plan) [C]
Phase 1 adds these crates beyond SPEC §14:
- `bytemuck`: already a transitive wgpu dependency; used directly for GPU instance structs.
- `pollster` (dev-only): blocks on async wgpu setup in headless tests.

Decisions to avoid new dependencies:
- No `clap`: the CLI uses a hand-rolled parser for a handful of flags.
- No `rand`: backoff jitter uses a seeded xorshift.
- No `libc`: RSS comes from `/proc` on Linux and `ps` on macOS.
- `i_overlay` is deferred: the wall miter algorithm avoids polygon booleans, and the crate is added only if that proves insufficient.

Planned for later phases, each needing its own addendum when added: `rfd` (file dialog, P2.4.2), `rcgen` (hub certificate, P3.1.3), `sha2` (token hashing, P3.1.2).
