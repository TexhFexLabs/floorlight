# Changelog

The full changelog is in the main repository:
https://github.com/TexhFexLabs/floorlight/blob/main/CHANGELOG.md

## 2.1.0
- **Two-finger twist rotation on mobile**: Rotate the 3D floor plan naturally with two fingers (twist / opposite-direction swipe) alongside pinch-zoom and pan.
- **Clean floor-only heatmaps**: Fixed mismatched color patches and stripes on tall wall tops in heatmap mode — room heatmaps now illuminate floor slabs cleanly while walls remain crisp dark architectural glass.
- **Living 3D furniture & materials**: Replaced flat grey furniture with procedural architectural walnut & oak wood grain, woven sand-taupe sofas & bedding, honed stone kitchen countertops, satin white bathroom porcelain, brushed metals, live OLED TV & speaker glow, room-bound lamp illumination on furniture, and soft ground contact shadows (<200 KiB gzip, 0% idle GPU).
- **Perfected iOS Home Assistant Companion app experience**: Fixed duplicate top/bottom black borders, borderless architectural room labels, full-fit mobile startup zoom, gentle room-tap zoom centered cleanly above the mobile bottom sheet, and rounded climate KPIs.

## 2.1.0-rc.3
- Replaced flat grey 3D furniture with rich procedural architectural materials (smoked walnut & natural oak wood grain, cozy woven sand-taupe sofas & linen bedding, honed stone kitchen countertops, satin white bathroom porcelain, brushed metals, obsidian glass TVs, and lush green plants) — 0 extra textures, still under 200 KiB gzip.
- Active room lamps now illuminate all furniture surfaces directly (with subtle specular glints), active TVs & speakers show subtle live glow states, and soft ground contact shadows anchor every piece on the floor.

## 2.1.0-rc.2
- Improved iPhone / mobile startup camera framing so the entire floor plan fits comfortably with generous breathing room on launch.
- Fixed overly close room & device tap zoom on mobile: tapping a room now zooms gently with full room context and smoothly shifts the 3D view upward above the mobile bottom sheet.
- Cleaned up room sheet climate values (rounded temperature, humidity, CO₂, and power).

## 2.1.0-rc.1
- Fixed oversized black top & bottom borders inside the iOS Home Assistant Companion app (embedded ingress safe-area fix) and moved mobile 3D tools cleanly out of the floor plan.
- Replaced heavy dark room pills with clean, borderless floating architectural room labels and subtle temperature color tints.
- Warmer, livelier **Dark Architectural Glass + Neon** 3D look: dark slate-glass walls, richer golden light pools + lamp halos, crystalline glass windows (amber when open), textured terrace deck, and full-fit portrait framing on iPhone.

## 2.0.0
- Brand-new ultra-lightweight web interface (Svelte 5 + Three.js WebGL2, Design System v3): **185 KiB gzip** first load instead of 10 MiB uncompressed over Home Assistant Ingress — opens in under a second in the Home Assistant Companion app on Mac & iPhone.
- Strict Render-on-Demand 3D engine (0% GPU/CPU when idle or on 2D pages) with Neon floor-plan edges, room-bound light pools, smooth cutaway, and High quality by default on Mac/Desktop (no longer stuck at Low).
- Perfected UI: single-row 48 px header with `⌘K` / `Ctrl K` search, calm Zoom-LOD room & device labels, Controls-first right detail drawer & mobile bottom sheet, smart devices first, lazy-loaded Dashboard/Devices/Settings/Editor pages.
- Native Mac/iOS/Linux apps remain 100% compatible (`/ws` protocol 6 unchanged).

## 1.3.0-rc.3
- Walls follow the view: walls you look at from the front go down, walls behind stay up, inside walls drop when they hide part of a room. Tip: mark a terrace or balcony as "Outdoor" in the editor.
- Quality "Auto" climbs back up when the device has headroom and no longer gets stuck at Low on phones.
- A neon floor-plan look: glowing lines at every quality level (phones and the Home Assistant panel included) in Neon and, more subtly, in Mono Dark.

