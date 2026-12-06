//! The core host's side of alert announcements (P10.6.5, design §4.5 item 6, ADR 0054):
//! turns the stored device profiles into [`Listener`]s, resolves their speakers and the
//! TTS engine, and words the alerts in each device's language.

use floorlight_core::announce::Listener;
use floorlight_house::House;
use floorlight_protocol::{
    Alert, AlertRule, AlertSeverity, EntityInfo, EntityRef, EntityState, FieldKey, ProfileView,
    SourceId,
};
use floorlight_ui::I18n;

/// `media_player` entities only.
fn is_player(e: &EntityRef) -> bool {
    e.source == SourceId(0) && e.id.as_str().starts_with("media_player.")
}

/// The device's speaker: an explicit entity, else (`auto` or unset) the `media_player`
/// of an object in its location room, else one whose HA area has the room's name.
pub fn speaker(
    view: &ProfileView,
    house: Option<&House>,
    registry: Option<&[EntityInfo]>,
) -> Option<EntityRef> {
    let set = view.current(FieldKey::AnnounceSpeaker).0.map(str::trim);
    if let Some(id) = set.filter(|s| !s.is_empty() && *s != "auto") {
        let e = floorlight_house::Entity(id.into()).to_ref();
        return is_player(&e).then_some(e);
    }
    let room_id = view.current(FieldKey::LocationRoom).0?;
    let house = house?;
    if let Some(e) = floorlight_ui::quick_bar::room_entities(house, room_id)
        .into_iter()
        .find(is_player)
    {
        return Some(e);
    }
    let room = house
        .floors
        .iter()
        .flat_map(|f| &f.rooms)
        .find(|r| r.id.as_str() == room_id)?;
    registry?
        .iter()
        .find(|i| {
            is_player(&i.id)
                && i.area
                    .as_deref()
                    .is_some_and(|a| a.trim().eq_ignore_ascii_case(room.name.trim()))
        })
        .map(|i| i.id.clone())
}

/// The least severe alert a device wants to hear (`all | warning | critical`).
fn min_severity(v: Option<&str>) -> AlertSeverity {
    match v {
        Some("critical") => AlertSeverity::Critical,
        Some("warning") => AlertSeverity::Warning,
        _ => AlertSeverity::Notice,
    }
}

/// `HH:MM-HH:MM` as minutes after midnight; anything else is no window.
fn window(v: &str) -> Option<(u16, u16)> {
    let hm = |t: &str| -> Option<u16> {
        let (h, m) = t.trim().split_once(':')?;
        let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some(h * 60 + m)
    };
    let (a, b) = v.trim().split_once('-')?;
    Some((hm(a)?, hm(b)?))
}

/// The device's language: its own setting, else `fallback` (the hub's locale).
fn language(view: &ProfileView, fallback: &str) -> Box<str> {
    match view.current(FieldKey::Language).0 {
        Some("de") => "de".into(),
        Some("en") => "en".into(),
        _ => fallback.into(),
    }
}

/// The hub's voice settings for the announcements (1.2.1).
#[derive(Clone, Copy, Debug, Default)]
pub struct Voice<'a> {
    /// The language set on the hub (`de-DE`); `None`: each device's language.
    pub language: Option<&'a str>,
    /// The languages the engine speaks; `None` while Home Assistant has not said.
    pub supported: Option<&'a [Box<str>]>,
}

impl Voice<'_> {
    /// The text language and the engine's language code for a device speaking `device`.
    pub fn resolve(&self, device: &str) -> (Box<str>, Option<Box<str>>) {
        let lang = floorlight_core::announce::text_language(self.language, device);
        let code = match self.language {
            Some(l) => Some(l.into()),
            None => floorlight_core::announce::voice_language(&lang, self.supported),
        };
        (lang, code)
    }
}

/// The listener for one device: `None` unless its mode is `announce` and it has a
/// speaker. Quiet hours default to the device's kiosk night window.
pub fn listener(
    view: &ProfileView,
    house: Option<&House>,
    registry: Option<&[EntityInfo]>,
    fallback_lang: &str,
    voice: Voice<'_>,
) -> Option<Listener> {
    if view.current(FieldKey::AnnounceMode).0 != Some("announce") {
        return None;
    }
    let set = |k| view.current(k).0.filter(|v: &&str| !v.trim().is_empty());
    let quiet = set(FieldKey::AnnounceQuiet)
        .or_else(|| set(FieldKey::KioskNight))
        .and_then(window);
    let (lang, code) = voice.resolve(&language(view, fallback_lang));
    Some(Listener {
        speaker: speaker(view, house, registry)?,
        min: min_severity(view.current(FieldKey::AnnounceMin).0),
        quiet,
        lang,
        voice: code,
    })
}

