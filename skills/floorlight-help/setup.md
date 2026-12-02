# Setup

Sources: `docs/guide/install.md`, `docs/guide/home-assistant-addon.md`,
`docs/guide/home-assistant.md`, `docs/guide/hub-and-web.md`, `docs/guide/kiosk.md`,
`docs/guide/remote-access.md`, `deploy/addon/repo/floorlight/DOCS.md`, `docs/SPEC.md` §3 and §8.6.

## Contents
- [Which setup?](#which-setup)
- [A. Home Assistant add-on (recommended)](#a-home-assistant-add-on-recommended)
- [B. Standalone hub on a Linux box](#b-standalone-hub-on-a-linux-box)
- [C. Hub with a display (kiosk)](#c-hub-with-a-display-kiosk)
- [Connecting devices](#connecting-devices)
- [User roles](#user-roles)
- [Home Assistant connection](#home-assistant-connection)
- [Remote access](#remote-access)
- [Process roles of the binary](#process-roles-of-the-binary)
- [Where files live](#where-files-live)
- [Updating](#updating)

## Which setup?

| Situation | Setup |
|---|---|
| Home Assistant OS or Supervised | **A. Add-on** (recommended): no HA address, no token, sidebar panel, data in HA backups |
| HA Container / Core, or a separate home server | **B. Hub** on a Linux box (`floorlight --role hub`) |
| A wall display | **C. Kiosk**: a screen under `cage`, as a client of a hub or as a hub with its own screen (`hub+app`) |
| Only trying it | `floorlight --demo` (demo house, simulated devices, no HA) |

Target platforms: Linux x86_64 and aarch64 (Raspberry Pi 5 target, Pi 4 minimum — not yet
verified on Pi hardware), macOS (Apple Silicon) for running and trying, modern browsers via the
hub. No Windows build.

## A. Home Assistant add-on (recommended)

Install (guide: `docs/guide/home-assistant-addon.md`):

1. In HA: **Settings → Add-ons → Add-on store → ⋮ → Repositories**, add
   `https://github.com/TexhFexLabs/floorlight-ha`.
2. Open **floorlight** in the store → **Install**.
3. Turn on **Show in sidebar** → **Start**.
4. Open **floorlight** in the HA sidebar.
5. On the first-run page **"Set up your house"** (shown to HA admins): **Draw the house** or
   **Import a house**.

Facts:
- The hub talks to HA through the Supervisor with the add-on's own token. The HA page in
  floorlight's settings says "Through the Home Assistant add-on (Supervisor). No sign-in needed."
- The panel reaches the hub through HA's ingress (port 7421, only the Supervisor proxy may
  connect). The panel needs **no pairing**; the HA user decides the role.
- Architectures: amd64 and aarch64.
- Houses, settings, pairings and the hub certificate live in the add-on's `/data`; they are part
  of HA backups and survive add-on updates. Uninstalling the add-on deletes `/data`.

Add-on options (HA: the add-on's **Configuration** tab):

| Option (UI name / key) | Default | Meaning |
|---|---|---|
| Log level / `log_level` | `info` | `trace`, `debug`, `info`, `warn`, `error` |
| Panel / `web` | on | serve the panel in the sidebar |
| Port for apps / `direct_port` | on | open port 7420 for paired apps (Mac, Linux, kiosk); off = only the panel |
| Admin users (fallback) / `admin_users` | empty | HA user ids that are admins when the add-on cannot read HA's user list |

Everything else (themes, notifications, quick access, data sources) is in floorlight's own
**Settings** inside the panel.

## B. Standalone hub on a Linux box

Guides: `docs/guide/install.md`, `docs/guide/hub-and-web.md`.

1. Get the binary (GitHub Releases has `.deb` packages for amd64 and arm64 and tarballs; or build
   from source, see `docs/guide/install.md`). A Linux machine that shows the app needs a Vulkan
   or GLES driver (Mesa) and Wayland or X11.
2. Start it: `floorlight --role hub` (headless). On the first start it prints a one-time
   **admin pairing code** to its log.
3. Pair a first device with that code (see [Connecting devices](#connecting-devices)).
4. From that device: **Settings → Home Assistant**, enter the HA address and sign in, or paste a
   long-lived token (see [Home Assistant connection](#home-assistant-connection)). The token is
   stored on the hub only.
5. Add a house: **Import …** or draw it in the editor (see using.md).

More pairing codes on the hub machine: `floorlight hub pair --role viewer|controller|admin`.
The hub listens on 7420; `--port` changes it (also **Settings → Hub → Port**, takes effect after a
restart). With a `.deb` the service unit is `floorlight-hub`.

## C. Hub with a display (kiosk)

Guide: `docs/guide/kiosk.md`.

- `floorlight --role hub+app` is a hub that also shows the house on its own screen. A wall screen
  can also be a plain client: `floorlight --role client --connect hub.local:7420`.
- Kiosk mode: start with `--kiosk` under `cage` via systemd (`packaging/systemd/floorlight-kiosk.service`).
  Steps in the guide: install `cage`, install the binary, create a `floorlight` user in groups
  `video,input,render`, pair it (`sudo -u floorlight floorlight pair --connect hub.local:7420 --code 123456`)
  or import a bundle from USB (`floorlight import /media/usb/setup.floorlight`), optional udev rule
  for the backlight, enable the service.
- To start as a client without flags: **Settings → This device → Start → Start as: Client of a hub**
  plus the **Hub address**; the service then needs only `--kiosk`.
- Kiosk behaviour: full screen, cursor hides after 3 s; the full editor is not reachable (a
  PIN-protected touch editor is, with `--touch-editor`); imports use a file browser on `/media`;
  on-screen keyboard; after 2 min idle back to the start view, after 5 min dim to 20 %; inside the
  night window the screen turns off; the first touch on a dimmed or dark screen only wakes it.
- A kiosk that may edit is paired as **Admin** and protected by the touch PIN.

## Connecting devices

### Make a pairing code
- **In the app or panel (admin):** **Settings → Devices**, section **"New pairing code for:"** →
  press **Viewer**, **Controller** or **Admin**. A 6-digit code appears with **Copy code**, a
  countdown and a QR code ("Or scan this with the phone to pair it:"), plus the certificate
  fingerprint ("Native clients show this certificate fingerprint while pairing; it must match:").
  Admins also find **Pair a device** in the connection-dot popover at the bottom of the rail and
  in the command palette (Cmd/Ctrl+K).
- **On the hub machine:** `floorlight hub pair --role viewer|controller|admin`; the first admin
  code is in the hub's log on first start.
- Codes are valid for **5 minutes** and work **once**.

### Browser or phone
1. Open `http://<hub>:7420/` (or `https://…` behind a proxy / Tailscale). Unpaired browsers land
   on the pairing page; or scan the QR code from **Settings → Devices**, which fills in the code.
2. Enter the code and a device name → **Pair**. The browser keeps a cookie (`fl_token`, 400 days).
3. On a phone you can add the page to the home screen (needs HTTPS).
- Under the add-on, HA users simply use the **floorlight** sidebar panel (no pairing). Pairing is
  for apps on port 7420.

### macOS app
1. Download `floorlight-<version>-macos.zip` (Apple Silicon) from the release, unzip, move
   `floorlight.app` to `/Applications`.
2. The app is unsigned: right-click → **Open** → **Open**, or
   `xattr -dr com.apple.quarantine /Applications/floorlight.app`.
3. First start → **Connect to a hub** → `<hub or HA host IP>:7420` → enter the code → compare the
   certificate fingerprint with the one shown next to the code → **Pair**.
- For flags, run `/Applications/floorlight.app/Contents/MacOS/floorlight --role …`.
- macOS is for running and trying floorlight, not for a wall display.

### Linux app (native client)
```sh
floorlight pair --connect server:7420 --code 123456 --name laptop
floorlight --role client --connect server:7420
```
`pair` shows the hub's certificate fingerprint; compare it with the hub's log or **Settings →
Devices**. The client pins that certificate, so native traffic is always encrypted.

### Managing devices
**Settings → Devices** lists paired devices; **Revoke** (then **Really revoke**) removes one. A
revoked browser tab goes back to the pairing page.

## User roles

| Role | UI label | May |
|---|---|---|
| viewer | **Viewer** | look (controls, quick chips and the media pill are shown disabled) |
| controller | **Controller** | look and switch |
| admin | **Admin** | also edit the house, change settings, pair devices |

Under the add-on: HA **administrators** are floorlight admins, every other HA user is a
controller. The add-on re-reads HA's user list every few minutes; if it cannot, it uses the
**Admin users (fallback)** option.

## Home Assistant connection

- **Add-on:** automatic through the Supervisor. Nothing to enter.
- **Hub / standalone:** **Settings → Home Assistant** (rail, or the tab bar on a phone):
  1. Enter the HA address, e.g. `http://homeassistant.local:8123` or a Nabu Casa URL.
  2. **Sign in** with HA username and password (2FA: floorlight asks for the code). floorlight
     keeps a refresh token and renews access itself.
  3. Or paste a **long-lived access token** (HA: Profile → Security → Long-lived access tokens).
- Signing in needs a secure connection: the native app on the hub's own screen, a paired native
  client, or a browser over HTTPS. Over plain HTTP a browser shows a hint instead of the form.
- Only the hub talks to HA; clients and browsers never see the token. It is stored in
  `~/.config/floorlight/credentials.toml` (mode 0600) or, on macOS, optionally in the keychain
  (**Settings → This device → Secrets**).
- HA with a private CA: set `FLOORLIGHT_CA_FILE` (or `--ca-file`) to the CA's PEM file.
- `FLOORLIGHT_HA_URL` overrides the stored HA address.
- floorlight uses HA's WebSocket API, recorder history (24 h charts after a restart), the media
  proxy (album art) and HA's location (sun position). HA areas/floors are ignored; the house file
  owns rooms and floors.

## Remote access

Guide: `docs/guide/remote-access.md`.

- **Never forward port 7420 on the router.** The hub is built for a home LAN; its certificate is
  self-signed.
- **Recommended: Tailscale** on the hub machine:
  `tailscale serve --bg --https=443 http://localhost:7420`, then open `https://<name>.ts.net/` on
  the phone and pair.
- **Or Caddy** as a reverse proxy **on the hub machine** (the proxy must keep `Host` and send
  `X-Forwarded-Proto` / `X-Forwarded-For`). A proxy on another machine does not work: the
  WebSocket is refused (`403 foreign origin`) and the page never connects.
- The guide marks both recipes as not yet verified on real hardware.
- Without HTTPS, browsers disable WebGPU and PWA install; the web client falls back to WebGL2
  (works, slower). Add `?stats=1` to the URL to see frame time and the graphics API.

## Process roles of the binary

| Role | Start with | What it does |
|---|---|---|
| standalone (default) | `floorlight` | one screen, talks to HA itself |
| hub | `floorlight --role hub` | headless; HA connection, serves apps and browsers on 7420 |
| hub + app | `floorlight --role hub+app` | a hub that also shows the house on its own screen |
| client | `floorlight --role client --connect hub.local:7420` | a screen that gets everything from a hub |
| web | `https://<hub>:7420/` in a browser | same UI as WebAssembly, served by the hub |

The start role can be stored in **Settings → This device → Start** (**Start as**; needs **Restart
now**). UI names: **Standalone**, **Hub (no window)**, **Hub with app**, **Client of a hub**.

## Where files live

Linux and macOS (XDG; `XDG_CONFIG_HOME` etc. move them). Under the add-on everything is in `/data`.

| What | Path |
|---|---|
| per-device settings | `~/.config/floorlight/config.toml` |
| hub-wide settings | `~/.config/floorlight/hub.toml` |
| HA token, hub pairing (0600) | `~/.config/floorlight/credentials.toml` (or the macOS keychain) |
| houses | `~/.config/floorlight/houses/*.ron` |
| themes | `~/.config/floorlight/themes/*.toml` |
| paired devices, hub certificate | `~/.config/floorlight/hub/` |
| backups | `~/.local/share/floorlight/backups/` |
| cache | `~/.cache/floorlight/` |

Environment: `FLOORLIGHT_LANG` (`de`/`en`), `FLOORLIGHT_LOG` (e.g. `info,floorlight_hub=debug`),
`FLOORLIGHT_HA_URL`, `FLOORLIGHT_CREDENTIALS`, `FLOORLIGHT_CA_FILE`.

Removing everything before a fresh install: `docs/guide/clean-slate.md`.

## Updating

- Replace the binary and restart. Hub and clients must run the same version; a client with
  another protocol version says so instead of connecting. **Update both.**
- Add-on: update in HA. An open panel reloads itself after a hub update to fetch the matching
  web client.
- House files are migrated on load, with a backup first.
