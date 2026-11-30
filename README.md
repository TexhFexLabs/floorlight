# floorlight

[![CI](https://github.com/TexhFexLabs/floorlight/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/TexhFexLabs/floorlight/actions/workflows/ci.yml)

> **Release candidate.** Every V1 feature is in; the 1.0.0 release follows the budget verification.

floorlight shows your home as an interactive **3D model** and controls it through **Home Assistant**.
Orbit, pan and zoom the house with finger or mouse. Tap a lamp in the model and it switches – visible in the
**next frame**. Overlays float above devices (media players, room climate, weather stations, servers), lit lamps
glow, and the live sun shines through your real windows.

It is a native Rust application (wgpu + winit + egui) built to run smoothly on a Raspberry Pi wall display.
One device can act as a **hub** that other devices – including browsers via a WebAssembly client – connect to.
The look is a clean, flat **blueprint style**, not photorealism. Nothing is tailored to a specific home:
everything house-specific lives in configuration and house files.

## Status

V1 feature-complete; the 1.0.0 release is being verified (see [the plan](docs/plan/README.md)). Not yet verified on a Raspberry Pi or a touch display.

| | |
|---|---|
| Install and roles | [docs/guide/install.md](docs/guide/install.md) |
| Your first house | [docs/guide/first-house.md](docs/guide/first-house.md) |
| Home Assistant | [docs/guide/home-assistant.md](docs/guide/home-assistant.md) |
| Hub, phones and browsers | [docs/guide/hub-and-web.md](docs/guide/hub-and-web.md), [remote access](docs/guide/remote-access.md) |
| Wall kiosk | [docs/guide/kiosk.md](docs/guide/kiosk.md) |
| Backups and moving | [docs/guide/backups.md](docs/guide/backups.md) |
| Architecture, extending | [docs/architecture.md](docs/architecture.md), [docs/dev/extending.md](docs/dev/extending.md) |
| Specification, decisions | [docs/SPEC.md](docs/SPEC.md), [docs/decisions/](docs/decisions/README.md) |

## Quick start

```sh
cargo build --release -p floorlight-app
./target/release/floorlight                       # standalone: Settings → Home Assistant → sign in
./target/release/floorlight --role hub+app        # a hub with its own window; phones pair by QR code
./target/release/floorlight --role client --connect hub.local:7420
```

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
