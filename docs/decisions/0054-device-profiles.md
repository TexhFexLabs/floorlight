# 0054. Device profiles on the hub
- Status: Accepted (owner decisions 1–10, 2026-12-05; design `phase-10-design.md`, option B+)
- Date: 2026-12-05
- Decided by: Owner (device profiles, three layers, rights, locks, one device per browser, announcements through HA); Claude (storage, sync and migration details)
- Extends: [0033](0033-hub-protocol-pairing-and-roles.md) (roles) and [0048](0048-home-assistant-add-on.md) (HA panel sessions). Supersedes the hub-wide theme storage of [0041](0041-themes-v2.md) (`theme`, `theme_dark`, `theme_light` in `hub.toml`). Wire format: [0055](0055-protocol-4.md).

## Context
Until 1.1 every device kept its own settings locally (`config.toml` or `localStorage`), and the theme was one hub-wide setting. An admin could not see or set what a wall tablet shows, and a theme picked on one screen changed every screen.

## Decision
- [O] **Every connection is a device.** Identity (`DeviceKey`):

  | Connection | Key |
  |---|---|
  | native client, paired browser | `Paired(DeviceId)` (the pairing token's device) |
  | the hub's own display (hub+app), standalone | `Local` |
  | a browser in the HA panel | `Browser(id)`: 128 random bits the browser keeps in `localStorage` |

  One device per browser, whoever is signed in to HA; the HA user's role still decides admin rights. An HA panel browser without storage (private window) has no id: its session uses the defaults, its edits last for the page only, and no device entry is created.
- [O] **Three layers:** effective value = device override ?? admin default ?? built-in. Name and render quality are per device only (no default).
- [O] **Rights:** every role edits its own device's unlocked fields; admins edit every device, the defaults and the locks. A **lock** (per device, per field) makes the field read-only on that device; admins may still change it.
- [C] **Storage:** the hub owns the truth. `hub/device-profiles.toml` (mode 0600, refused if others can read it, atomic writes) holds per device: the overrides (global values plus per-house values keyed by the house file stem), the locks, a revision, the first HA user and user agent of an HA panel browser, and the last-seen time (written at most every 10 minutes, like `devices.toml`). The device name is the override `name`. The admin defaults live in `hub.toml` under `[device_defaults]`, keyed like the profile fields.
- [C] **Per house:** location room, hidden floors and rooms, and the default view point into one house, so they are stored per (device, house); switching houses keeps each house's values; ids missing in the current house are ignored.
- [C] **Sync:** after `Welcome` the hub sends each session its device's profile, and after every write the new one to every session of that device (defaults: to every session). Each device caches its last profile locally and applies it before it connects, so it never flashes the default theme.
- [C] **Conflicts:** a write carries the revision it was based on; an older revision is refused and the hub's version wins (the device shows "Settings were changed by an admin"). Offline edits are sent on reconnect with their base revision.
- [C] **Stale devices:** entries not seen for 90 days show greyed in Settings → Devices with a Remove button; nothing is deleted automatically.
- [C] **Migration:** a 1.1 `hub.toml`'s `theme`, `theme_dark`, `theme_light` are moved into `[device_defaults]` when the file is read (a value already there wins) and are not written again. A device upgraded from 1.1 uploads, on its first connect, only the values that differ from the built-in ones (the theme never: it was hub-wide, so it is the admin default).
- [O] **Announcements** of alerts through Home Assistant are owned by the core host (it computes the alerts, ADR 0043), configured per device (sound, speaker, minimum severity, quiet hours), and spoken once per speaker.
- [C] **Display filters are not access control:** a hidden room is still in the replica.

## Rationale
- One model for every screen lets an admin manage a wall tablet from a laptop, and a personal choice (the theme picked in the rail) stays on the device where it was made.
- Strings keyed by field (ADR 0055) keep the stores and the wire stable when fields are added; unknown keys from a newer version are skipped.

## Consequences
- The hub gains a second private store next to `devices.toml`. Removing a paired device also removes its profile.
- The hub settings' theme fields now read and write the admin defaults; the device form (P10.5.x) takes over the per-device choice.

## Addendum 1 (phase 10 review I1, 2026-12-06): test announcements
- [C] `TestAnnounce` needs the controller role (it drives `media_player.play_media`, like a command), a device key (an HA panel session without an id is refused) and at most one per device every 10 s (`TEST_ANNOUNCE_GAP_MS`); a refused test is answered with `Refused { what: "test-announce" }`. The form hides **Play test** for viewers.
- Every role still picks its own device's speaker for real alerts; that only chooses where the house's alerts play for that device, and each alert is spoken once per speaker.
