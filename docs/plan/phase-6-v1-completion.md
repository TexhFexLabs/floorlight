# Phase 6 – V1 completion

**Goal:** settings, setup, kiosk and release are complete. The project goes public with `1.0.0`.

Legend: see [phase 1](phase-1-foundation.md). The step-level plan is written when this phase starts.

---

## WP6.1 Settings, bundle, backups · branch `wp/6.1-settings`

### P6.1.1 Settings UI · M · 👤
- **Accept:**
  - Every config value can be edited in the app: role, hub, HA, houses, theme, language, quality, markers, kiosk, thresholds, devices.
  - Changes are validated before writing. `config.toml` is written atomically.
  - No hand-edit workflow is offered.
  - 👤 Usability check.
- **Deps:** P3.1.5

### P6.1.2 `.floorlight` bundle export and import · M
- **Accept:**
  - The bundle is a zip containing `manifest.toml` (format version, app version, created), `config.toml`, `houses/` and `themes/`.
  - Secrets are included only if the user ticks "include credentials", and a warning is shown.
  - Import validates the bundle and shows a diff summary before applying it.
  - `floorlight import <file>` works from the CLI.
  - Tests: a round trip is lossless, and a bundle with a newer major version is refused.
- **Deps:** P6.1.1

### P6.1.3 Backup rotation and restore · S
- **Accept:**
  - The basic backups from P2.2.8 are extended with one daily backup kept for 14 days and a hard cap of 50 MB (oldest removed first).
  - A restore UI lists backups by date and type, and restoring first creates a backup of the current state.
- **Deps:** P2.2.8

Owner feedback (2026-11-29) for P6.1.1: the settings show plainly which role this app has (standalone, hub, hub+app, client) and, for a client, which hub it is connected to and whether that hub is reachable and up to date. User themes can be imported from the settings (phase 5 review M5).

## WP6.2 Authentication · branch `wp/6.2-auth`

### P6.2.1 HA login flow · M
- **Accept:**
  - Implements `/auth/login_flow` (username, password, an MFA step if required) → `/auth/token` → access and refresh tokens, using `ureq`.
  - The client id is the project URL.
  - Refresh happens automatically before expiry. If the refresh token is revoked, the user is asked to log in again.
  - Credentials are stored in `credentials.toml` (0600).
  - Tests run against the mock: success, MFA, wrong password, expired refresh.
- **Deps:** P1.4.5

### P6.2.2 Optional keyring · S
- **Accept:**
  - Feature `keyring` (keyring 4: Secret Service store on Linux, Keychain on macOS).
  - If the keyring is unavailable (kiosk, no D-Bus session), the app falls back to the 0600 file with a log message.
- **Deps:** P6.2.1

## WP6.3 Kiosk · branch `wp/6.3-kiosk`

### P6.3.1 On-screen keyboard · M · 👤
- **Accept:**
  - An egui on-screen keyboard (QWERTZ and QWERTY, number pad, special characters for URLs) opens automatically when a text field gains focus in kiosk or touch mode.
  - It also works in the web client.
  - 👤 Check with mouse now, on touch hardware later.
- **Deps:** P1.6.7

### P6.3.2 Kiosk mode and power behaviour · M · 👤 🧪
- **Accept:**
  - `--kiosk`: fullscreen, no window decorations, cursor hidden after 3 s.
  - After 2 min idle the view returns home. After 5 min it dims to 20 %, through `/sys/class/backlight/*/brightness` when writable (udev rule documented), otherwise with a software overlay.
  - During the night window (configurable) the screen goes off: backlight 0 or a black frame. Touch wakes it.
  - Dimming must not cause continuous redraws.
  - Shipped: `docs/guide/kiosk.md` and `packaging/systemd/floorlight-kiosk.service` (cage).
  - 🧪 A real display is needed. 👤 Test on the ZimaBoard with a monitor.
- **Deps:** P6.3.1, P2.3.3

## WP6.4 Localisation completion · branch `wp/6.4-i18n`

### P6.4.1 Complete German and English · M · 👤
- **Accept:**
  - Every UI string goes through Fluent, with no hard-coded user-facing strings (CI grep lint).
  - The German and English key sets match.
  - Plural forms use Fluent selectors.
  - The language follows the system locale and can be overridden in settings.
  - 👤 The owner proofreads the German.
- **Deps:** P6.1.1

## WP6.6 UI and design pass · branch `wp/6.6-design`

Owner feedback after phase 5 (2026-11-29): the app works, but it must look and feel finished, natively and in the browser.

### P6.6.1 Design system and panels · M · 👤
- **Accept:** one egui style for both themes (spacing, type scale, corner radius, colours from the theme files); the device detail panel (long press), the overlay cards and the hub/settings windows redesigned on it; screenshots of every panel at 800×480 and 1920×1080 in both themes; 👤 design review.
- **Deps:** P5.3.1

### P6.6.2 Object and device lists · M · 👤
- **Accept:** a searchable list of the house's objects and of the HA devices/entities (left/right side panels), selecting an object focuses it in 3D and opens its panel; entity picking from the list in the editor.
- **Deps:** P6.6.1, P5.F.5

### P6.6.3 Pairing by QR code · S · 👤
- **Accept:** the admin "issue code" view also shows a QR code that opens the hub's pairing page with the code filled in (URL with the code, never a token); scanning on the phone pairs it. New dependency only with an ADR 0031 addendum (a small QR encoder, or a hand-written one).
- **Deps:** P3.1.2

## WP6.5 Release · branch `wp/6.5-release`

### P6.5.1 V1 budget verification · M · 👤 🧪
- **Accept:**
  - `docs/perf/v1.md` covers every SPEC §7 budget on Docker (relative), the Mac and the ZimaBoard. It also includes the web results on a phone.
  - Pi columns are marked "unverified" unless the owner has hardware by then.
  - Any failing budget is escalated to the owner with measurements before anything is loosened.
- **Deps:** all of phases 1–5

### P6.5.2 Documentation · M
- **Accept:**
  - `README` covers what floorlight is, screenshots, quick start for each role, and the status.
  - `docs/guide/`: install, first house, HA setup, hub and web, kiosk, backups.
  - `docs/architecture.md` describes the crates, data flow and extension points.
  - Contributor docs explain how to add a `DeviceKind`, `OverlayWidget`, `DataSource` or `Importer`.
- **Deps:** P6.5.1

### P6.5.3 Release 1.0.0 and going public · S · 👤
- **Accept:**
  - The `CHANGELOG` has a `1.0.0` section.
  - The tag `v1.0.0` is created after green CI.
  - The release binaries are built after `cargo xtask web-build` with `FLOORLIGHT_REQUIRE_WEB=1` set, as CI job `web` does: `build.rs` only warns when `dist/` is missing, so without the variable a release could ship without the web client (phase 3 review N2).
  - A secret scan of the full history passes.
  - 👤 **The owner switches the repository to public**; Claude does not.
- **Deps:** P6.5.2
