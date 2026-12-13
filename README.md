<img src="assets/brand/png/floorlight-128.png" width="96" alt="The floorlight app icon: an open box with a lit floor" align="right">

# floorlight

[![CI](https://github.com/TexhFexLabs/floorlight/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/TexhFexLabs/floorlight/actions/workflows/ci.yml)
[![Live Demo](https://img.shields.io/badge/Live%20Demo-Try%20in%20Browser-38bdf8)](https://texhfexlabs.github.io/floorlight/)

> Version 1.3.0-rc.3 (release candidate). Raspberry Pi performance is not verified on hardware yet.

floorlight shows your home as an interactive **3D model** and controls it through **Home Assistant**.
Orbit, pan and zoom the house with finger or mouse. Tap a lamp in the model and it switches, visible in the
**next frame**. Overlays float above devices (media players, room climate, weather stations, servers), lit lamps
glow, and the live sun shines through your real windows. Tap a room for all its devices at once, hold and
drag a lamp to dim it, see camera snapshots, who is in which room, power and energy, running appliances, the
robot vacuum, and any sensor as a heatmap.

It is a native Rust application (wgpu + winit + egui). One **hub** talks to Home Assistant; browsers, phones,
the Mac and Linux apps and wall displays connect to it. The look is a clean, monochrome web-app style, not photorealistic: eleven themes
(Mono Dark and Mono Light by default, plus Obsidian, Papier, Graphit Lime, Terminal, Ember, Blueprint Nacht, Neon, Fjord, Sand), each screen with its own, solid panels and one design system on the
Mac, Linux and the web. Nothing is tailored to a specific home: everything house-specific lives in configuration
and house files.

> [!TIP]
> ### [Try the Live Demo in your browser →](https://texhfexlabs.github.io/floorlight/)
>
> **No install, no account, no server required** — runs 100% locally in your browser via WebAssembly (WebGPU / WebGL2).
> Orbit a furnished flat with an outdoor terrace and double patio doors, toggle & dim lights, inspect room climate heatmaps, active media players & the homelab rack, switch all nine themes, or try the built-in house editor. Everything stays in browser memory — refresh the page at any time to reset.
> Add [`?tour`](https://texhfexlabs.github.io/floorlight/?tour) for a hands-free tour, or `?lang=de` for German.

| 3D view | Dashboard |
|---|---|
| ![The 3D view with the media and quick access pills](docs/img/3d.png) | ![The dashboard page](docs/img/dashboard.png) |
| **List** | **Settings** |
| ![The list page](docs/img/list.png) | ![The settings page](docs/img/settings.png) |

Screenshots from `floorlight --demo` (a built-in demo house with simulated devices).

## Quick start: the Home Assistant add-on

On Home Assistant OS (or Supervised):

1. **Settings → Add-ons → Add-on store → ⋮ → Repositories**, add `https://github.com/TexhFexLabs/floorlight-ha`.
2. Open **floorlight** in the store → **Install**.
3. Turn on **Show in sidebar** → **Start**.
4. Open **floorlight** in the HA sidebar.
5. Set up the house: **Draw the house** in the editor or **Import a house** (Sweet Home 3D, `.ron`, `.floorlight`).

You enter no HA address and no token. It works wherever your HA works, including over Nabu Casa.
HA administrators are floorlight admins; every other HA user is a controller.
Details: [docs/guide/home-assistant-addon.md](docs/guide/home-assistant-addon.md).

## Three ways to run it

Every setup has one hub. It talks to Home Assistant and serves every other device.

| Setup | The hub runs | Guide |
|---|---|---|
| **1. Home Assistant add-on** (recommended) | inside Home Assistant OS; open it from the HA sidebar | [home-assistant-addon.md](docs/guide/home-assistant-addon.md) |
| **2. Standalone hub** | on a small Linux box (ZimaBoard, NUC, Raspberry Pi 5): `floorlight --role hub`, `.deb` with `floorlight-hub.service`; connects to HA with its address and a sign-in or token | [hub-and-web.md](docs/guide/hub-and-web.md) |
| **3. Hub with a display** | the same box with a touch screen, full screen under `cage` (`floorlight-kiosk.service`) | [kiosk.md](docs/guide/kiosk.md) |

```mermaid
flowchart TB
    subgraph s1["1. Home Assistant add-on (recommended)"]
        direction LR
        ha1["Home Assistant OS"] <-->|"Supervisor API"| a1["floorlight add-on<br/>(hub)"]
        p1["Browser or HA app<br/>sidebar panel"] -->|"HA login, ingress<br/>(also Nabu Casa)"| ha1
        m1["Mac / Linux app,<br/>kiosk display"] -->|"paired, port 7420"| a1
    end
    subgraph s2["2. Standalone hub"]
        direction LR
        h2["Linux box<br/>floorlight --role hub"] -->|"address + sign-in<br/>or token"| ha2["Home Assistant"]
        p2["Phone or tablet<br/>browser"] -->|"web client, paired,<br/>port 7420"| h2
        m2["Mac / Linux app,<br/>kiosk display"] -->|"paired, port 7420"| h2
    end
    subgraph s3["3. Hub with a display"]
        direction LR
        h3["Linux box + touch screen<br/>hub + app under cage"] -->|"address + sign-in<br/>or token"| ha3["Home Assistant"]
        p3["Phone or tablet<br/>browser"] -->|"web client, paired,<br/>port 7420"| h3
        m3["Mac / Linux app"] -->|"paired, port 7420"| h3
    end
```

More on each setup and the downloads: [docs/guide/install.md](docs/guide/install.md).

## Connect your devices

- **Phone or tablet:** with the add-on, the **floorlight** entry in the HA app or browser. With a standalone hub, open `http://<hub-ip>:7420/` and pair with a 6-digit code (**Settings → Devices → New pairing code**).
- **macOS app:** download `floorlight-<version>-macos.zip` from [Releases](https://github.com/TexhFexLabs/floorlight/releases), move **floorlight.app** to Applications, first start → **Connect to a hub** → `<hub-ip>:7420` → code → check the fingerprint. The app is not signed; see the guide for the first start.
- **Linux app:** the tarball or `.deb`, then `floorlight --role client --connect <hub-ip>:7420` after pairing.
- **Away from home:** HA's remote access for the add-on panel; Tailscale or a reverse proxy for a standalone hub ([remote-access.md](docs/guide/remote-access.md)).

Roles (viewer, controller, admin), codes and the fingerprint check: [docs/guide/connect-devices.md](docs/guide/connect-devices.md).

**Automation / API:** `GET` and `PUT /api/house` on port 7420 with a paired device's token read and replace the house ([house-api.md](docs/guide/house-api.md)).

## AI skills

[`skills/`](skills/) has skills for AI agents such as Claude Code:

- `floorlight-help`: answers questions about using and setting up floorlight;
- `floorlight-floorplan`: helps turn a floor plan into a house file;
- `floorlight-developer`: helps work on the floorlight code.

To use one with Claude Code, copy its folder to `~/.claude/skills/` (all projects) or to `.claude/skills/` in a project.

## Documentation

| Guide | |
|---|---|
| [Install](docs/guide/install.md) | the three setups, downloads, build from source, roles, file locations |
| [Home Assistant add-on](docs/guide/home-assistant-addon.md) | install in HA OS, sidebar panel, roles, options |
| [Standalone hub and the web client](docs/guide/hub-and-web.md) | `.deb`, systemd, themes, active house |
| [Device settings](docs/guide/device-settings.md) | every screen's own settings, defaults and locks, location room, UI size, hidden rooms, announcements |
| [Kiosk](docs/guide/kiosk.md) | wall display under cage, as the hub or as a client |
| [Connect your devices](docs/guide/connect-devices.md) | phones, the Mac and Linux apps, pairing codes, roles |
| [iPhone and iPad app](docs/guide/ios.md) | build it with Xcode, pair, remote access through Home Assistant, RoomPlan |
| [Deep links](docs/guide/deep-links.md) | open floorlight at a room or device from a notification |
| [Remote access](docs/guide/remote-access.md) | Tailscale or a reverse proxy |
| [Your first house](docs/guide/first-house.md) | import from Sweet Home 3D, scan with RoomPlan or draw it in the editor, floor-plan underlay |
| [House features](docs/guide/house-features.md) | room control, dragging lamps and blinds, cameras, people, energy, appliances, vacuum, heatmap sources |
| [Connect Home Assistant](docs/guide/home-assistant.md) | sign in, tokens, what floorlight uses |
| [House API](docs/guide/house-api.md) | read and replace the house over HTTP |
| [More sources](docs/guide/sources.md) | another Home Assistant, Prometheus, Glances, Uptime Kuma |
| [Backups](docs/guide/backups.md) | automatic backups, `.floorlight` files |
| [Clean slate](docs/guide/clean-slate.md) | remove every floorlight file, setting and secret before a fresh install |
| [Architecture](docs/architecture.md) | crates, data flow, threads, protocol |
| [Extending](docs/dev/extending.md) | new device kinds, overlays, data sources, importers |

Target platforms: Linux x86_64 and aarch64 (Raspberry Pi 5 target, Pi 4 minimum, not yet verified on hardware),
macOS (Apple Silicon) for using and testing, modern browsers via the hub, Home Assistant OS (amd64, aarch64) as an add-on.

## Project status

| Area | Where |
|---|---|
| Specification | [docs/SPEC.md](docs/SPEC.md) |
| Decisions (ADRs) | [docs/decisions/](docs/decisions/README.md) |
| Changes per version | [CHANGELOG.md](CHANGELOG.md) |
| Performance | [docs/perf/v1.md](docs/perf/v1.md) |
| Changes | [CHANGELOG.md](CHANGELOG.md) |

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

See [CONTRIBUTING.md](CONTRIBUTING.md). AI agents: start with the developer skill [skills/floorlight-developer/](skills/floorlight-developer/SKILL.md). Security issues: [SECURITY.md](SECURITY.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you,
as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
