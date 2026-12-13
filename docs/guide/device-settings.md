# Device settings

Since 1.2.0 every screen that shows floorlight is a **device** with its own settings: the Mac and Linux apps, the hub's own display, every paired phone or browser, and every browser in the Home Assistant panel. The hub keeps all of them, so an admin can set up a wall tablet from a laptop, and a theme picked on one screen stays on that screen.

## Where a value comes from

Each setting has three layers. The first one that has a value wins:

1. **This device**: a value set on the device itself (or by an admin for it).
2. **Defaults**: what an admin set for every device in **Settings → Defaults**.
3. **Built-in**: floorlight's own value.

The device form shows where a value comes from. A field that follows the default shows **Default (…)** with the value it uses; a field with its own value has a **Use default** link that drops it again. **Reset to defaults** at the end of the form drops every own value at once; the device name stays.

The device name and the render quality have no default: they always belong to the device.

Location room, hidden floors and rooms, and the default view point into one house. They are stored per house, so switching the active house keeps each house's values.

## Who may change what

| Role | May change |
|---|---|
| Viewer, controller | the unlocked fields of their own device |
| Admin | every field of every device, the defaults and the locks |

An admin can **lock** a field on a device. The field then shows **Locked by an admin** there and cannot be changed on that device; admins can still change it.

If an admin changes a device's settings while the device has unsaved or offline edits of the same fields, the admin's version wins and the device shows "Settings were changed by an admin".

Each device keeps the last settings it got from the hub, so it starts with its own theme even before it reaches the hub. Edits made while the hub is away are sent when it is back.

## Settings → This device

The form for this device. The **Themes** section holds its theme mode and its dark and light theme; the **Theme** menu (the sun at the right of the navigation tabs) changes the same values and saves them at once.

Next to language, quality, markers, motion, the start view, the kiosk times and the bottom bars there are:

| Setting | What it does |
|---|---|
| **Location room** | the room this screen is in: the camera starts framed on it, the kiosk returns to it (it beats the default view), and its devices lead the quick access pill |
| **UI size** | 90–130 % in 5 % steps: buttons and text grow or shrink, the 3D view keeps its resolution |
| **Hidden floors**, **Hidden rooms** | not shown on this screen: a hidden floor leaves the floor stack and the 3D view; a hidden room's objects, label, badge and door and window markers go, and it is not in lists, search, quick access or notifications. Walls stay. This is a display filter, not a permission; the editor still shows everything |
| **Notifications** | **All**, **Warnings** or **None**: what the bell, its list, the title line and the warning colour of callouts show on this screen |
| **Announcements** | see below |

**Quality** on phones and small tablets: **Automatic** starts at **Mobile** there (never at High): the 3D view is drawn at an effective pixel density of at most 1.5, without contact shadows, glass blur or light cones, with simpler shadows. When frames stay slow, Automatic steps down (High → Medium → Mobile → Low; on a touch device after 1.5 s of slow frames) and, below Low, lowers the 3D resolution step by step to half; it raises the resolution again when frames are fast. Where it ended is stored for this device and is the next start; picking a level by hand starts it afresh. The web client offers **Mobile** in the list too. To measure on the phone, open the web client with `?stats`: the overlay shows the frame time p95, the quality and the scene's pixel density (**Scene DPR**).

Every settings form has one save bar at the bottom. Leaving a form with unsaved changes asks **Save changes?**; Cmd/Ctrl+S saves.

## Announcements

Home Assistant can speak new alerts on a speaker, for example "Attention: bedroom window open for 10 minutes". The hub does it through `media_player.play_media` with an HA text-to-speech source, so it works while the screen itself is off.

| Setting | What it does |
|---|---|
| **Announce alerts** | on or off for this device |
| **Speaker** | a media player, or **Automatic (room)**: the player in the device's location room, else one in the Home Assistant area with the room's name |
| **Announce from** | **All**, **Warnings** or **Critical only**. Open doors and windows, low batteries and unavailable devices are notices, so they are spoken only with **All** |
| **Quiet hours** | **Kiosk night** (the default) or an own window |
| **Test announcement** | **Play test** speaks a short text on this device's speaker (controllers and admins, once every 10 s) and says below the button whether Home Assistant played it, with Home Assistant's message if not |

Each alert is spoken once per speaker, in the device's language, even if several devices share the speaker. The same alert on the same device (for example a window that is still open after Home Assistant restarted) is not spoken again within 30 minutes after it ended, unless it got more severe. The voice is the TTS engine in **Settings → Hub → Announcements → Voice** (the first engine HA offers if none is set). **Language** below it lists every language that engine speaks, by name, with a search field; the seven most used languages come first. **Automatic (device language)** takes each device's language in the engine's usual variant, for example `de-DE` for German on Home Assistant Cloud and `de` on Google Translate.

## Settings → Defaults (admins)

The device form without the name, the quality and the per-house fields. A value here applies to every device that has no own value for it. The hub stores the defaults in `hub.toml` under `[device_defaults]`; the theme pickers in **Settings → Hub** set the default theme mode and themes.

## Settings → Devices (admins)

The page starts with **Add a device**: pick a role, press **Create code**, then enter the one-time code on the new device or scan its QR code with a phone ([connect-devices.md](connect-devices.md)).

Below it are **All devices**: paired apps and browsers, the hub's own display, and every browser in the HA panel, with kind, role, online state and last seen. A device not seen for 90 days shows greyed with a **Remove** button; nothing is removed automatically.

Opening a device shows its form (with the theme) and a **Lock** per field, and these actions:

| Action | What it does |
|---|---|
| **Identify** | shows the device's name full screen for 5 s, to find the right tablet |
| **Reload** | the device fetches the house and its settings again |
| **Copy from …** | takes another device's own values; name, location room and locks stay |
| **Name** | renames the device |
| **Reset** | drops the device's own values; it then follows the defaults |
| **Remove device** | the hub forgets the device and its settings |

## Browsers in the Home Assistant panel

A browser in the HA panel keeps a random id in its storage and is one device, whoever is signed in to Home Assistant; the HA user's role still decides the admin rights. A private window without storage uses the defaults, and its changes last only for the page.

## Files

| File | Content |
|---|---|
| `hub/device-profiles.toml` in the configuration folder (`~/.config/floorlight/`, the add-on's `/data`) | every device's own values, locks and last-seen time (mode 0600; the hub refuses the file if others can read it) |
| `hub.toml` `[device_defaults]` | the defaults |
| `config.toml` `[device]` or the browser's storage | the device's last copy, for a start without the hub |

A 1.1 hub moves its old `theme`, `theme_dark` and `theme_light` into `[device_defaults]` on the first start. A device upgraded from 1.1 sends its old local settings once, on its first connect.
