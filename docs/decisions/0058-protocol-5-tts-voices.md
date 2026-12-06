# 0058. Protocol 5: TTS voices and the test announcement's answer
- Status: Accepted (owner request 2026-12-06 after the live Sonos test: Home Assistant Cloud refused `language=de`)
- Date: 2026-12-06
- Decided by: Owner (pick the engine first, then the language by name, searchable, common languages on top); Claude (wire format, matching rule)

## Context
1.2.0 sent the device's bare language (`de`, `en`) with every announcement. Google Translate speaks `de`, but Home Assistant Cloud only lists region codes (`de-DE`, `de-AT`, …) and answered "Language de is not supported". The hub ignored HA's answer, so the alert stayed silent and "Play test" looked fine.

## Decision
- [C] `PROTOCOL_VERSION` goes from 4 to **5**. A 1.2.0 client and a 1.2.1 hub refuse each other with the existing clear message; the add-on and the apps are updated together.
- [C] `HubSettings` gains `tts_language: Option<Box<str>>` (stored in `hub.toml`, a language code; `None` = Automatic) and the read-only `tts_voices: Vec<TtsVoice { engine, languages }>`, which the hub fills from HA's `tts/engine/list` after each snapshot. A `SetHubSettings` cannot change `tts_voices`.
- [C] `ServerMsg::TestAnnounceResult { error: Option<Box<str>> }` (appended) answers `TestAnnounce` once HA has answered the `play_media` call: `None` = played, `Some` = HA's message. `Refused { what: "test-announce-no-speaker" }` says the device has no speaker or HA has no TTS engine; `Refused { what: "test-announce" }` stays the role and 10 s limit.
- [O] **Matching** (`floorlight_core::announce::voice_language`): the hub's language if set, else the device's; matched case-insensitively against the engine's list: the exact code, then the usual country (`de` → `de-DE`, `en` → `en-US`, `pt` → `pt-BR`, …), then the first variant. Without a list (HA did not answer) the code goes out as is, as in 1.2.0.
- [O] **Picker**: Settings → Hub → Announcements: **Voice** (the engine), then **Language**: "Automatic (device language)" and every language of that engine by name (`de-AT` = "German (Austria)" / "Deutsch (Österreich)") with the code dim beside it. A search field filters by English or German name or code. English, German, French, Spanish, Italian, Dutch and Portuguese lead under "Common" (each in its usual country), the rest follow by name under "All languages". A language the newly picked engine does not speak goes back to Automatic.
- [C] **Names**: generated from the macOS CLDR data by `tools/gen_lang_names.swift` into `crates/ui/src/lang_names_gen.rs` (languages, regions, scripts in English and German). No new dependency.
- [C] A failed alert announcement is now logged (`warn`, HA's message).

## Rationale
- HA's engine list is the only source that knows which codes an engine takes; matching on it keeps "Automatic" working for both engine styles.
- The test's answer makes a wrong voice visible where it is set up, instead of a silent alert later.

## Consequences
- 1.2.0 clients cannot connect to a 1.2.1 hub (and the other way round); both say so.
- The demo lists two engines with HA's language lists, so the picker can be tried without HA.
