# Using floorlight

Sources: `docs/guide/first-house.md`, `docs/guide/hub-and-web.md`, `docs/guide/backups.md`,
`docs/guide/sources.md`, `docs/guide/kiosk.md`, `CHANGELOG.md`,
`crates/ui/i18n/en/main.ftl`.

## Contents
- [Navigation](#navigation)
- [Houses: draw, import, switch](#houses-draw-import-switch)
- [The editor](#the-editor)
- [Binding entities to objects](#binding-entities-to-objects)
- [The 3D view](#the-3d-view)
- [Detail panels and supported devices](#detail-panels-and-supported-devices)
- [Media pill](#media-pill)
- [Quick access](#quick-access)
- [Notifications (alerts)](#notifications-alerts)
- [Dashboards](#dashboards)
- [Themes](#themes)
- [Quality presets and motion](#quality-presets-and-motion)
- [Settings: device vs hub](#settings-device-vs-hub)
- [Backups and moving](#backups-and-moving)
- [More data sources](#more-data-sources)

## Navigation

- A left **rail** (phone: a bottom tab bar) with **3D view**, **Dashboard**, **List**, **Editor**
  (admins only; hidden in kiosk without touch editor), **Theme**, **Settings** and a connection dot.
- The header has the house name, a search field (**Search devices, rooms and entities**, also
  Cmd/Ctrl+K: rooms, objects, entities, dashboards, pages, settings tabs), the HA status, a bell
  for notifications and the device identity.
- **List** page: tabs **Objects**, **Devices**, **Unplaced**, a search; **Show in 3D** flies to an
  object. The Devices tab lists every HA entity, unplaced ones first.

## Houses: draw, import, switch

A house is one RON file (`~/.config/floorlight/houses/*.ron`; add-on: in `/data`).

| Way | How |
|---|---|
| First run | **Draw the house** (opens the editor) or **Import a house** (a Sweet Home 3D plan or a floorlight house `.ron`) |
| Import in the app | **Import …** (3D view: layers popover; editor: context bar or **More**). Accepts `.sh3` and `.ron`. The report lists walls, doors and windows, rooms, objects and what was skipped. Save with Ctrl/Cmd+S. |
| Command line (on the hub machine) | `floorlight import <file.ron\|file.sh3\|bundle.floorlight> [--with-secrets]`; a house lands in `houses/` under a new name, nothing is overwritten. Then pick it in **Settings → Hub → Active house**. |
| Kiosk | the import browser lists `.sh3` files on USB sticks under `/media` |
| From a picture | the `floorlight-floorplan` skill builds a `.ron` from a floor-plan image |
| By script | REST API `GET`/`PUT https://<hub>:7420/api/house`, see `docs/guide/house-api.md` |
| Example | start from `examples/houses/minimal.ron` in the repo |

- `.floorlight` files are **backup bundles**, not houses: import them in **Settings → Backup file**
  (see [Backups](#backups-and-moving)).
- **Active house:** the hub serves one house at a time. An admin picks it in **Settings → Hub →
  Active house** from the `.ron` files in the houses folder. Every connected device switches at
  once, no restart.
- If two admins save at the same time, the later one gets "Someone else saved the house first…";
  their version is saved as a separate file.

## The editor

Open with **E** (or **Editor** in the rail). Needs the **Admin** role on a hub. On a touch kiosk:
the **Edit** button with the touch PIN (set in the desktop editor: **Touch PIN …**).

| Key | Action |
|---|---|
| E | open / close the editor (closing saves) |
| Tab | plan / 3D preview |
| W | wall tool |
| Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z | undo, redo |
| Ctrl/Cmd+S | save |

Tools (rail inside the stage): **Select**, **Wall (W)**, **Door**, **Window**, **Object**,
**Outdoor area**. The
**Inspector** on the right edits the selection.

1. **Floors:** the **Floors** panel: **Add floor**, name, **Elevation**, **Height**. Roof for the
   top floor: **None**, **Flat** (**Thickness**, **Overhang**) or **Gable** (**Pitch**, **Ridge
   direction**, **Overhang**).
2. **Walls:** the wall tool draws connected walls; ends snap to nodes and right angles.
   **Thickness** per wall. **Wall view** shows one wall head-on; drag doors and windows there.
3. **Rooms:** found from closed wall loops; double-click inside walls to make a room. Name it
   and bind climate sensors (**Temperature**, **Humidity**, **CO₂**). "This region is not
   closed: the red circles mark open wall ends." means a gap in the walls.
   **Outdoor areas** (terrace, balcony, 1.1.0): the **Outdoor area** tool clicks corners (snap
   like wall ends); a click on the first corner or Enter closes it, Esc cancels. It needs no
   walls, gets no roof and its own floor colour; the **Outdoors** switch in a room's inspector
   turns any room into one and back. The title line counts them apart ("1 outdoor area"), the
   list page lists them under **Outdoors**.
4. **Doors and windows:** click a wall. Fields: **Offset**, **Width**, **Height**, **Sill**,
   **Hinge** (left/right), **Opens** (inward/outward), **Contact sensor** (the door then swings
   in 3D).
5. **Objects:** **Library** with groups **Living**, **Sleeping**, **Kitchen**, **Bath**,
   **Work**, **Lamps**, **Audio**, **Sensors**, **Devices**, **Basic** (about 50 neutral presets:
   sofas, beds, kitchen runs, desks, speakers, lamps, sensors, blind, garage door, fan, lock …).
   Place, then **x**, **y**, **z (above floor)**, **Rotation**. Lamps and sensors have a **Look**.
   A placement ghost follows the pointer; Esc or right-click drops it.
6. **Card** (per object overlay): **Always**, **When active**, **Never**.
7. **Save** (pill **Unsaved** shows pending changes). Every save makes a backup first.

Other editor dialogs: **Triggers** (scenes, scripts, buttons for the bar at the top),
**Dashboards …** (server dashboards), **Bind station …** (weather station), presence radar
(**Fill targets**).

## Binding entities to objects

- Select an object → **Entity** → **Choose …** → the **Choose entity** picker
  (**Search name, id or domain**) → pick. **Remove** unbinds. The picker names the integration
  (e.g. "Sonos", "Alexa Devices").
- Or: **List → Devices / Unplaced** shows HA entities not yet placed; "Click a device to assign it
  to …" binds it to the selected object.
- **Tip for speakers:** bind the real player, e.g. the Sonos integration's `media_player`, not a
  voice assistant's twin of the same speaker (such as Alexa's). The picker lists the twin after
  the real player. The real player gives artwork, seek, groups and the **Sound** section.
- Only an admin device can load the HA entity list ("Only an admin device can load the Home
  Assistant entities.").
- Entities of extra sources show with their source name; in files they are written
  `"n:<entity id>"`.

## The 3D view

- Orbit, pan, zoom with finger or mouse. **Tap toggles · long press opens details**.
- Tool column: **Zoom in**, **Zoom out**, **North**, **Home view**, **Walls** (**Auto**, **High**,
  **Low**), heatmap (**Off**, **Temperature**, **Humidity**, **CO₂**), **Layers** (markers
  **None** / **Important** / **All**, **Roof**, **Exploded**, quality, **Views**, **Import …**).
- **Floor stack** (bottom right, with two or more floors): click a plate for a floor, the top for
  **All floors**; double-click toggles the exploded view.
- **Views:** **Save view** stores the camera; **Home view of this floor**. Double-tap a room
  floor to focus it; double-tap outside to go back.
- The roof shows only with all walls high; **Roof** in the layers popover hides it on this device.
- The sun shines through the real windows using HA's location and the house's north angle.

## Detail panels and supported devices

Long press (or click a callout) opens the detail panel: docked left on desktop, a bottom sheet on
phones. Supported kinds: lights (on/off, **Brightness**, **Colour temperature**, **Colour**),
switches and `input_boolean`, door/window contacts, covers (**Open**, **Close**, **Stop**,
**Position**; garage doors and gates ask first), fans (**Speed**, **Preset**), climate (**Target
temperature**, **Mode**), locks (always ask first), scenes/scripts/buttons (**Run**), media
players (Sonos groups, Apple TV **Remote**, **Sound** section with the player's HA device controls
such as bass/treble/loudness), sensors (badges, sparklines, heatmap), presence radars, weather
stations, server dashboards. Anything else shows as a generic block with its state.

## Media pill

- A glass pill at the bottom of the 3D view. It shows the player that most recently started
  playing (or the pinned one) while it is playing or paused; hidden otherwise.
- Contents: artwork, title, artist and player, previous / play-pause / next, position with a seek
  bar (if the player supports seeking), volume, **Group** and **Source** popovers; a chip cycles
  several playing players.
- Settings: **Settings → This device → Bottom bars → Media bar** (show/hide) and **Pinned player**
  ("Automatic (last started)" or a fixed player). Per device.

## Quick access

- A pill beside the media pill with 1–10 chips: lights, switches, input booleans, fans toggle;
  scenes, scripts, buttons run; selects open a list of options. Unavailable entities are dimmed.
- Hub-wide default list (admin): **Settings → Hub → Quick access** (**Add …**, **Remove**; "Ten
  entries: remove one to add another.").
- Per device: **Settings → This device → Bottom bars → Quick access**: **Hub list**, **Hidden** or
  **Own list**.
- Viewers see the chips disabled.

## Notifications (alerts)

- floorlight's own rules on the hub: a door, window or garage open longer than 10 min, a dashboard
  tile over its warn/crit value, a bound entity unavailable for 2 min, a battery below 15 %, a
  service of a server dashboard down.
- The header bell counts them and opens **Notifications**; a click flies to the object or opens
  the dashboard. **Hide** hides one on this device until it happens again.
- Thresholds (admin): **Settings → Hub → Notifications**: **Door or window open after**,
  **Unavailable after**, **Battery below**.

## Dashboards

- **Dashboard** page: server dashboards from HA entities (or Glances/Prometheus sources): KPI row,
  CPU 24 h chart, storage, services, network. History is 24 h in RAM, backfilled from HA's
  recorder.
- Set up (admin): **Dashboards …** in the editor (**Add from HA device:**) or **Thresholds** on the
  dashboard page.

## Themes

- Nine built-in themes: **Obsidian** (default dark), **Papier** (default light), **Graphit Lime**,
  **Terminal**, **Ember**, **Blueprint Nacht**, **Neon**, **Fjord** (dark) and **Sand** (light).
- Each device picks its own look in the **Theme** item of the rail or in **Settings → This device
  → Themes** (mode **Auto (sun)**, **Dark**, **Light**, and the dark and light theme); the pick is
  saved for that device on the hub. Admins can set and lock it per device under **Devices**. Auto
  switches at sunrise and sunset. "Theme locked by an admin on this device" means an admin fixed it.
- Admins set the default for every device that has not picked its own in **Settings → Hub**
  (**Theme mode**, **Dark theme**, **Light theme**).
- Neon's edges glow at quality **Ultra** only (theme key `edge_glow`).
- Own themes: TOML files in `themes/` next to `hub.toml`, or **Import theme …** in the settings.
  Format in `docs/guide/hub-and-web.md`.

## Quality presets and motion

- **Settings → This device → Display → Quality**: **Auto**, **Low**, **Medium**, **High**,
  **Ultra**. "Auto adapts shadows and anti-aliasing to the frame rate."
- **Ultra** is desktop only (hidden in the web client and in kiosk mode), never chosen by Auto.
- High adds the blurred glass behind panels; on weak GPUs pick Medium if it feels slow.
- **Motion**: **Subtle**, **Expressive**, **Reduced** (always reduced at quality Low).
- Idle = no frames drawn; floorlight only redraws when something changes.

## Settings: device vs hub

Guide: `docs/guide/device-settings.md`. Since 1.2.0 the hub keeps every device's settings (apps,
the hub display, paired browsers, every HA panel browser). A value comes from this device, else
the admin **Defaults**, else built-in; the form shows "Default (…)" and a **Use default** link.
Every role edits its own device's unlocked fields; admins edit every device, the defaults and the
**Lock** per field ("Locked by an admin").

| **This device** | **Hub** (hub-wide, admin) |
|---|---|
| **Language**, **Quality**, **UI size**, **Markers**, **Room names from**, **Motion**, **Notifications** (**All** / **Warnings** / **None**), **Default view**, **Location room**, **Hidden floors**, **Hidden rooms**, **On-screen keyboard**, **Secrets** (keychain), **Start** (**Start as**, **Hub address**, **Device name**), **Kiosk** (**Back home after**, **Dim after**, **Dimmed brightness**, **Screen off at night**), **Bottom bars**, **Announcements** (**Announce alerts**, **Speaker**, **Announce from**, **Quiet hours**, **Play test**), **Reset to defaults** | **Active house**, **Theme mode** and themes (the defaults), **Port**, **Web client**, **Notifications** thresholds, **Quick access**, **Announcements → Voice** (TTS engine), theme import |

- **Location room**: the camera starts there, the kiosk returns there, its devices lead quick access.
- **Hidden floors / rooms**: a display filter for this screen only, not a permission.
- **Announcements**: HA speaks new alerts on a speaker (`media_player.play_media` + TTS), once per
  speaker, in the device's language, outside quiet hours (default: kiosk night); works while the
  screen is off. Open windows, low batteries and unavailable devices are notices: they are only
  spoken with **Announce from** = **All**. The same alert on the same device is not spoken again
  within 30 minutes after it ended (e.g. after an HA restart) unless it got more severe. Nothing
  spoken? Check **Voice** in Settings → Hub, the speaker, **Announce from** and quiet hours, then
  **Play test**.
- **Defaults** tab (admins): the device form without name, quality and per-house fields.
- **Devices** tab (admins): **Add a device** (role tile → **Create code**, code + QR), then
  **All devices** with online state and last seen (greyed after 90 days, **Remove**). A device's
  page: its form with locks, **Identify**, **Reload**, **Copy from …**, **Name**, **Reset**,
  **Remove device**.

Other tabs: **Home Assistant**, **Backups**, **Backup file**. Every form has one save bar at the
bottom (**Discard** / **Save**, Cmd/Ctrl+S); leaving with unsaved changes asks "Save changes?"
(**Save** / **Discard** / **Cancel**).

## Backups and moving

Guide: `docs/guide/backups.md`.

- **Automatic:** before every save the house is backed up to `~/.local/share/floorlight/backups/`
  (last 20, one per day for 14 days, one before each update, 50 MB at most).
  **Settings → Backups → Restore** (the current house is backed up first; all screens update).
- **Backup file (`.floorlight`, a zip):** **Settings → Backup file → Export …** with houses,
  themes, `config.toml`, `hub.toml`. Tick **Include credentials (HA token, hub pairing)** only if
  needed: "Anyone with this file can control your home."
- **Import:** **Settings → Backup file → Choose file …**, preview, **Apply**; or
  `floorlight import setup.floorlight [--with-secrets]`. Imported houses never overwrite existing
  ones; credentials only over a secure connection.
- Fast kiosk setup: export on a laptop, copy to USB, `floorlight import /media/usb/setup.floorlight`.
- Add-on: floorlight's data is part of HA backups.

## More data sources

Guide: `docs/guide/sources.md`. In `hub.toml` on the hub (`[[sources]]` entries, restart after):
another Home Assistant (switchable), Prometheus, Glances, Uptime Kuma (read-only). Tokens of
another HA go into `credentials.toml`. Their entities appear in the picker with the source's name.
