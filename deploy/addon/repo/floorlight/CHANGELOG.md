# Changelog

The full changelog is in the main repository:
https://github.com/TexhFexLabs/floorlight/blob/main/CHANGELOG.md

## 1.1.0-rc.1
- Outdoor areas (terraces and balconies) with area tool, outdoor floor colour, and separate counts.
- 3D room lighting: sky/sun hemisphere, room-bound lamp light (incl. smart-plug lamps), and contact shadows at High/Ultra.
- Wide entity picker with suggested entities, one-click station binding (HydroNode & weather stations first), searchable object library, double casement windows, max 2 decimals, and easy LED-strip picking.
- HA panel no longer hits 401 after an expired session; fresh installs turn on "Show in sidebar" automatically once.
- Security hardening on hub pairing, ingress, and HTTP connections; wire protocol 3 (update native apps together with the add-on).

## 1.0.2
- "Import a house" in the panel works (floorlight `.ron` files).

## 1.0.1
- Maintenance release: more robust tests, a leaner repository. No change in the add-on's behaviour.

## 1.0.0
- The first public release (the same as rc.9 plus the release notes).

## 1.0.0-rc.9
- Stops cleanly when Home Assistant stops or updates the add-on (it was killed after 10 s).
- This changelog shows in the update dialog.

## 1.0.0-rc.8
- Media cover art loads in the add-on.
- The media pill follows a seek on the timeline.
- Settings → Home Assistant shows the add-on connection; no URL, token or sign-in needed.
- The entity picker names the integration (Sonos, Alexa Devices); voice-assistant twins come last.
- A media player's detail panel has a collapsed "Sound" section with its device's settings.

## 1.0.0-rc.7
- An open panel reloads itself after an add-on update.
