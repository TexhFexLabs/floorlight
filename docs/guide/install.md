# Install

floorlight is one binary. It runs on Linux (x86_64, aarch64) and macOS; browsers reach it through a hub.

## From source

Requirements: Rust (the version in `rust-toolchain.toml`), a GPU driver with Vulkan (Linux) or Metal (macOS).

```sh
git clone https://github.com/TexhFexLabs/floorlight
cd floorlight
cargo build --release -p floorlight-app
./target/release/floorlight
```

With the browser client built in (needed for phones and tablets):

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked
# plus binaryen for wasm-opt: brew install binaryen / apt install binaryen
cargo xtask web-build
cargo build --release -p floorlight-app --features web
```

Optional features: `keyring` (the HA token in the macOS Keychain), `file-dialog` (on by default; native open/save dialogs).

## Where floorlight keeps its files

| What | Linux | macOS |
|---|---|---|
| Settings (`config.toml`, `hub.toml`) | `~/.config/floorlight/` | `~/Library/Application Support/floorlight/` |
| Credentials (`credentials.toml`, mode 0600) | same folder | same folder |
| Houses | `…/floorlight/houses/*.ron` | same |
| Backups | `~/.local/share/floorlight/backups/` | `~/Library/Application Support/floorlight/backups/` |

You never need to edit these files: everything is in **Settings** (⚙ top right).

## Roles

| Role | Start | What it is |
|---|---|---|
| Standalone | `floorlight` | One device talks to Home Assistant itself |
| Hub with app | `floorlight --role hub+app` | Talks to HA and serves other devices and browsers, with its own window |
| Hub | `floorlight --role hub` | The same without a window (a server, a ZimaBoard) |
| Client | `floorlight --role client --connect hub.local:7420` | A window whose house and states come from a hub |

The role can also be chosen in **Settings → This device → Start as**; the flags win.

Next: [your first house](first-house.md), [Home Assistant](home-assistant.md), [hub and web](hub-and-web.md), [kiosk](kiosk.md), [backups](backups.md).
