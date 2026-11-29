# floorlight

[![CI](https://github.com/TexhFexLabs/floorlight/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/TexhFexLabs/floorlight/actions/workflows/ci.yml)

> ⚠️ **Early stage – not usable yet.** The specification and plan are done; implementation is starting.

floorlight shows your home as an interactive **3D model** and controls it through **Home Assistant**.
Orbit, pan and zoom the house with finger or mouse. Tap a lamp in the model and it switches – visible in the
**next frame**. Overlays float above devices (media players, room climate, weather stations, servers), lit lamps
glow, and the live sun shines through your real windows.

It is a native Rust application (wgpu + winit + egui) built to run smoothly on a Raspberry Pi wall display.
One device can act as a **hub** that other devices – including browsers via a WebAssembly client – connect to.
The look is a clean, flat **blueprint style**, not photorealism. Nothing is tailored to a specific home:
everything house-specific lives in configuration and house files.

## Status

| Area | State |
|---|---|
| Specification | [docs/SPEC.md](docs/SPEC.md) |
| Decisions (ADRs) | [docs/decisions/](docs/decisions/README.md) |
| Plan and progress | [docs/plan/README.md](docs/plan/README.md) |
| Remote access (browsers, phones) | [docs/guide/remote-access.md](docs/guide/remote-access.md) |
| Code | phase 1 in progress |

Target platforms: Linux x86_64 and aarch64 (Raspberry Pi 5 target, Pi 4 minimum – not yet verified on hardware),
macOS for development and testing, modern browsers via the hub.

## Development

```sh
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace
```

To run the Linux CI suite (fmt, clippy, test with lavapipe software Vulkan) on macOS or any
machine with Docker:

```sh
cargo xtask docker-test
```

It builds the image `floorlight-ci` from `docker/Dockerfile.ci`, mounts the repository,
caches the cargo registry in the volume `floorlight-cargo-registry` and writes build output
to `target/docker/`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). AI agents: start with [CLAUDE.md](CLAUDE.md). Security issues: [SECURITY.md](SECURITY.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you,
as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
