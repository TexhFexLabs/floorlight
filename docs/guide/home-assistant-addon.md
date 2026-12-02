# floorlight as a Home Assistant add-on

On **Home Assistant OS** (or Supervised) floorlight can run inside Home Assistant as an
add-on (ADR 0048). The hub then runs next to HA, a **floorlight** entry appears in the
sidebar, and you enter no HA address and no token.

## Install

1. **Settings → Add-ons → Add-on store → ⋮ → Repositories**, paste
   `https://github.com/TexhFexLabs/floorlight-ha` and add it.
2. Open **floorlight** in the store → **Install**.
3. Turn on **Show in sidebar** → **Start**.
4. Open **floorlight** in the sidebar.
5. On the first-run page ("Set up your house", shown to HA admins): **Draw the house** or
   **Import a house**.

## Who may do what

- Home Assistant **administrators** are floorlight **admins** (edit the house, settings,
  pairing).
- Every other HA user is a **controller** (sees the house, switches devices).

The add-on reads HA's user list every few minutes. If it may not read it, list the admins'
HA user ids under the option **Admin users (fallback)**.

## Connect the Mac app (or a Linux PC, a kiosk)

The option **Port for apps** (on by default) opens port 7420 on your HA host.

1. In the panel: **Settings → Devices → New code**, role **Admin** (or another role) →
   copy the code.
2. On the Mac, first start → **Connect to a hub** → `<HA host IP>:7420` → enter the code.
3. Compare the certificate fingerprint with the one shown next to the code.

## Options

| Option | Default | Meaning |
|---|---|---|
| Log level | `info` | `trace`, `debug`, `info`, `warn` or `error` |
| Panel | on | serve the panel in the sidebar |
| Port for apps | on | open 7420 for paired apps; off: only the panel |
| Admin users (fallback) | empty | HA user ids that are admins when the user list cannot be read |

Everything else (themes, alerts, quick access, data sources) is in floorlight's own
settings page inside the panel.

## Data and backups

Houses, settings, pairings and the hub certificate live in the add-on's `/data` folder.
They are part of Home Assistant backups and survive add-on updates.

## How it works

- The hub talks to HA through the Supervisor (`ws://supervisor/core/websocket`) with the
  add-on's own token.
- The panel reaches the hub through HA's ingress proxy on port 7421. The hub accepts that
  port only from the proxy and takes the user from the proxy's header; the panel needs no
  pairing.
- Apps on port 7420 pair with a code exactly as with a standalone hub
  ([Hub and web client](hub-and-web.md)).
