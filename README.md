# floorlight

[![CI](https://github.com/TexhFexLabs/floorlight/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/TexhFexLabs/floorlight/actions/workflows/ci.yml)

> ⚠️ **Early stage.** V1 features are complete and in owner testing; no release yet. Raspberry Pi performance is not verified on hardware.

floorlight shows your home as an interactive **3D model** and controls it through **Home Assistant**.
Orbit, pan and zoom the house with finger or mouse. Tap a lamp in the model and it switches – visible in the
**next frame**. Overlays float above devices (media players, room climate, weather stations, servers), lit lamps
glow, and the live sun shines through your real windows.

It is a native Rust application (wgpu + winit + egui) built to run smoothly on a Raspberry Pi wall display.
One device can act as a **hub** that other devices – including browsers via a WebAssembly client – connect to.
The look is calm and flat, not photorealistic: six themes (Obsidian, Papier, Graphit Lime, Terminal, Ember,
Blueprint Nacht), glass panels and one design system on the Mac, Linux and the web. Nothing is tailored to a
specific home: everything house-specific lives in configuration and house files.

| 3D view | Dashboard |
|---|---|
| ![The 3D view with the media and quick access pills](docs/img/3d.png) | ![The dashboard page](docs/img/dashboard.png) |
| **List** | **Settings** |
| ![The list page](docs/img/list.png) | ![The settings page](docs/img/settings.png) |

Screenshots from `floorlight --demo` (a built-in demo house with simulated devices).

## Status

| Area | State |
|---|---|
| Code | V1 features and extras complete (phases 1–7); the UI redesign (phase 8) is in progress, then the 1.0.0 release |
| Specification | [docs/SPEC.md](docs/SPEC.md) |
| Decisions (ADRs) | [docs/decisions/](docs/decisions/README.md) |
| Plan and progress | [docs/plan/README.md](docs/plan/README.md) |
| Performance | [docs/perf/v1.md](docs/perf/v1.md) |

## Documentation

| Guide | |
|---|---|
| [Install and first start](docs/guide/install.md) | build, roles, quick start per role, file locations |
| [Your first house](docs/guide/first-house.md) | import from Sweet Home 3D or draw it in the editor |
| [Connect Home Assistant](docs/guide/home-assistant.md) | sign in, tokens, what floorlight uses |
| [Home Assistant add-on](docs/guide/home-assistant-addon.md) | install in HA OS, sidebar panel, roles, connect the Mac app |
| [Clean slate](docs/guide/clean-slate.md) | remove every floorlight file, setting and secret before a fresh install |
| [More sources](docs/guide/sources.md) | another Home Assistant, Prometheus, Glances, Uptime Kuma |
| [Hub, clients and the web client](docs/guide/hub-and-web.md) | pairing, roles, phones |
| [Remote access](docs/guide/remote-access.md) | Tailscale or a reverse proxy |
| [Kiosk](docs/guide/kiosk.md) | wall display under cage |
| [Backups](docs/guide/backups.md) | automatic backups, `.floorlight` files |
| [Architecture](docs/architecture.md) | crates, data flow, threads, protocol |
| [Extending](docs/dev/extending.md) | new device kinds, overlays, data sources, importers |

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
