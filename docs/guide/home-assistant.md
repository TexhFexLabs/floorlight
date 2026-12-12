# Connect Home Assistant

Only the core host (standalone or hub) talks to Home Assistant. Clients and browsers never see the HA token.

## Sign in

**Settings → Home Assistant** (the Settings tab under the header, or the tab bar on a phone):

1. Enter the address of your HA, e.g. `http://homeassistant.local:8123` or your Nabu Casa URL.
2. Sign in with your HA username and password. If your account uses two-factor authentication, floorlight asks for the code.
3. floorlight keeps a refresh token and renews the access on its own. If you revoke it in HA (Profile → Security), every screen shows a banner asking you to sign in again.

Or paste a **long-lived access token** (HA: Profile → Security → Long-lived access tokens) instead of signing in.

Signing in needs a secure connection: the native app on the hub's own screen, a paired native client (always encrypted), or a browser over HTTPS. A browser over plain HTTP shows a hint instead of the form.

## Where the token lives

In `~/.config/floorlight/credentials.toml` (mode 0600) on the core host. On macOS you can keep it in the system keychain instead (**Settings → This device**, ADR 0039). A `.floorlight` backup file contains it only when you tick "Include credentials".

## Private CA

If HA uses a certificate from your own CA, point `FLOORLIGHT_CA_FILE` at the CA's PEM file (or use `--ca-file`).

## What floorlight uses from HA

- the WebSocket API (`subscribe_entities`, `call_service`) for states and commands;
- the recorder history to backfill the 24 h charts after a restart;
- the media proxy for album artwork;
- the location of your HA instance for the sun position.

Supported device kinds: lights (on/off, brightness, colour temperature, colour), switches and `input_boolean`, door and window contacts, covers (blinds, garage doors and gates, which ask before a tap acts), fans (spinning blades, speed), climate (setpoint and modes), locks (always ask first), scenes, scripts and buttons (also as a trigger bar), media players (Sonos groups, Apple TV remote), sensors (badges, sparklines, heatmap), presence radars and room occupancy, weather stations and server dashboards. Anything else shows as a generic block with its state. Entities from further Home Assistant instances and data sources: [sources.md](sources.md).
