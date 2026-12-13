# 0072. Native remote access through Home Assistant's ingress
- Status: Accepted (owner decision E9 A, 2026-12-12: HA login + the add-on's ingress, spike first)
- Date: 2026-12-12
- Decided by: Owner (remote access without Tailscale, through HA); Claude (protocol steps, token handling, fallback order)
- Extends: [0048](0048-home-assistant-add-on.md) (a native client uses the add-on's ingress like the HA panel) and [0008](0008-home-assistant-authentication.md) (the login flow now also runs on the iOS app). [0033](0033-hub-protocol-pairing-and-roles.md) and [0037](0037-certificate-pinning-at-pairing.md) stay for LAN and VPN clients.

## Context
The iOS app pairs with the hub on port 7420 (pinned TLS, device token). Away from home that port is not reachable: Nabu Casa and most HA setups forward only Home Assistant itself. The add-on's panel already reaches the hub through HA's ingress proxy, authenticated by the HA session. A native app can walk the same path with HA's own login.

## Spike result (2026-12-12)
- HA's frontend opens an add-on panel with two WebSocket commands, both allowed for non-admin users: `supervisor/api` `POST /ingress/session` (returns a session id) and `GET /addons/<slug>/info` (returns `ingress_entry`, `/api/hassio_ingress/<token>`); it keeps the session with `POST /ingress/validate_session`, and the proxy accepts requests that carry the cookie `ingress_session=<id>`. The add-on's slug is in `get_panels` (`config.ingress`).
- The proxy forwards WebSocket upgrades and sets `X-Remote-User-Id/-Name/-Display-Name`; the hub's ingress listener (ADR 0048) already maps the HA user to a role.
- Verified end to end against the mock Supervisor proxy in `floorlight-testkit` (cookie check, prefix strip, user headers, byte pipe to the hub's real ingress listener): `crates/app/tests/ingress_link.rs`, `crates/mobile/tests/pairing_flow.rs`. **Not yet verified against a real HA OS**; the request shapes follow HA's frontend and the Supervisor API (owner checkpoint).

## Decision
- [U] **Path:** HA login flow (user, password, MFA; the existing `floorlight_ha::login` and `floorlight_link::ha_auth`) → refresh token → per connect a fresh access token → HA WebSocket → slug (`get_panels`, cached) → `ingress_entry` → ingress session → the hub's `/ws` behind `<ha>/api/hassio_ingress/<token>` with the session cookie (`floorlight_link::ingress`).
- [C] **Identity:** through ingress the HA user is the identity, as for the panel: HA admins are `admin`, everyone else `controller` (ADR 0048). The app sends `Identify` with a random 16-byte device id (kept with the credentials) so the hub's device profiles (ADR 0054) know the phone. **The LAN device token is never sent through HA:** HA's proxy would see it, and the hub's ingress port ignores it anyway. So a phone has two identities: the paired device on the LAN, the HA user remotely.
- [C] **Routes and fallback:** `HubLink` takes a list of routes (`Route::Direct` pinned LAN/VPN, `Route::Ingress`) and tries them in that order, then stays on the route that worked last. Amendment (owner decision E9, 2026-12-13): a reconnect request (the app back from the background) starts again at the first live `Direct` route, and a direct attempt with an ingress route behind it gives up after `Liveness::direct_fallback` (3 s) instead of the full 10 s connect timeout, so a phone at home returns to the LAN and one away reaches HA quickly. A route that refuses for good (revoked device token, changed certificate, revoked HA login) is dropped; the link reports `AuthFailed` / `CertificateChanged` only when every route refused.
- [C] **Tokens and lifetimes**
  - the password is sent to HA once and never stored
  - the refresh token (HA keeps it until the user revokes it under *Profile → Security → Refresh tokens*, where it shows as `https://github.com/TexhFexLabs/floorlight`) is stored in the iOS Keychain (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), never in a file or a log
  - the access token (30 minutes) lives in memory only and is refreshed 2 minutes before it expires
  - the ingress session lives in memory; HA drops sessions after 15 idle minutes, so the link confirms it every 5 minutes (`validate_session`) and opens a new one when the proxy refuses the old one
- [C] **Transport trust:** HA's own TLS with the platform's trust store (Let's Encrypt, Nabu Casa) plus an optional extra CA. **The ingress route requires `https://`** (phase-13 review I4): it is the remote route, tried on foreign networks by design, and every connect sends the non-expiring refresh token, so a plain `http://` URL would hand it to whoever answers that address on a hotel network. `http://` is accepted only for a loopback host (a local proxy, tests). An HA on the LAN needs no ingress: the direct route covers the LAN. Certificate pinning (ADR 0037) stays the trust for the direct route only.
- [C] **What the user sees:** the first run offers "Connect through Home Assistant" (URL, user, password, MFA). A device paired on the LAN and signed in to HA uses both routes.
- [C] **Recovery (phase-13 review I3):**
  - a new HA login is stored only after the app has opened one ingress session and reached the hub behind it (`ingress::probe_addon`); the add-on's slug found there is stored with it
  - when every route refuses for good, `HubLink::failure()` says why (`Refused` / `CertificateChanged`); the app deletes the Keychain item (it survives an uninstall) and shows the first run with the reason. Pairing or signing in again hands the running link new routes (`HubLink::replace_routes`)
  - a device paired on the LAN adds the HA route with `MobileApp::add_ha_access`, and `MobileApp::forget_hub` disconnects; the settings page calls them (UI wiring)

## Consequences
- `floorlight-link` gains `ha_auth` (moved from `floorlight-app`) and `ingress`; `floorlight-testkit`'s mock HA gains `get_panels`, `supervisor/api` and an ingress proxy (`MockHaHandle::enable_ingress`).
- Remote access depends on HA being reachable and on the add-on's `ingress` (on by default). The direct port stays the faster path at home.
- 👤 Owner checkpoint: sign in through Nabu Casa (or the HA URL) on a phone off Wi-Fi, check the role (admin vs. a non-admin HA user), leave the app in the background for more than 15 minutes, come back.
- Open question: whether HA's proxy keeps a WebSocket open longer than its session timeout without a validate call; the 5-minute keep-alive covers both cases.
