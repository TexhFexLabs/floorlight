# Exact UI labels (English)

Quoted from `crates/ui/i18n/en/main.ftl`. Use them verbatim in **bold** when telling a user what
to press. The German UI uses other words (`crates/ui/i18n/de/main.ftl`); the language follows the
system or **Settings → This device → Language**.

If a label you need is not here, check `main.ftl` rather than guessing.

## Navigation and shell
| Place | Labels |
|---|---|
| Rail / tab bar | **3D view**, **Dashboard**, **List**, **Editor**, **Theme**, **Settings** |
| Header search | **Search devices, rooms and entities** (Cmd/Ctrl+K) |
| Role pill | **Admin**, **Controller**, **Viewer** |
| Bell | **Notifications**, "No notifications", **Hide on this device** |
| Status | "Connected to Home Assistant", **Live**, **Offline** |
| Banners | "Connecting to Home Assistant …", **Open settings**, **Pair again** |

## First run
| Case | Labels |
|---|---|
| No house, no HA | "Welcome to floorlight": **Connect to a hub**, **Connect Home Assistant**, **Import a house** |
| HA connected, no house (add-on) | "Set up your house": **Draw the house**, **Import a house** |

## 3D view
| Control | Labels |
|---|---|
| Tool column | **Zoom in**, **Zoom out**, **North**, **Home view**, **Walls**, **Layers** |
| Walls | **Auto**, **High**, **Low** |
| Heatmap | **Off**, **Temperature**, **Humidity**, **CO₂** |
| Layers popover | **Markers** (**None**, **Important**, **All**), **Roof**, **Exploded**, **Views** (**Save view**, **Home view of this floor**), **Import …** |
| Floors | **All floors** |
| Hint | "Tap toggles · long press opens details" |

## Detail panel
**Turn on**, **Turn off**, **Brightness**, **Colour temperature**, **Colour**, **Custom colour**,
**Volume**, **Group**, **Source**, **Sound**, **Remote** (**Up**, **Down**, **Left**, **Right**,
**Menu**, **Home**), **Previous**, **Next**, **Play / pause**, **Open**, **Close**, **Stop**,
**Position**, **Speed**, **Preset**, **Target temperature**, **Mode**, **Lock**, **Unlock**,
**Run**. Info card: **Open dashboard**, **Details**, **Hide**.

## Media pill and quick access
- Media pill popovers: **Group**, **Source**.
- Settings → This device → **Bottom bars**: **Media bar**, **Pinned player** ("Automatic (last
  started)"), **Quick access** (**Hub list**, **Hidden**, **Own list**).
- Settings → Hub → **Quick access**: **Add …**, **Remove**.

## List page
**List**, tabs **Objects**, **Devices**, **Unplaced**; **Search …**; **Show in 3D**; "Not placed
in the house yet: place it in the editor (E)."

## Editor
| Area | Labels |
|---|---|
| Views | **Plan**, **3D**, **Wall** (wall view) |
| Tools | **Select**, **Wall (W)**, **Door**, **Window**, **Object**, **Outdoor area** |
| Bar | **Undo (Ctrl+Z)**, **Redo (Ctrl+Shift+Z)**, **Save**, pill **Unsaved**, **More**, **Touch PIN …**, **Dashboards …**, **Import …** |
| Inspector | **Inspector**, **Length**, **Thickness**, **Card** (**Always**, **When active**, **Never**) |
| Opening | **Offset**, **Width**, **Height**, **Sill**, **Hinge** (**left**/**right**), **Opens** (**inward**/**outward**), **Contact sensor**, **Delete** |
| Room | **Name**, **Outdoors** (switch), **Temperature**, **Humidity**, **CO₂**, **Remove**; new area prompt **New outdoor area**, default name **Outdoor area 1** |
| Floors | **Floors**, **Add floor**, **Name**, **Elevation**, **Height**, **Move up**, **Move down**, roof **None** / **Flat** / **Gable**, **Pitch**, **Ridge direction**, **Overhang**, **Thickness** |
| Object | **Library**, **x**, **y**, **z (above floor)**, **Rotation**, **Depth**, **Look**, **Entity** |
| Library groups | **Basic**, **Living**, **Sleeping**, **Kitchen**, **Bath**, **Work**, **Lamps**, **Audio**, **Sensors**, **Devices** |
| Entity picker | **Choose …**, **Choose entity**, **Search name, id or domain**, **(none)** |
| Leaving | "Save your changes before leaving the editor?" **Save and leave** / **Discard** |
| Touch | **Edit**, **Enter PIN**, **Save PIN** |

## Settings tabs
| Tab | Labels |
|---|---|
| **This device** | **Display**: **Language**, **Quality** (**Auto**, **Low**, **Medium**, **High**, **Ultra**), **UI size**, **Markers**, **Room names from**, **Notifications** (**All**, **Warnings**, **None**), **Motion** (**Subtle**, **Expressive**, **Reduced**), **Default view**, **Location room**, **Hidden floors**, **Hidden rooms**; **Themes**: **Theme mode**, **Dark theme**, **Light theme**; **Input & security**: **On-screen keyboard**, **Secrets**; **Start**: **Start as**, **Hub address**, **Device name**, **Restart now**; **Kiosk**: **Back home after**, **Dim after**, **Dimmed brightness**, **Screen off at night**; **Bottom bars**; **Announcements**: **Announce alerts**, **Speaker** (**Automatic (room)**), **Announce from** (**Warnings**, **Critical only**), **Quiet hours** (**Kiosk night**, **Own window**), **Test announcement** → **Play test**; **Reset to defaults**; **Version**. Field marks: **Default (…)**, **Use default**, **Locked by an admin** |
| **Home Assistant** | **Sign in to Home Assistant**: **Username**, **Password**, **Sign in**, **Confirm** (2FA); **New access token**, **Store on the hub**; add-on: "Through the Home Assistant add-on (Supervisor). No sign-in needed." |
| **Hub** | **Active house**, **Theme mode** (**Auto (sun)**, **Dark**, **Light**), **Dark theme**, **Light theme** (the defaults for every device), **Import theme …**, **Port**, **Web client**, **Notifications** (**Door or window open after**, **Unavailable after**, **Battery below**), **Quick access**, **Announcements** → **Voice** (**Automatic (first engine)**) |
| **Defaults** (admins) | the **This device** form without name, quality and per-house fields |
| **Devices** (admins) | **Add a device**: role tiles **Viewer**, **Controller**, **Admin** → **Create code**, "Or scan it with a phone:", **New code**; **All devices** (**This device**, **Online**, **Never seen**, **Open**, **Remove** → **Really remove**); a device's page: its form with **Lock** per field, **Actions**: **Identify**, **Reload**, **Copy from …**, **Name** → **Rename**; **Reset and remove**: **Reset** → **Really reset**, **Remove device** |
| **Backups** | **Restore** → **Really restore (the current house is backed up)** |
| **Backup file** | **Export …**, **Include credentials (HA token, hub pairing)**, **Choose file …**, **Apply** |

Unsaved settings: the save bar at the bottom with **Discard** / **Save**; leaving asks "Save changes?"
(**Save** / **Discard** / **Cancel**).

## Pairing dialog (native app and browser)
"Pair with the hub", **Pairing code**, **Name of this device**, **Pair**; "Compare this
certificate fingerprint with the line the hub shows next to its pairing code. Pair only if they
match:".

## Start roles (Settings → This device → Start as)
**Standalone**, **Hub (no window)**, **Hub with app**, **Client of a hub**.
