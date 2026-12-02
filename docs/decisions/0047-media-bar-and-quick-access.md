# 0047. Media bar and quick access bar
- Status: Accepted (owner decision, 2026-12-01)
- Date: 2026-12-01
- Decided by: Owner (two glass pills at the bottom, live seconds while playing, quick list hub-wide with a per-device override, no own Spotify login); Claude (selection rules, storage, protocol)
- Extends: [0022](0022-media-weather-station-and-hydronode.md) (media), the redraw policy of SPEC §8, and the settings split of [0033](0033-hub-protocol-pairing-and-roles.md).

## Context
With the floor, heatmap and wall controls moving to the right column (design §11), the bottom of the 3D stage is free. The owner wants a slim "now playing" bar (Sonos first) and a quick access bar with 1–10 HA toggles or modes.

## Decision
- [U] **Two glass pills** at the bottom of the stage: the media pill in the centre and the quick pill to its right. On Phone the media pill sits above the tab bar, and the quick chips scroll sideways. Each can be hidden per device.
- [U] **Everything goes through HA.** There is no own Spotify login. HA's Spotify integration exposes the Spotify Connect devices as its `source_list`; choosing one moves playback.
- **Media pill content:**
  - [C] artwork 32 px, title and artist, the player name
  - [C] previous, play/pause, next
  - [C] position "1:23 ━━○── 3:45", seekable when the player supports `SEEK`
  - [C] a **Group** popover: every player with a `group_members` attribute as a check row (join/unjoin, as the panel does today)
  - [C] a **Source** popover (`source_list`)
- [C] **Which player:** the one that most recently started playing, among the media players bound in the house plus the extra players the device lists in its settings. A chip in the pill switches between players that are playing now. A device can pin one player.
- [U] **Seconds tick:** while the shown player is `playing` and the pill is visible, the UI requests one UI-only frame per second (scene cache blit + egui, no scene render). The position is interpolated from `media_position` + `media_position_updated_at`. The tick is off when paused, when the pill is hidden, while the kiosk is dimmed and at night. This stays inside the "at most once per second" rule for continuous values. Idle stays 0 frames when nothing plays.
- [U] **Quick access:**
  - 1–10 entries.
  - Allowed domains: `switch`, `light`, `input_boolean`, `fan` (toggle chips); `scene`, `script`, `button` (run chips); `select`, `input_select` (a mode chip with a popover).
  - Unavailable entries show a dimmed chip.
- [U] **Storage:**
  - the hub-wide default list in `hub.toml` `[quick] entities = [...]`, edited by admins in Settings → Hub
  - per device in `config.toml` `quick = "hub" | "hidden" | [list]`, edited in Settings → This device
  - The default list reaches **every** client, whatever its role, in a new appended message `ServerMsg::QuickList(Vec<EntityRef>)`. The hub sends it after the welcome and again when an admin changes it. It cannot ride on the hub settings message, because `GetHubSettings` is admin-only. Admins edit it through the existing hub settings save (`HubSettings.quick`). The protocol version stays 1.
- [C] Commands go through the replica as every command does (optimistic for toggles). The UI never talks to HA directly.

## Rationale
- One pill per job keeps both readable.
- HA already normalises Sonos, Spotify and the rest, so a second integration would only add a login and token storage.

## Consequences
- Tests:
  - `active_player_is_last_started`, `pinned_player_wins`
  - `tick_only_while_playing_and_visible`, `tick_off_when_dimmed`
  - `position_interpolates`, `seek_only_with_feature`
  - `group_popover_joins_and_unjoins`
  - `quick_list_reaches_viewer_and_controller`, `quick_list_resent_on_change`
  - `quick_device_override_hidden_and_list`, `quick_rejects_unsupported_domain`, `quick_max_10`
  - `select_chip_sets_option`
- The `ui-anim` bench gains a "playing" case: 1 frame per second, no scene render.

## Addendum 1 (2026-12-02): protocol version 2
- Decided by: Owner (answer Q2 in PR #56)
- "The protocol version stays 1" above no longer holds. Phase 8 changed the wire format in
  several places (`Welcome` carries the device, `HaInfo`, the hub settings, `QuickList`), so an
  app or hub from before phase 8 would decode garbage instead of refusing. `PROTOCOL_VERSION` is
  **2** before 1.0.0. The handshake of ADR 0033 is unchanged: the `Hello` layout is frozen, a hub
  answers a mismatched `Hello` with the error and closes, and the app shows `protocol-mismatch`
  ("update floorlight on this device or on the hub") without retrying.
- The app version stays 1.0.0; the protocol integer is independent of it.
- Tests: `version_is_two`, `version_mismatch_is_answered_then_closed` (an app on protocol 1 against
  this hub), `major_mismatch_is_a_clear_error` (a newer hub), `version_mismatch_closes` (fan-out).
