# The iPhone and iPad app

The floorlight iOS app shows the same 3D view, panels and settings as the desktop and the web client. It connects to your floorlight hub (on the LAN, or from anywhere through Home Assistant), keeps its pairing in the Keychain, scans the hub's pairing code with the camera and, on devices with LiDAR, scans rooms with RoomPlan.

The app is not in the App Store yet; you build it yourself with Xcode. Architecture: [ADR 0071](../decisions/0071-ios-app-architecture.md).

## Build and run

Requirements: a Mac with Xcode 15 or newer (iOS 17 SDK), and the Rust toolchain from [rustup](https://rustup.rs) (the build script adds the iOS targets itself).

1. Signing (only for a real device): copy `ios/Config/Signing.example.xcconfig` to `ios/Config/Signing.xcconfig` and fill in your team id and a bundle id of your own. The file is git-ignored.
2. Open `ios/Floorlight.xcodeproj` in Xcode, pick the **Floorlight** scheme and a Simulator or your iPhone, and press Run. The first build compiles the Rust core (`ios/build-rust.sh`, a few minutes); later builds are incremental.

From the command line (Simulator, unsigned):

```sh
cd ios
xcodebuild -project Floorlight.xcodeproj -scheme Floorlight \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath build/DerivedData \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= build
xcrun simctl install booted build/DerivedData/Build/Products/Debug-iphonesimulator/Floorlight.app
```

An ad-hoc signature (`CODE_SIGN_IDENTITY=-`) is enough for the Simulator; without any signature the Keychain refuses to store the pairing.

To ship the Rust core to another Xcode project: `ios/build-rust.sh --xcframework` writes `ios/build/FloorlightCore.xcframework` (device and Simulator, release).

## First start

1. On the hub, open **Settings → Devices** and create a pairing code (or run `floorlight hub pair --role controller` on the hub machine).
2. In the app, tap **Scan pairing code** and point the camera at the code. If the code carries the certificate fingerprint, the app checks it and asks once, **Pair with <hub>?**; tap **Pair**. Otherwise:
3. Type the hub's address (`192.168.1.10` or `hub.local:7420`) and tap **Continue**. Compare the fingerprint the app shows with the one next to the code on the hub, type the 6-digit code and tap **Pair**.

**Try the demo** opens a demo house without a hub.

## Away from home: through Home Assistant

If your hub runs as the [Home Assistant add-on](home-assistant-addon.md), the app reaches it through Home Assistant from anywhere Home Assistant is reachable (Nabu Casa or your own HTTPS address), without opening a port.

1. In the first run, tap **Connect through Home Assistant**.
2. Enter Home Assistant's address (`https://homeassistant.example.org`), your user name and password, and the code from your authenticator app if Home Assistant asks for it. The address must start with `https://`: the app signs in over networks you do not control, so it refuses a plain `http://` address. At home you do not need this route; pair with the hub directly.

The password goes to Home Assistant only. The app keeps a login that you can revoke in Home Assistant under *Profile → Security → Refresh tokens*. Through Home Assistant your Home Assistant user decides the role: administrators are admins in floorlight, everyone else is a controller.

A phone paired on the LAN and signed in to Home Assistant uses the direct connection at home and Home Assistant elsewhere, on its own.

If the hub stops accepting the phone (you removed it under *Settings → Devices*, the hub got a new certificate, or you revoked its Home Assistant login), the app deletes its stored login, says why and shows the first run again, so you can pair or sign in again. Details: [ADR 0072](../decisions/0072-remote-access-through-ha-ingress.md).

The pairing (address, device token, certificate fingerprint) is stored in the Keychain of this device only. To pair again, delete the app or revoke the device on the hub (Settings → Devices).

## Text input

The app uses the system keyboard. If you prefer floorlight's own on-screen keyboard, choose it in **Settings → Device → On-screen keyboard**.

## Deep links

`floorlight://open?room=bath&show=binary_sensor.bath_window` opens the app at a room or a device, for example from a Home Assistant notification. See [Deep links](deep-links.md).

## Background and battery

The app draws only when something changes. In the background it stops drawing; when you come back it reconnects to the hub at once and catches up. It tries the direct connection first (for up to 3 seconds) and then Home Assistant, so at home it is back on the faster LAN path even after a session away.

## Scanning rooms (RoomPlan)

On an iPhone or iPad with LiDAR, **Import** in the editor opens Apple's room scan. Tap the cross to leave it without importing. When you tap the check mark, floorlight turns the scan into walls, doors, windows, rooms and furniture boxes and opens the import preview; saving needs the admin role on the hub. On a device without LiDAR, **Import** opens Files instead: pick a RoomPlan export (the JSON of a scan made on another device) and it goes through the same preview. Details: [ADR 0074](../decisions/0074-roomplan-import.md).

## Limits

- iOS does not let apps read the Wi-Fi signal strength, so the Wi-Fi measurement mode is not available on iOS.
- The app cannot export files yet (backups, house bundles): use the desktop app or the web client for that.
- The app has been tested in the iOS Simulator; tell us how it runs on your device.
