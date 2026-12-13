# Standalone hub and the web client

A **hub** owns the HA connection and the house. Native clients and browsers connect to it on port 7420 (`--port` changes it). This guide sets up a hub on its own Linux box (setup 2 in [install.md](install.md)). On Home Assistant OS the [add-on](home-assistant-addon.md) is the easier way.

## Install on Debian, Ubuntu or Raspberry Pi OS

1. Download the `.deb` for your machine (`amd64` or `arm64`) from [GitHub Releases](https://github.com/TexhFexLabs/floorlight/releases) and install it:
   ```sh
   sudo apt install ./floorlight_*_amd64.deb
   ```
   It installs `floorlight` to `/usr/bin` and the units `floorlight-hub.service` and `floorlight-kiosk.service` (not enabled). On another distribution, unpack the tarball, copy `floorlight` to `/usr/local/bin` and `packaging/systemd/floorlight-hub.service` to `/etc/systemd/system/`.
2. Create the user the service runs as, then start the hub:
   ```sh
   sudo useradd --create-home floorlight
   sudo systemctl enable --now floorlight-hub.service
   ```
3. Read the one-time **admin pairing code** from the log:
   ```sh
   journalctl -u floorlight-hub
   ```
4. Pair your first device with that code as an admin: the Mac or Linux app, or a browser at `http://<hub-ip>:7420/` ([connect-devices.md](connect-devices.md)).
5. On that device, open **Settings → Home Assistant**, enter the HA address (for example `http://homeassistant.local:8123`) and sign in, or paste a long-lived token ([home-assistant.md](home-assistant.md)). The token is stored on the hub only.
6. Draw or import the house ([first-house.md](first-house.md)).

The hub needs the network and its own home directory, nothing else; the unit is hardened accordingly. Its files are in `/home/floorlight/.config/floorlight/` ([install.md](install.md#where-files-live)).

## Start a hub by hand

```sh
floorlight --role hub          # headless, e.g. on a home server
floorlight --role hub+app      # a hub that also shows the house (wall display)
```

On the first start the hub prints a one-time **admin** pairing code to its log. More codes:

```sh
floorlight hub pair --role viewer|controller|admin
```

or in the app: **Settings → Devices → New pairing code**. Codes, roles, the fingerprint check and every kind of client: [connect-devices.md](connect-devices.md).

## The web client

The hub serves the web client on the same port, 7420. Open `http://<hub-ip>:7420/` and pair with a code ([connect-devices.md](connect-devices.md#phone-and-tablet)). For HTTPS and access from outside your home, put the hub behind Tailscale or a reverse proxy: [remote-access.md](remote-access.md). Never expose the hub directly to the internet.

The hub setting `web` (on by default) switches the browser client off; native clients are not affected.

## Settings: hub-wide and per device

| Hub-wide (`hub.toml`, admins only) | Per device (kept by the hub, [device-settings.md](device-settings.md)) |
|---|---|
| HA connection, houses, dashboards, own themes, thresholds, the defaults for every device | name, language, quality, theme, marker density, kiosk settings, start view, location room, UI size, hidden rooms, notifications, announcements |

The role and the hub address stay in the device's own `config.toml` (or the browser), because the device needs them before it reaches the hub.

### Themes

The hub ships eleven themes: Mono Dark (the default dark theme), Mono Light (the default light theme), Obsidian, Papier, Graphit Lime, Terminal, Ember, Blueprint Nacht, Neon, Fjord and Sand. Obsidian, Neon, Fjord and Blueprint Nacht are dark, Papier and Sand are light. Each device picks its own mode (Auto, Dark, Light) and its dark and light theme, in the **Theme** menu at the right of the navigation tabs or in Settings → This device; Auto is light by day and dark after sunset. The pickers in Settings → Hub set the default for every device that has not picked its own. Settings that still name the old "Blueprint dark" or "Blueprint light" switch to Blueprint Nacht and Papier on the next start.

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
# surface, card, dim, faint, on_accent, ok, alert, info, glow,
# outdoor_floor (the floor of outdoor areas such as a terrace)
# glass = "#rrggbbaa"    # kept for old theme files; design system v2 draws no glass
```

Two optional top-level keys go above `[colors]`: `edge_glow = 0.5` (0–1) gives the scene the neon plan look at every quality level: a soft halo around the edge lines, darker wall and object bodies and brighter lamp pools, as Neon (0.6) and Mono Dark (0.4) do. Quality Ultra adds a wider glow on top.

A missing core colour comes from the default theme of the same base. Dimmed and faint text are lightened or darkened as needed so they stay readable on the panel.

### Active house

The hub serves one house file at a time. In **Settings → Hub**, an admin picks it from the `.ron` files in the houses folder (`houses/` in the configuration folder, or `houses_dir` in `hub.toml`). The switch needs no restart: every connected device, native or browser, shows the chosen house at once, and `hub.toml` stores it as `house` for the next start (a `--house` on the command line still wins). Edits are saved on every change, so nothing is lost by switching; a house that was never saved (a fresh start or an import) is written to its file first. A name that is not in the folder is refused with a message, and the served house stays as it was.
