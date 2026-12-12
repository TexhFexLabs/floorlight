# 0073. Deep link contract
- Status: Accepted (owner decisions E8 A and E10, 2026-12-12)
- Date: 2026-12-12
- Decided by: Owner (iOS app, quick access from notifications); Claude (parameters, parser, resolution rules)
- Extends: [0047](0047-media-bar-and-quick-access.md) (quick access) for links from outside the app

## Context
A Home Assistant notification ("the window in the bath is open") should open floorlight at that room or device: on the iPhone in the floorlight app, elsewhere in the web client. Both need one contract, and the parser must be pure so desktop, web and iOS share it.

## Decision
- [U] **One set of query parameters**, all optional, unknown ones ignored:
  - `room=<room id or room name>`
  - `show=<entity>` in the house file's spelling (`light.kitchen`, `2:sensor.co2`)
  - `view=<saved view name>`
  - `page=<3d|dashboard|list|settings>`
- [U] **Native form:** `floorlight://open?…` (the iOS app registers the `floorlight` scheme). **Web form:** the same parameters in the page's query, beside the web client's own flags (`?demo&room=kitchen`).
- [C] **Parser:** `floorlight_core::deeplink::DeepLink::parse` (sans-io, tested): percent-decoding, `+` = space, links over 2048 bytes and values over 256 bytes are refused, `show` must look like an entity id, an unknown page or a `floorlight://` host other than `open` is an error, and any scheme other than `floorlight`, `http` and `https` is refused.
- [C] **Resolution:** `floorlight_ui::deeplink::resolve(house, link)` (pure): a room by id, then by name (case-insensitive); an entity to the first object bound to it (its floor wins); a view by name. Names the house does not know are reported, so the UI can show a notice instead of failing silently. A link that names a room, entity or view and no page opens the 3D view.
- [C] Applying a link never changes devices: it only navigates. A link cannot run a command, so a crafted link is harmless.

## Consequences
- The UI strand wires `resolve` into the router (switch page and floor, frame the room, open the panel, apply the view) for the native app, the web client (`floorlight_web::deep_link`) and the iOS app (`fl_app_open_url`).
- Guide: [docs/guide/deep-links.md](../guide/deep-links.md), with Home Assistant Companion notification actions.
