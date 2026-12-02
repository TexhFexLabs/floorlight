# Troubleshooting

Sources: `docs/guide/*.md`, `deploy/addon/repo/floorlight/DOCS.md`, `CHANGELOG.md`,
`crates/ui/i18n/en/main.ftl` (messages quoted verbatim).

Ask first: which setup (add-on, hub, kiosk), which device, which version on the device and on
the hub (**Settings → This device** shows **Version**).

## Messages and what they mean

| The user sees | Cause | Fix |
|---|---|---|
| "The hub speaks another protocol version: … Update floorlight on this device or on the hub." / "this app …, hub … – update both to the same version" / a **Hub x / y** pill in the header | App and hub are different versions (1.0.0 uses wire protocol 2; apps from before it and hubs after it refuse each other) | **Update both** to the same release. Add-on: update the add-on in HA and the Mac/Linux app from the same release. The web client is served by the hub and reloads itself after a hub update. |
| "The hub's certificate changed. Pair this device again (floorlight pair)." + **Pair again** | The hub has a new certificate (reinstalled hub, add-on uninstalled and installed again, its data deleted) | Pair again with a new code; compare the fingerprint first. |
| "Home Assistant rejected the access. Sign in again in Settings → Home Assistant." / "Sign-in refused" / "Signed out of Home Assistant. Sign in again." | The HA token or refresh token was revoked or expired | **Settings → Home Assistant**: sign in again or store a new long-lived token. Under the add-on this should not happen; restart the add-on and check its log. |
| "Connection lost. Reconnecting (attempt n) …" / "Controls paused" | HA (or, for a client, the hub) is unreachable | floorlight retries on its own (1 s up to 30 s). Check HA / the hub is running and reachable. No commands are queued while offline. |
| "Home Assistant is not reachable at this address." | Wrong HA address | Use e.g. `http://homeassistant.local:8123`; check the host from the hub machine. |
| "Signing in needs a secure connection (HTTPS or this device)." / "Credentials can only be entered over HTTPS or on the hub machine itself …" | Browser over plain HTTP | Sign in from a native app, on the hub's own screen, or over HTTPS (Tailscale / reverse proxy). |
| "Only an admin device can load the Home Assistant entities." | Device is paired as viewer/controller | Pair as **Admin** (or, under the add-on, use an HA administrator account). |
| "The HA registry is not readable with this token; showing the state list." | The HA user behind the token is not an HA admin | Use an HA admin's token/sign-in, or pick entities from the state list. |
| "This region is not closed: the red circles mark open wall ends." | A room was drawn where walls do not meet | Close the gap in the wall tool (ends snap to corners). |
| "There is no house "…" in the houses folder." | Active-house name not in `houses/` | Put the `.ron` into the houses folder or pick another. |
| "The demo cannot save. Connect to a hub." | Running `--demo` | Use a real hub or standalone instance. |
| "Too many wrong PINs. Try again in a minute." | Touch PIN lockout | Wait a minute. |

## Cannot connect an app to the hub

1. **Port 7420.** Standalone hub: the hub listens on 7420 (or `--port`); the firewall must allow
   it. Add-on: the option **Port for apps** (`direct_port`) must be on (default), and the app
   connects to `<HA host IP>:7420`, not to HA's 8123.
2. **Code expired or used.** Codes last 5 minutes and work once. Make a new one in **Settings →
   Devices**. Too many wrong codes lock pairing for a minute (5 wrong per minute).
3. **Fingerprint mismatch.** The fingerprint shown by the app while pairing must equal the one
   in **Settings → Devices** (or the hub's log). If not, do not pair: you are not talking to your
   hub.
4. **Version mismatch.** See the first row above.

## Browser problems

- **Slow or no WebGPU over HTTP.** Expected: without HTTPS, browsers disable WebGPU and the web
  client uses WebGL2. Use Tailscale or a reverse proxy on the hub machine
  (`docs/guide/remote-access.md`). `?stats=1` shows the graphics API.
- **Page loads but never connects behind a proxy.** The proxy runs on another machine or drops
  the `Host` header; the hub refuses the WebSocket (`403 foreign origin`). Run the proxy on the
  hub machine and keep `Host`.
- **Browser goes back to the pairing page.** The device was revoked in **Settings → Devices**, or
  the cookie expired (400 days). Pair again.
- **Web client switched off:** the hub setting **Web client** (`web = false`) makes the page
  answer 404. Turn it on in **Settings → Hub**.

## Add-on specifics

- **Logs:** HA → Settings → Add-ons → floorlight → **Log** tab. For more detail set the option
  **Log level** to `debug` and restart the add-on.
- **Panel shows no admin features for an HA admin:** the add-on could not read HA's user list.
  Add the HA user id to **Admin users (fallback)**.
- **First run shows "Set up your house":** no house yet. **Draw the house** or **Import a house**.
- **Data:** in the add-on's `/data`, part of HA backups. Uninstalling deletes it; paired apps
  then need to pair again.

## Hub / kiosk specifics

- Hub log: the terminal or `journalctl -u floorlight-hub -f` (`.deb`). More detail:
  `FLOORLIGHT_LOG=info,floorlight_hub=debug`.
- Kiosk log: `journalctl -u floorlight-kiosk -f`. "kiosk dims through the backlight" or "no
  writable backlight" says which dimming is used; an HDMI monitor usually has no backlight
  control (a black overlay is used).
- Night window uses the system time zone (`timedatectl set-timezone …`).
- Lost the first admin code: on the hub machine `floorlight hub pair --role admin`.

## Display looks wrong or slow

- Lower **Settings → This device → Display → Quality** (High → Medium; **Auto** adapts).
- F3 shows a debug HUD with FPS, frame time and graphics backend.
- A missing roof: the roof shows only with all walls **High**; **Roof** in the layers popover may
  hide it.
- A heatmap message such as "No room has a temperature sensor…": bind climate sensors in the
  room's settings in the editor, or place a sensor object in a room.

## Starting over

`docs/guide/clean-slate.md` removes every floorlight file, setting and secret (hub, `.deb`, macOS,
add-on). Export a backup first (**Settings → Backup file → Export …**).
