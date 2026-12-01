# Install and first start

floorlight is one binary, `floorlight`. The same binary runs every role; the web client is embedded in it and served by the hub.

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

## macOS app

Each release has `floorlight-<version>-macos.zip` (Apple Silicon) with `floorlight.app`. Unzip it and move the app to `/Applications`. macOS is for running and trying floorlight, not for a wall display.

The app is not signed, so Gatekeeper blocks the first start. Either right-click the app → **Open** → **Open**, or remove the quarantine flag once:

```sh
xattr -dr com.apple.quarantine /Applications/floorlight.app
```

The app starts in the stored role (standalone by default). For flags such as `--role hub`, run the binary inside it: `/Applications/floorlight.app/Contents/MacOS/floorlight --role hub`.

## Roles

| Role | Start with | What it does |
|---|---|---|
| standalone (default) | `floorlight` | one screen, talks to Home Assistant itself |
| hub | `floorlight --role hub` | headless: talks to HA and serves native clients and browsers on port 7420 |
| hub + app | `floorlight --role hub+app` | a hub that also shows the house on its own screen (a wall display that others connect to) |
| client | `floorlight --role client --connect hub.local:7420` | a screen that gets everything from a hub; it never sees the HA token |
| web | open `https://<hub>:7420/` in a browser | the same UI as WebAssembly, served by the hub |

The start role can also be stored in **Settings → This device → Start**, so a plain `floorlight` starts in the stored role.

## Quick start per role

**Standalone** (try it on your laptop):
1. `floorlight` opens with an empty house.
2. **Settings → Home Assistant** (rail, or the tab bar on a phone): enter your HA address and sign in (or paste a long-lived token). See [home-assistant.md](home-assistant.md).
3. Draw your house or import one: [first-house.md](first-house.md).

**Hub on a server, clients elsewhere:**
1. On the server: `floorlight --role hub`. On first start it prints a one-time **admin pairing code** to its log.
2. On your laptop: `floorlight pair --connect server:7420 --code 123456`, compare the fingerprint it shows with the hub's log, then `floorlight --role client --connect server:7420`.
3. Sign in to HA from that client (Settings → Home Assistant); the token is stored on the hub only.
4. Browsers: see [hub-and-web.md](hub-and-web.md).

**Wall display (kiosk):** see [kiosk.md](kiosk.md).

## Where files live

| What | Path (Linux and macOS) |
|---|---|
| per-device settings | `~/.config/floorlight/config.toml` |
| hub-wide settings (HA address, dashboards, thresholds) | `~/.config/floorlight/hub.toml` |
| HA token, hub pairing (0600) | `~/.config/floorlight/credentials.toml` (or the macOS keychain, see ADR 0039) |
| houses | `~/.config/floorlight/houses/*.ron` |
| themes | `~/.config/floorlight/themes/*.toml` |
| paired devices, hub certificate | `~/.config/floorlight/hub/` |
| backups | `~/.local/share/floorlight/backups/` |
| cache (artwork) | `~/.cache/floorlight/` |

`XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME` move these.

## Environment variables

| Variable | Effect |
|---|---|
| `FLOORLIGHT_LANG` | `de` or `en`; beats the system locale and the stored language |
| `FLOORLIGHT_LOG` | log filter, e.g. `info,floorlight_hub=debug` |
| `FLOORLIGHT_HA_URL` | HA WebSocket URL, beats `hub.toml` |
| `FLOORLIGHT_CREDENTIALS` | another `credentials.toml` |
| `FLOORLIGHT_CA_FILE` | an extra CA for HA over HTTPS with a private CA |

## Update

Replace the binary and restart. Hub and clients must run the same major version; a client with another version says so instead of connecting. House files are migrated on load and backed up first ([backups.md](backups.md)).
