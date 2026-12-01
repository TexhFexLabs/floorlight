# Hub, clients and the web client

A **hub** owns the HA connection and the house. Native clients and browsers connect to it on port 7420 (`--port` changes it).

## Start a hub

```sh
floorlight --role hub          # headless, e.g. on a home server
floorlight --role hub+app      # a hub that also shows the house (wall display)
```

On the first start the hub prints a one-time **admin** pairing code to its log. More codes:

```sh
floorlight hub pair --role viewer|controller|admin
```

or in the app: **Settings → Devices → issue a code** (admins also reach it from the connection dot at the bottom of the rail and from the command palette, "Pair a device"). The code has a copy button, a live countdown of its 5 minutes and a QR code for phones.

| Role | May |
|---|---|
| viewer | look |
| controller | look and switch |
| admin | also edit the house and change settings |

Codes are valid for 5 minutes. Devices can be listed and revoked in **Settings → Devices**.

## Native clients

```sh
floorlight pair --connect server:7420 --code 123456 --name laptop
floorlight --role client --connect server:7420
```

`pair` shows the hub's certificate fingerprint; compare it with the one in the hub's log or settings. The client pins that certificate, so native traffic is always encrypted.

## Browsers and phones

Open `http://<hub>:7420/` (or `https://` when the hub has TLS, see below). Enter the pairing code on the page, or scan the QR code from **Settings → Devices**: it opens the pairing page with the code filled in. On a phone you can add the page to the home screen (PWA, needs HTTPS).

Without HTTPS, browsers disable WebGPU and PWA install; the web client then uses WebGL2 and still works, just slower. For full speed and for access from outside your home, put the hub behind Tailscale or a reverse proxy: [remote-access.md](remote-access.md). Never expose the hub directly to the internet.

## Settings: hub-wide and per device

| Hub-wide (`hub.toml`, admins only) | Per device (`config.toml` or the browser) |
|---|---|
| HA connection, houses, dashboards, themes, thresholds | role and hub address, language, quality, marker density, kiosk settings, start view |

### Themes

The hub ships six themes: Obsidian (the default dark theme), Graphit Lime, Terminal, Ember, Blueprint Nacht and Papier (the default light theme). An admin picks the dark and the light theme and the mode (Auto, Dark, Light) in Settings → Hub. Settings that still name the old "Blueprint dark" or "Blueprint light" switch to Blueprint Nacht and Papier on the next start.

Your own themes are TOML files in `themes/` next to `hub.toml` (or imported in the settings):

```toml
name = "My theme"
dark = true
font = "sans"            # or "mono": every text in the monospace font

[colors]                 # sRGB hex
background = "#050506"   # the nine core colours
wall = "#d9dce3"
floor = "#141518"
block = "#8b8f99"
edge = "#e9ecf2"
accent = "#f4f4f5"
text = "#ededef"
panel = "#111113"
warn = "#f5a524"
# optional; derived from the core colours when missing:
# surface, card, dim, faint, on_accent, ok, alert, info, glow
```

A missing core colour comes from the default theme of the same base. Dimmed and faint text are lightened or darkened as needed so they stay readable on the panel.

### Active house

The hub serves one house file at a time. In **Settings → Hub**, an admin picks it from the `.ron` files in the houses folder (`houses/` in the configuration folder, or `houses_dir` in `hub.toml`). The switch needs no restart: every connected device, native or browser, shows the chosen house at once, and `hub.toml` stores it as `house` for the next start (a `--house` on the command line still wins). Edits are saved on every change, so nothing is lost by switching; a house that was never saved (a fresh start or an import) is written to its file first. A name that is not in the folder is refused with a message, and the served house stays as it was.