/// Whether a device wants announcements with an automatic speaker (the HA area lookup
/// needs the registry).
pub fn wants_auto(view: &ProfileView) -> bool {
    view.current(FieldKey::AnnounceMode).0 == Some("announce")
        && view
            .current(FieldKey::AnnounceSpeaker)
            .0
            .is_none_or(|s| s.trim().is_empty() || s.trim() == "auto")
}

/// The TTS entity: the hub setting, else the first `tts.*` entity HA has.
pub fn engine<'a>(
    configured: Option<&'a str>,
    mut entities: impl Iterator<Item = &'a EntityRef>,
) -> Option<&'a str> {
    configured.or_else(|| {
        entities
            .find(|e| e.source == SourceId(0) && e.id.as_str().starts_with("tts."))
            .map(|e| e.id.as_str())
    })
}

/// The spoken text for `a` ("Attention: bathroom window open for 10 minutes").
pub fn speech(a: &Alert, state: Option<&EntityState>, i18n: &I18n, unix_ms: u64) -> String {
    let name = state
        .and_then(
            |s| match floorlight_protocol::attr(&s.attributes, "friendly_name") {
                Some(floorlight_protocol::AttrValue::Str(n)) => Some(n.to_string()),
                _ => None,
            },
        )
        .unwrap_or_else(|| a.entity.id.as_str().to_owned());
    let mut args = floorlight_ui::FluentArgs::new();
    args.set("name", name);
    args.set(
        "n",
        (unix_ms.saturating_sub(a.since_ms) / 60_000).max(1) as i64,
    );
    let value = state.map_or_else(
        || a.value.map(|v| format!("{v:.0}")).unwrap_or_default(),
        |s| s.state.to_string(),
    );
    args.set("value", value);
    let key = match a.rule {
        AlertRule::Open => "announce-open",
        AlertRule::Unavailable => "announce-unavailable",
        AlertRule::Battery => {
            args.set("value", format!("{:.0}", a.value.unwrap_or(0.0)));
            "announce-battery"
        }
        AlertRule::Threshold => "announce-threshold",
    };
    i18n.t_args(key, Some(&args)).into_owned()
}

