# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Cargo workspace with all `floorlight-*` crates and `xtask`, pinned dependencies,
  lint policy, `rustfmt.toml` and `deny.toml` (P1.1.2).
- GitHub Actions CI: fmt, clippy, test (lavapipe), MSRV 1.95, aarch64 via `cross`,
  wasm32 check and `cargo deny`; nightly macOS job (P1.1.3).
- Contributing guide, code of conduct, security policy, issue and PR templates (P1.1.4).
- `docker/Dockerfile.ci` and `cargo xtask docker-test` to run the Linux CI checks locally (P1.1.5).
- `floorlight-protocol`: entity wire types (`EntityRef`, `EntityState`, `AttrValue`, `EntityDiff`)
  and versioned `ServerMsg` / `ClientMsg` with a postcard codec (P1.3.1, P1.3.2).
- `floorlight-core`: `EntityCache` with HA `subscribe_entities` diff semantics, the client
  `Replica` with optimistic commands (confirm, take over, revert, 5 s timeout, no flicker on
  rapid re-taps) and a bounded in-process transport with batched wake-ups (P1.3.1–P1.3.4).
- `floorlight-ha`: HA WebSocket message types, compressed `subscribe_entities` decoding and a
  sans-io client state machine (auth, subscribe, `get_config`, `call_service`, reconnect
  backoff 1 s → 30 s ±20 %, ping keepalive) (P1.4.1, P1.4.2).
- `floorlight-testkit`: scriptable mock Home Assistant (token auth, scripted entities, service
  calls, faults `bad_auth` / `drop_after_frames` / `delay_ms` / `reject_services`, noise
  traffic) (P1.4.3).
- `floorlight-app`: XDG path resolution and `credentials.toml` loading that refuses files with
  permissions looser than `0600` (P1.4.5).
