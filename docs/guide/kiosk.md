# Kiosk: floorlight on a wall display

floorlight runs full screen without a desktop under [cage](https://github.com/cage-kiosk/cage), a minimal Wayland kiosk compositor, started by systemd (`floorlight-kiosk.service`).

A display can play one of two parts (see the diagrams in [install.md](install.md)):

- **Hub with a display** (setup 3): the box is the hub and shows the house. Start role **Hub with app** (`hub+app`). Phones and the Mac pair with it on port 7420.
- **Client of a hub**: the display gets the house from another hub, the [Home Assistant add-on](home-assistant-addon.md) or a [standalone hub](hub-and-web.md). Start role **Client of a hub**.

The service starts `floorlight --kiosk`; the role comes from **Settings → This device → Start**.

## What kiosk mode does

Start with `--kiosk`:

- full screen, no window decorations; the mouse cursor hides after 3 s without movement;
- the full editor is not reachable (the PIN-protected touch editor is, with `--touch-editor`);
- imports use the in-app file browser on `/media` (USB sticks);
- the on-screen keyboard opens for every text field;
- **idle**: after 2 minutes without input the view returns to the start view, after 5 minutes the screen dims to 20 %;
- **night**: inside the night window the screen turns off instead of dimming;
- **screensaver** (off by default): after a set idle time the house turns slowly until someone touches the screen; it waits while a panel or another page is open and stops when the screen dims;
- the first touch on a dimmed or dark screen only wakes it — it never switches a lamp.

Live updates from Home Assistant do not wake the screen and draw nothing while it is off; the first frame after a wake shows the current state.

All of this is set per device in **Settings → This device → Kiosk** (back to start view after, dim after, dimmed brightness, night from–to such as `22:00-06:00`, in local time, screensaver turn after: off or 10–3600 s; `[kiosk] orbit_s` in `config.toml`, 0 = off). The start view is the house's home view unless you pick a saved view there.

## Setup on Debian or Ubuntu (Raspberry Pi OS, ZimaBoard)

1. Install cage and floorlight (the `.deb` from [GitHub Releases](https://github.com/TexhFexLabs/floorlight/releases) brings the binary, both systemd units and the udev rule; with the tarball, copy the binary to `/usr/local/bin`), then create the user:
   ```sh
   sudo apt install cage ./floorlight_*_arm64.deb
   sudo useradd --create-home --groups video,input,render floorlight
   ```
2. Set the device up once, as that user:
   - **as a client:** pair it with your hub (a code from **Settings → Devices** of the hub or the add-on panel, see [connect-devices.md](connect-devices.md)), or import a bundle from a USB stick:
     ```sh
     sudo -u floorlight floorlight pair --connect <hub-ip>:7420 --code 123456
     # or: sudo -u floorlight floorlight import /media/usb/setup.floorlight
     ```
   - **as the hub:** import a bundle as above, or connect Home Assistant on the screen after the first start (**Settings → Home Assistant**, [home-assistant.md](home-assistant.md)). The first start as a hub prints the admin pairing code to the log.
3. Let the kiosk control the backlight (optional; without it the screen dims with a black overlay). The `.deb` installs the rule already; from the tarball:
   ```sh
   sudo install -m 644 packaging/udev/90-floorlight-backlight.rules /etc/udev/rules.d/
   sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=backlight
   ```
4. Start the service (from the tarball, first copy `packaging/systemd/floorlight-kiosk.service` to `/etc/systemd/system/` and run `sudo systemctl daemon-reload`):
   ```sh
   sudo systemctl enable --now floorlight-kiosk.service
   ```
5. On the screen, choose the start role once in **Settings → This device → Start**: **Hub with app**, or **Client of a hub** and the hub address. The service needs no other flags.

Run either `floorlight-kiosk.service` or `floorlight-hub.service` on one box, not both: the kiosk in the role **Hub with app** already is the hub.

## Troubleshooting

- `journalctl -u floorlight-kiosk -f` shows the log; "kiosk dims through the backlight" or "no writable backlight" tells which dimming is in use.
- The night window uses the system time zone (`timedatectl set-timezone Europe/Berlin`).
- An external monitor over HDMI usually has no sysfs backlight: the overlay is used, and "off" is a black screen.