/// The hub's own language from its locale, for devices without one.
pub fn hub_language() -> &'static str {
    ["FLOORLIGHT_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .map_or("en", |v| floorlight_ui::language_from_locale(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::Profile;

    fn e(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn house() -> House {
        let mut h =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        for o in &mut h.floors[0].objects {
            o.entity = Some(floorlight_house::Entity("media_player.kitchen".into()));
        }
        h
    }

    fn room_id(h: &House) -> String {
        h.floors[0].rooms[0].id.as_str().to_owned()
    }

    fn view(values: &[(FieldKey, &str)], room: Option<&str>) -> ProfileView {
        let mut own = Profile::default();
        for (k, v) in values {
            own.values.insert(*k, (*v).into());
        }
        if let Some(r) = room {
            own.houses
                .entry("home".into())
                .or_default()
                .insert(FieldKey::LocationRoom, r.into());
        }
        ProfileView {
            own,
            house: "home".into(),
            ..ProfileView::default()
        }
    }

    #[test]
    fn auto_speaker_uses_location_room_player() {
        let h = house();
        let v = view(&[(FieldKey::AnnounceMode, "announce")], Some(&room_id(&h)));
        let l = listener(&v, Some(&h), None, "en", Voice::default()).unwrap();
        assert_eq!(l.speaker, e("media_player.kitchen"));
        assert_eq!(l.min, AlertSeverity::Notice);
        assert!(wants_auto(&v));
    }

    #[test]
    fn auto_speaker_falls_back_to_the_ha_area_of_the_room() {
        let mut h = house();
        for o in &mut h.floors[0].objects {
            o.entity = Some(floorlight_house::Entity("light.demo".into()));
        }
        let name = h.floors[0].rooms[0].name.clone();
        let reg = [EntityInfo {
            id: e("media_player.sonos"),
            name: "Sonos".into(),
            device: None,
            device_id: None,
            platform: None,
            category: None,
            hidden: false,
            area: Some(name.to_uppercase().into()),
        }];
        let v = view(&[(FieldKey::AnnounceMode, "announce")], Some(&room_id(&h)));
        assert_eq!(
            speaker(&v, Some(&h), Some(&reg)),
            Some(e("media_player.sonos"))
        );
        assert_eq!(speaker(&v, Some(&h), None), None, "no registry, no area");
    }

    #[test]
    fn explicit_speaker_wins_and_off_means_no_listener() {
        let h = house();
        let v = view(
            &[
                (FieldKey::AnnounceMode, "announce"),
                (FieldKey::AnnounceSpeaker, "media_player.hall"),
                (FieldKey::AnnounceMin, "critical"),
                (FieldKey::Language, "de"),
            ],
            Some(&room_id(&h)),
        );
        let l = listener(&v, Some(&h), None, "en", Voice::default()).unwrap();
        assert_eq!(l.speaker, e("media_player.hall"));
        assert_eq!(l.min, AlertSeverity::Critical);
        assert_eq!(&*l.lang, "de");
        assert!(!wants_auto(&v));
        let off = view(&[(FieldKey::AnnounceSpeaker, "media_player.hall")], None);
        assert!(listener(&off, Some(&h), None, "en", Voice::default()).is_none());
    }

    /// 1.2.1: the device's language is matched to the engine's list (HA Cloud: `de` →
    /// `de-DE`); a language set on the hub wins and picks the texts' language.
    #[test]
    fn voice_follows_the_engines_list_or_the_hub() {
        let v = view(
            &[
                (FieldKey::AnnounceMode, "announce"),
                (FieldKey::AnnounceSpeaker, "media_player.hall"),
                (FieldKey::Language, "de"),
            ],
            None,
        );
        let cloud: Vec<Box<str>> = vec!["de-AT".into(), "de-DE".into(), "en-US".into()];
        let auto = Voice {
            language: None,
            supported: Some(&cloud),
        };
        let l = listener(&v, None, None, "en", auto).unwrap();
        assert_eq!((&*l.lang, l.voice.as_deref()), ("de", Some("de-DE")));
        let set = Voice {
            language: Some("en-US"),
            supported: Some(&cloud),
        };
        let l = listener(&v, None, None, "de", set).unwrap();
        assert_eq!((&*l.lang, l.voice.as_deref()), ("en", Some("en-US")));
        // unknown list: the plain code, as before
        let l = listener(&v, None, None, "en", Voice::default()).unwrap();
        assert_eq!(l.voice.as_deref(), Some("de"));
    }

    #[test]
    fn quiet_hours_default_to_the_kiosk_night() {
        let v = view(
            &[
                (FieldKey::AnnounceMode, "announce"),
                (FieldKey::AnnounceSpeaker, "media_player.hall"),
                (FieldKey::KioskNight, "22:00-06:30"),
            ],
            None,
        );
        assert_eq!(
            listener(&v, None, None, "en", Voice::default())
                .unwrap()
                .quiet,
            Some((22 * 60, 6 * 60 + 30))
        );
        let mut own = v.clone();
        own.own
            .values
            .insert(FieldKey::AnnounceQuiet, "12:00-13:00".into());
        assert_eq!(
            listener(&own, None, None, "en", Voice::default())
                .unwrap()
                .quiet,
            Some((720, 780))
        );
    }

    #[test]
    fn engine_is_the_setting_or_the_first_tts_entity() {
        let ents = [e("light.a"), e("tts.piper"), e("tts.cloud")];
        assert_eq!(engine(None, ents.iter()), Some("tts.piper"));
        assert_eq!(engine(Some("tts.cloud"), ents.iter()), Some("tts.cloud"));
        assert_eq!(engine(None, [e("light.a")].iter()), None);
    }

    #[test]
    fn speech_names_the_entity_in_the_device_language() {
        let a = Alert {
            key: "k".into(),
            severity: AlertSeverity::Warning,
            rule: AlertRule::Open,
            entity: e("binary_sensor.bath_window"),
            object: None,
            server: None,
            since_ms: 0,
            value: None,
        };
        let st = EntityState {
            state: "on".into(),
            attributes: vec![(
                "friendly_name".into(),
                floorlight_protocol::AttrValue::Str("Badfenster".into()),
            )],
            last_changed: 0.0,
            last_updated: 0.0,
        };
        let de = speech(&a, Some(&st), &I18n::new("de"), 10 * 60_000);
        assert!(de.contains("Badfenster") && de.contains("10"), "{de}");
        let en = speech(&a, None, &I18n::new("en"), 60_000);
        assert!(en.contains("binary_sensor.bath_window"), "{en}");
    }
}
