# Install floorlight

floorlight is one binary, `floorlight`. The same binary runs every role; the web client is embedded in it and served by the hub.

Every setup has one **hub**. The hub talks to Home Assistant, keeps the house and serves the other devices. Pick where the hub runs:

| Setup | The hub runs | Best for |
|---|---|---|
| [1. Home Assistant add-on](#1-home-assistant-add-on-recommended) (recommended) | inside Home Assistant OS | most people: no extra box, no token, open it from the HA sidebar |
| [2. Standalone hub](#2-standalone-hub) | on a small Linux box | HA without add-ons (Container, Core), or a hub apart from HA |
| [3. Hub with a display](#3-hub-with-a-display-wall-kiosk) | on a Linux box with a touch screen | a wall display that is also the hub |

Then connect your phone, tablet, Mac or Linux PC: [connect-devices.md](connect-devices.md).

## 1. Home Assistant add-on (recommended)

The hub runs as an add-on next to Home Assistant. A **floorlight** entry appears in the HA sidebar. You enter no HA address and no token, and HA's own remote access (for example Nabu Casa) works for the panel too.

```mermaid
flowchart LR
    subgraph haos["Home Assistant OS"]
        ha["Home Assistant"]
        addon["floorlight add-on<br/>(the hub)"]
        ha <-->|"Supervisor API"| addon
    end
    browser["Browser or HA app<br/>(floorlight in the sidebar)"] -->|"HA login, ingress"| ha
    ha -->|"ingress"| addon
    apps["Mac app, Linux app,<br/>kiosk display"] -->|"paired with a code,<br/>port 7420"| addon
```

1. In HA: **Settings → Add-ons → Add-on store → ⋮ → Repositories**, add `https://github.com/TexhFexLabs/floorlight-ha`.
2. Open **floorlight** in the store → **Install**.
3. **Start**. At its first start the add-on turns on **Show in sidebar** itself; turn it off on the add-on page if you prefer, it stays off.
4. Open **floorlight** in the HA sidebar.
5. Set up the house: **Draw the house** or **Import a house** ([first-house.md](first-house.md)).

HA administrators are floorlight admins; every other HA user is a controller. Needs Home Assistant OS or Supervised. Details and options: [home-assistant-addon.md](home-assistant-addon.md).

## 2. Standalone hub

The hub runs on its own small Linux box (a ZimaBoard, a NUC, a Raspberry Pi 5) as `floorlight --role hub` under systemd (`floorlight-hub.service`). It connects to Home Assistant with the HA address and a sign-in or a long-lived token. It serves the web client and paired apps on port **7420**.

```mermaid
flowchart LR
    ha["Home Assistant"]
    subgraph box["Linux box"]
        hub["floorlight --role hub<br/>(floorlight-hub.service)"]
    end
    hub -->|"HA address +<br/>sign-in or token"| ha
    browser["Phone or tablet browser"] -->|"web client, paired,<br/>port 7420"| hub
    apps["Mac app, Linux app,<br/>kiosk display"] -->|"paired with a code,<br/>port 7420"| hub
```

Install the `.deb`, enable the service, pair your first device and connect HA: [hub-and-web.md](hub-and-web.md).

## 3. Hub with a display (wall kiosk)

The same Linux box with a touch screen. floorlight runs full screen under [cage](https://github.com/cage-kiosk/cage), started by `floorlight-kiosk.service`. With the start role **Hub with app** the display is the hub at the same time; phones and the Mac still connect to it on port 7420.

```mermaid
flowchart LR
    ha["Home Assistant"]
    subgraph box["Linux box with a touch screen"]
        kiosk["floorlight hub + app<br/>full screen under cage<br/>(floorlight-kiosk.service)"]
    end
    kiosk -->|"HA address +<br/>sign-in or token"| ha
    browser["Phone or tablet browser"] -->|"web client, paired,<br/>port 7420"| kiosk
    apps["Mac app, Linux app"] -->|"paired with a code,<br/>port 7420"| kiosk
```

A display can also be a plain client of another hub (the add-on or a standalone hub). Setup for both: [kiosk.md](kiosk.md).

## Downloads

Each [GitHub release](https://github.com/TexhFexLabs/floorlight/releases) has:

| File | For |
|---|---|
| `floorlight_*_amd64.deb`, `floorlight_*_arm64.deb` | Debian, Ubuntu, Raspberry Pi OS: the binary, `floorlight-hub.service`, `floorlight-kiosk.service` and the backlight udev rule |
| `floorlight-<version>-x86_64-unknown-linux-gnu.tar.gz`, `…-aarch64-unknown-linux-gnu.tar.gz` | other Linux systems: the binary plus `packaging/systemd/` and `packaging/udev/` |
| `floorlight-<version>-macos.zip` | the macOS app (Apple Silicon), see [connect-devices.md](connect-devices.md#macos-app) |

The add-on needs none of these; Home Assistant pulls its image.

Raspberry Pi performance is not verified on hardware yet.

## Build from source

You need Rust (the version in `rust-toolchain.toml`, installed by `rustup`). For the embedded web client you also need the `wasm32-unknown-unknown` target plus `wasm-bindgen-cli` (same version as in `Cargo.lock`) and `wasm-opt` from binaryen; `cargo xtask web-build` tells you what is missing.

```sh
git clone https://github.com/TexhFexLabs/floorlight
cd floorlight
cargo xtask web-build                      # builds the web client into dist/
FLOORLIGHT_REQUIRE_WEB=1 cargo build --release -p floorlight-app
./target/release/floorlight
```

Without `cargo xtask web-build`, the binary still works but the hub has no web client to serve (`FLOORLIGHT_REQUIRE_WEB=1` turns that into a build error).

Linux needs a Vulkan or GLES driver (Mesa) and either Wayland or X11. macOS uses Metal.

## Roles

| Role | Start with | What it does |
|---|---|---|
| standalone (default) | `floorlight` | one screen, talks to Home Assistant itself |
| hub | `floorlight --role hub` | headless: talks to HA and serves native clients and browsers on port 7420 |
| hub + app | `floorlight --role hub+app` | a hub that also shows the house on its own screen (a wall display that others connect to) |
| client | `floorlight --role client --connect <hub-ip>:7420` | a screen that gets everything from a hub; it never sees the HA token |
| web | open `http://<hub-ip>:7420/` in a browser | the same UI as WebAssembly, served by the hub |

The start role can also be stored in **Settings → This device → Start**, so a plain `floorlight` starts in the stored role.

**Try it without a hub:** `floorlight` on your laptop opens with an empty house. Connect HA in **Settings → Home Assistant** ([home-assistant.md](home-assistant.md)), then draw or import the house ([first-house.md](first-house.md)). `floorlight --demo` shows a built-in demo house with simulated devices.

## Where files live

| What | Path (Linux and macOS) |
|---|---|
| this device's settings (a local copy when it is a hub client) | `~/.config/floorlight/config.toml` |
| hub-wide settings (HA address, dashboards, thresholds) | `~/.config/floorlight/hub.toml` |
| HA token, hub pairing (0600) | `~/.config/floorlight/credentials.toml` (or the macOS keychain, see ADR 0039) |
| houses | `~/.config/floorlight/houses/*.ron` |
| themes | `~/.config/floorlight/themes/*.toml` |
| paired devices, device settings ([device-settings.md](device-settings.md)), hub certificate | `~/.config/floorlight/hub/` |
| backups | `~/.local/share/floorlight/backups/` |
| cache (artwork) | `~/.cache/floorlight/` |

`XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME` move these. The add-on keeps all of this in its `/data` folder instead.

## Environment variables

| Variable | Effect |
|---|---|
| `FLOORLIGHT_LANG` | `de` or `en`; beats the system locale and the stored language |
| `FLOORLIGHT_LOG` | log filter, e.g. `info,floorlight_hub=debug` |
| `FLOORLIGHT_HA_URL` | HA WebSocket URL, beats `hub.toml` |
| `FLOORLIGHT_CREDENTIALS` | another `credentials.toml` |
| `FLOORLIGHT_CA_FILE` | an extra CA for HA over HTTPS with a private CA |

## Update

- **Add-on:** Home Assistant offers the update like for any other add-on.
- **Everything else:** replace the binary (or install the new `.deb`) and restart.

Hub and clients must run the same major version; a client with another version says so instead of connecting. House files are migrated on load and backed up first ([backups.md](backups.md)).

To start over from nothing, see [clean-slate.md](clean-slate.md).
