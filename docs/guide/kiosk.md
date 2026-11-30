# Kiosk: floorlight on a wall display

floorlight runs full screen without a desktop under [cage](https://github.com/cage-kiosk/cage), a minimal Wayland kiosk compositor, started by systemd.

## What kiosk mode does

Start with `--kiosk`:

- full screen, no window decorations; the mouse cursor hides after 3 s without movement;
- the full editor is not reachable (the PIN-protected touch editor is, with `--touch-editor`);
- imports use the in-app file browser on `/media` (USB sticks);
- the on-screen keyboard opens for every text field;
- **idle**: after 2 minutes without input the view returns to the start view, after 5 minutes the screen dims to 20 %;
- **night**: inside the night window the screen turns off instead of dimming;
- the first touch on a dimmed or dark screen only wakes it — it never switches a lamp.

Live updates from Home Assistant do not wake the screen and draw nothing while it is off; the first frame after a wake shows the current state.

All of this is set per device in **Settings → This device → Kiosk** (back to start view after, dim after, dimmed brightness, night from–to such as `22:00-06:00`, in local time). The start view is the house's home view unless you pick a saved view there.

## Setup on Debian or Ubuntu (Raspberry Pi OS, ZimaBoard)

1. Install cage and copy the binary:
   ```sh
   sudo apt install cage
   sudo install -m 755 floorlight /usr/local/bin/floorlight
   sudo useradd --create-home --groups video,input,render floorlight
   ```
2. Set the device up once, as that user (pair it with your hub, or import a bundle from a USB stick):
   ```sh
   sudo -u floorlight floorlight pair --connect hub.local:7420 --code 123456
   # or: sudo -u floorlight floorlight import /media/usb/setup.floorlight
   ```
3. Let the kiosk control the backlight (optional; without it the screen dims with a black overlay):
   ```sh
   sudo install -m 644 packaging/udev/90-floorlight-backlight.rules /etc/udev/rules.d/
   sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=backlight
   ```
4. Install and start the service:
   ```sh
   sudo install -m 644 packaging/systemd/floorlight-kiosk.service /etc/systemd/system/
   sudo systemctl daemon-reload
   sudo systemctl enable --now floorlight-kiosk.service
   ```

To start as a client of a hub without flags, choose **Settings → This device → Start as: Client of a hub** and the hub address once; the service then needs only `--kiosk`.

## Troubleshooting

- `journalctl -u floorlight-kiosk -f` shows the log; "kiosk dims through the backlight" or "no writable backlight" tells which dimming is in use.
- The night window uses the system time zone (`timedatectl set-timezone Europe/Berlin`).
- An external monitor over HDMI usually has no sysfs backlight: the overlay is used, and "off" is a black screen.
