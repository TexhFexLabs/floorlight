# Connect your devices

Every device gets the house from the hub: the [Home Assistant add-on](home-assistant-addon.md) or a [standalone hub](hub-and-web.md). Devices never see the Home Assistant token.

| Device | How it connects |
|---|---|
| any device with HA access (add-on) | the **floorlight** entry in the HA sidebar, no pairing |
| phone or tablet browser | the web client on port 7420, paired with a code |
| Mac | the macOS app, paired with a code |
| Linux PC | the Linux app, paired with a code |
| wall display | the kiosk, paired with a code or as the hub itself ([kiosk.md](kiosk.md)) |

## Pairing codes and roles

A paired device needs a one-time **6-digit code** from the hub. An admin makes one:

- in the app or the panel: **Settings → Devices → New pairing code**, pick the role. Admins also reach it from the connection dot at the bottom of the rail and from the command palette ("Pair a device"). The code has a copy button, a countdown and a QR code for phones.
- on a standalone hub's command line: `floorlight hub pair --role viewer|controller|admin`.

A code is valid for **5 minutes** and works once. After 5 wrong codes in a minute the hub locks pairing for a while.

| Role | May |
|---|---|
| viewer | look |
| controller | look and switch |
| admin | also edit the house, change settings and pair devices |

**Settings → Devices** lists every paired device; **Revoke** removes one.

In the add-on panel the role comes from Home Assistant instead: HA administrators are admins, every other HA user is a controller.

### Check the fingerprint

Native apps (Mac, Linux, kiosk) show the hub's certificate fingerprint while pairing. Compare it with the fingerprint shown next to the code in **Settings → Devices** (or in a standalone hub's log). Pair only if they match. The app then pins that certificate, so its traffic is always encrypted ([ADR 0037](../decisions/0037-certificate-pinning-at-pairing.md)).

## Phone and tablet

**With the add-on:** open Home Assistant (the HA app or a browser) and tap **floorlight** in the sidebar. This works wherever your HA works, including over Nabu Casa.

**With a standalone hub:**

1. Make a code (role **controller** for a household member).
2. On the phone, open `http://<hub-ip>:7420/`. Without a pairing you land on the pairing page: enter the code and a name for the device. Or scan the QR code next to the code; it opens the pairing page with the code filled in.
3. The browser keeps the pairing in a cookie. With HTTPS you can add the page to the home screen.

Without HTTPS, browsers turn off WebGPU and home-screen install; the web client then uses WebGL2 and still works, just slower. For HTTPS and access from outside your home, see [remote-access.md](remote-access.md).

## macOS app

1. Download `floorlight-<version>-macos.zip` (Apple Silicon) from [GitHub Releases](https://github.com/TexhFexLabs/floorlight/releases).
2. Unzip it and move **floorlight.app** to **Applications**.
3. The app is not signed, so Gatekeeper blocks the first start. Right-click the app → **Open** → **Open**, or remove the quarantine flag once:
   ```sh
   xattr -dr com.apple.quarantine /Applications/floorlight.app
   ```
4. On the first start, choose **Connect to a hub**.
5. Enter the hub address: `<hub-ip>:7420` (with the add-on, the address of your HA host, for example `homeassistant.local:7420` or `<ha-ip>:7420`).
6. Enter the code from **Settings → Devices** and a name for the Mac.
7. Compare the fingerprint, then pair.

![The macOS app connected to the add-on as an admin](../img/phase-8/addon-mac-client.png)

The app starts in the stored role. For command-line flags, run the binary inside it, for example `/Applications/floorlight.app/Contents/MacOS/floorlight --role client --connect <hub-ip>:7420`. The Mac is for using and trying floorlight, not for a wall display.

## Linux desktop app

Install the `.deb` or unpack the tarball from [GitHub Releases](https://github.com/TexhFexLabs/floorlight/releases) (see [install.md](install.md#downloads)). Then either start `floorlight` and choose **Connect to a hub** as on the Mac, or use the command line:

```sh
floorlight pair --connect <hub-ip>:7420 --code 123456 --name laptop
floorlight --role client --connect <hub-ip>:7420
```

`pair` shows the hub's fingerprint; compare it before you confirm. To skip the flags next time, store the role and hub address in **Settings → This device → Start**.

Linux needs a Vulkan or GLES driver (Mesa) and Wayland or X11.

## Away from home

- **Add-on:** the sidebar panel goes through Home Assistant, so HA's remote access (Nabu Casa, or your own HTTPS for HA) is enough.
- **Standalone hub:** put it behind Tailscale or a reverse proxy on the hub machine: [remote-access.md](remote-access.md). Never forward port 7420 on your router.
