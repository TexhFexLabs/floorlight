# floorlight

floorlight shows your home as a 3D model with live lights, sensors, media players and
alerts. This add-on runs the floorlight hub inside Home Assistant:

- a **floorlight** entry in the sidebar opens the dashboard (the web client)
- the hub talks to Home Assistant directly; you enter no URL and no token
- your houses, settings and pairings live in the add-on's data and are part of Home
  Assistant backups

## Who may do what

- Home Assistant **administrators** are floorlight **admins**: they edit the house, change
  settings and pair devices.
- Every other Home Assistant user is a **controller**: they see the house and switch
  devices.

The panel needs no pairing. If the add-on cannot read Home Assistant's user list, list
the admins' user ids under "Admin users (fallback)".

## Apps on your Mac, Linux PC or wall display

With "Port for apps" on (the default), the apps connect to `<your HA host>:7420`:

1. In the panel: Settings → Devices → pick a role → a 6-digit code appears.
2. On the Mac: start floorlight → "Connect to a hub" → `<HA host IP>:7420` → enter the
   code → check the certificate fingerprint against the one shown next to the code.

## Options

| Option | Default | Meaning |
|---|---|---|
| `log_level` | `info` | `trace`, `debug`, `info`, `warn` or `error` |
| `web` | on | serve the panel |
| `direct_port` | on | open 7420 for paired apps; off keeps the hub reachable only through the panel |
| `admin_users` | empty | HA user ids that are admins, if the user list cannot be read |

Everything else is set in floorlight's own settings page inside the panel.