## 1.3.0-rc.2
- Pairing a browser on the add-on's own address works again (it failed with "foreign origin"), and the pairing page fits phones.
- Status callouts in the 3D view stay on screen on phones.
- Devices can opt out of "All on / All off", a robot vacuum asks before it starts, viewers only see placed cameras, the heatmap keeps its extra source, floor-plan pictures up to 8 MiB.

## 1.3.0-rc.1
- Release candidate of 1.3: new clean interface (tabs, real dialogs, back button everywhere), sharper 3D lines and lamp symbols, a fast mobile quality tier, no black bars in the Home Assistant app, music controls hidden by default, room sheet, drag to dim, cameras, people, energy, appliances and vacuums. Your house file is migrated to schema 2; a backup is kept. Back up the add-on before you update.

## 1.2.3
- Smoother 3D view on low-power Intel boards: quality Auto leaves the contact shadows off there (they cost about 10 ms per frame).

## 1.2.2
- Maintenance release: no add-on changes (the Mac app shows its icon in the Dock when started from source).

## 1.2.1
- Announcements on Home Assistant Cloud work: the hub sends a language the TTS engine speaks (`de-DE`, not `de`).
- Settings → Hub → Announcements: pick the voice, then its language by name, searchable, common languages on top.
- "Play test" says whether Home Assistant played it, with HA's message if not.
- Settings: every section spans the window; fields line up.
- Protocol 5: update the add-on and every app together.

## 1.2.0
- Device profiles on the hub: every app, kiosk and panel browser has its own settings (theme, UI size, location room, notifications, hidden floors and rooms); admins set defaults and locks for all devices in Settings → Devices and Defaults.
- Alert announcements: a new alert can be spoken on a Home Assistant speaker (TTS, music ducks), in the device's language, outside quiet hours.
- Three new themes: Neon, Fjord and Sand.
- New app icon (open box with a lit floor) everywhere, incl. the add-on.
- Settings: one save bar for the whole form, clearer rows, "Add a device" tiles for pairing.
- Protocol 4: update the add-on and every app together.

## 1.1.2
- Touch: a two-finger twist now turns the house with the fingers (it turned the other way).
- Taps on the settings and list pages no longer switch lamps in the hidden 3D view behind them.

## 1.1.1
- Phone: compact media bar across the screen; the quick access pill hides while media plays; slimmer header and 3D tool column.
- Start view fits the whole house on any window shape (portrait phones too) and follows rotation.
- Touch: tap tolerates finger wobble; pinch, pan and the new two-finger twist start past a threshold; no iOS magnifier or page bounce.
- Live browser demo with a one-floor demo house: https://texhfexlabs.github.io/floorlight/

## 1.1.0
- Outdoor areas (terraces and balconies) with area tool, outdoor floor colour, and separate counts.
- 3D room lighting: sky/sun hemisphere, room-bound lamp light (incl. smart-plug lamps), and contact shadows at High/Ultra.
- Wide entity picker (840 px) with real device + entity names, Home Assistant room/area and integration on line 1, technical entity id on line 2, room/integration search, and suggested entities first.
- One-click station binding (HydroNode & weather stations first), searchable object library, max 2 decimals, and easy LED-strip picking.
- Double casement windows / patio doors with 90° door-swing animation and optional second contact sensor (1 sensor opens both sashes; 2 sensors open left and right independently).
- Web panel clipboard & shortcuts (`⌘A/C/V/X/Z` on macOS, `Ctrl+…` on Windows/Linux), no more 401 after expired HA ingress sessions, automatic "Show in sidebar" on fresh installs, and hub/web security hardening.
- Wire protocol 3: update native apps together with the add-on.

## 1.1.0-rc.2
- Entity picker: 840 px wide; line 1 shows the real device + entity name with HA room/area and integration at the right (`Schlafzimmer · Matter`); line 2 shows the technical entity id; search matches room and integration too.
- Web panel clipboard & shortcuts: detects macOS (`⌘A / ⌘C / ⌘V / ⌘X / ⌘Z`) and Windows/Linux (`Ctrl+…`), copies to the real browser clipboard, and pastes via native browser paste events.
- Double casement windows / patio doors: optional second contact sensor for the right sash (1 sensor opens both sashes together in a 90° door swing; 2 sensors open left and right independently); any opening can switch between Door, Window and Double.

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
