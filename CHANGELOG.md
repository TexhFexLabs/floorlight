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
