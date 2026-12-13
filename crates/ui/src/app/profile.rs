//! Device profiles on the client (phase 10, ADR 0054): the hub's three layers become this
//! device's [`DeviceSettings`], and an edited [`DeviceSettings`] becomes the device's own
//! layer again.
//!
//! Every synced setting travels as text keyed by [`FieldKey`]; the existing per-field
//! parsers read it, and a value one layer cannot parse falls through to the next layer
//! (review focus 3). Bootstrap settings (startup role, hub address, keyring) and the
//! `profile_synced` mark stay local.

use std::collections::{BTreeMap, BTreeSet};

use floorlight_protocol::{FieldKey, Profile, ProfileView, Values};

use super::host::ROOM_LABEL_DIST_RANGE_M;
use super::settings::{DeviceSettings, OskMode, format_night, media_ref, parse_night};

/// The profile fields this version keeps in [`DeviceSettings`]. Others (fields of later
/// to-dos and newer versions) are left untouched when this device writes its layer.
pub const MANAGED: [FieldKey; 31] = [
    FieldKey::ThemeMode,
    FieldKey::ThemeDark,
    FieldKey::ThemeLight,
    FieldKey::Language,
    FieldKey::Motion,
    FieldKey::MarkerDensity,
    FieldKey::RoomLabelDist,
    FieldKey::Heatmap,
    FieldKey::Roof,
    FieldKey::KioskIdleHome,
    FieldKey::KioskDim,
    FieldKey::KioskDimLevel,
    FieldKey::KioskNight,
    FieldKey::MediaShow,
    FieldKey::MediaPin,
    FieldKey::MediaExtra,
    FieldKey::Quick,
    FieldKey::Osk,
    FieldKey::Name,
    FieldKey::Quality,
    FieldKey::DefaultView,
    FieldKey::LocationRoom,
    FieldKey::UiScale,
    FieldKey::HiddenFloors,
    FieldKey::HiddenRooms,
    FieldKey::AlertShow,
    FieldKey::AnnounceMode,
    FieldKey::AnnounceSpeaker,
    FieldKey::AnnounceMin,
    FieldKey::AnnounceQuiet,
    FieldKey::KioskOrbit,
];

/// Sets the field `key` of `s` from its text. `false` (and `s` unchanged) when the text
/// does not parse or the key is not one of [`MANAGED`]'s settings.
pub fn apply_value(s: &mut DeviceSettings, key: FieldKey, v: &str) -> bool {
    let v = v.trim();
    let opt = |v: &str| (!v.is_empty()).then(|| v.to_owned());
    match key {
        // the name is checked against the hub's palettes when one is picked (the device
        // falls back to the default then, review focus 3)
        FieldKey::ThemeMode => match super::theme::ThemeChoice::parse_mode(v) {
            Ok(m) => s.theme.mode = m,
            Err(_) => return false,
        },
        FieldKey::ThemeDark => s.theme.dark = opt(v),
        FieldKey::ThemeLight => s.theme.light = opt(v),
        FieldKey::Language => {
            if v.is_empty() {
                s.language = None;
            } else if crate::i18n::LANGUAGES.contains(&v) {
                s.language = Some(v.into());
            } else {
                return false;
            }
        }
        FieldKey::Motion => match crate::ds::MotionMode::parse(v) {
            Some(m) => s.prefs.motion = m,
            None => return false,
        },
        FieldKey::MarkerDensity => match crate::overlay::MarkerDensity::parse(v) {
            Some(d) => s.prefs.marker_density = d,
            None => return false,
        },
        FieldKey::RoomLabelDist => match v.parse::<f32>() {
            Ok(d) if d.is_finite() => {
                let (lo, hi) = ROOM_LABEL_DIST_RANGE_M;
                s.prefs.room_label_dist_m = d.clamp(lo, hi);
            }
            _ => return false,
        },
        // a built-in value or an extra source (`power`, `sensor:<key>`; owner E1)
        FieldKey::Heatmap => {
            if !s.prefs.set_heatmap(v) {
                return false;
            }
        }
        FieldKey::Roof => match v.parse() {
            Ok(b) => s.prefs.roof = b,
            Err(_) => return false,
        },
        FieldKey::KioskIdleHome => match v.parse() {
            Ok(n) => s.kiosk.idle_home_s = n,
            Err(_) => return false,
        },
        FieldKey::KioskDim => match v.parse() {
            Ok(n) => s.kiosk.dim_s = n,
            Err(_) => return false,
        },
        FieldKey::KioskDimLevel => match v.parse::<f32>() {
            Ok(l) if (0.05..=1.0).contains(&l) => s.kiosk.dim_level = l,
            _ => return false,
        },
        FieldKey::KioskOrbit => match parse_orbit(v) {
            Some(o) => s.kiosk.orbit_s = o,
            None => return false,
        },
        FieldKey::KioskNight => match parse_night(v) {
            Ok(n) => s.kiosk.night = n,
            Err(_) => return false,
        },
        FieldKey::MediaShow => match v.parse() {
            Ok(b) => s.media.show = b,
            Err(_) => return false,
        },
        FieldKey::MediaPin => s.media.pin = opt(v).map(|p| media_ref(&p)),
        FieldKey::MediaExtra => {
            s.media.extra = v
                .split(',')
                .filter(|e| !e.trim().is_empty())
                .map(media_ref)
                .collect();
        }
        FieldKey::Quick => s.quick = crate::quick_bar::QuickChoice::parse(v),
        FieldKey::Osk => match OskMode::parse(v) {
            Some(o) => s.osk = o,
            None => return false,
        },
        FieldKey::Name => s.device_name = opt(v),
        FieldKey::Quality => match floorlight_render::Quality::parse(v) {
            Some(q) => s.prefs.quality = q,
            None => return false,
        },
        FieldKey::DefaultView => s.default_view = opt(v),
        FieldKey::LocationRoom => s.location_room = opt(v),
        FieldKey::HiddenFloors => s.hidden_floors = crate::hidden::parse_ids(v),
        FieldKey::AlertShow => match crate::alerts_ui::AlertShow::parse(v) {
            Some(a) => s.alert_show = a,
            None => return false,
        },
        FieldKey::HiddenRooms => s.hidden_rooms = crate::hidden::parse_ids(v),
        FieldKey::AnnounceMode
        | FieldKey::AnnounceSpeaker
        | FieldKey::AnnounceMin
        | FieldKey::AnnounceQuiet => return s.announce.set(key, v),
        FieldKey::UiScale => match super::settings::UiScale::parse(v) {
            Some(u) => s.ui_scale = u,
            None => return false,
        },
    }
    true
}

/// The text of the field `key` of `s` (`""` for an unset optional value); `None` for keys
/// this version does not keep in [`DeviceSettings`].
pub fn value_of(s: &DeviceSettings, key: FieldKey) -> Option<String> {
    Some(match key {
        FieldKey::ThemeMode => s.theme.mode.map_or("", |m| m.as_str()).into(),
        FieldKey::ThemeDark => s.theme.dark.clone().unwrap_or_default(),
        FieldKey::ThemeLight => s.theme.light.clone().unwrap_or_default(),
        FieldKey::Language => s.language.clone().unwrap_or_default(),
        FieldKey::Motion => s.prefs.motion.as_str().into(),
        FieldKey::MarkerDensity => s.prefs.marker_density.as_str().into(),
        FieldKey::RoomLabelDist => s.prefs.room_label_dist_m.to_string(),
        FieldKey::Heatmap => s.prefs.heatmap_value().into_owned(),
        FieldKey::Roof => s.prefs.roof.to_string(),
        FieldKey::KioskIdleHome => s.kiosk.idle_home_s.to_string(),
        FieldKey::KioskDim => s.kiosk.dim_s.to_string(),
        FieldKey::KioskDimLevel => s.kiosk.dim_level.to_string(),
        FieldKey::KioskNight => format_night(s.kiosk.night),
        FieldKey::KioskOrbit => s.kiosk.orbit_s.map_or("off".into(), |o| o.to_string()),
        FieldKey::MediaShow => s.media.show.to_string(),
        FieldKey::MediaPin => s
            .media
            .pin
            .as_ref()
            .map(|p| p.id.as_str().to_owned())
            .unwrap_or_default(),
        FieldKey::MediaExtra => {
            let ids: Vec<&str> = s.media.extra.iter().map(|e| e.id.as_str()).collect();
            ids.join(",")
        }
        FieldKey::Quick => s.quick.to_text(),
        FieldKey::Osk => s.osk.as_str().into(),
        FieldKey::Name => s.device_name.clone().unwrap_or_default(),
        FieldKey::Quality => s.prefs.quality.as_str().into(),
        FieldKey::DefaultView => s.default_view.clone().unwrap_or_default(),
        FieldKey::LocationRoom => s.location_room.clone().unwrap_or_default(),
        FieldKey::UiScale => s.ui_scale.pct().to_string(),
        FieldKey::HiddenFloors => crate::hidden::ids_text(&s.hidden_floors),
        FieldKey::AlertShow => s.alert_show.as_str().into(),
        FieldKey::HiddenRooms => crate::hidden::ids_text(&s.hidden_rooms),
        FieldKey::AnnounceMode
        | FieldKey::AnnounceSpeaker
        | FieldKey::AnnounceMin
        | FieldKey::AnnounceQuiet => return s.announce.text(key),
    })
}

/// This device's settings from its profile: each synced field from the own layer, else
/// the admin default, else the built-in value; a value that does not parse falls through
/// to the next layer. Startup role, hub address, keyring and the sync mark come from
/// `local`.
pub fn resolve(local: &DeviceSettings, view: &ProfileView) -> DeviceSettings {
    let mut out = DeviceSettings {
        startup_role: local.startup_role,
        startup_hub: local.startup_hub.clone(),
        keyring: local.keyring,
        profile_synced: local.profile_synced,
        ..DeviceSettings::default()
    };
    let house = Some(&*view.house);
    for key in MANAGED {
        let own = view.own.value(key, house);
        let default = key
            .defaultable()
            .then(|| view.defaults.value(key, house))
            .flatten();
        for v in [own, default].into_iter().flatten() {
            if apply_value(&mut out, key, v) {
                break;
            }
        }
    }
    out
}

/// The value `key` inherits when the device has no override: the admin default if it
/// parses, else the built-in value.
fn inherited(view: &ProfileView, key: FieldKey) -> Option<String> {
    let builtin = DeviceSettings::default();
    if key.defaultable()
        && let Some(v) = view.defaults.value(key, Some(&view.house))
    {
        let mut probe = builtin.clone();
        if apply_value(&mut probe, key, v) {
            return value_of(&probe, key);
        }
    }
    value_of(&builtin, key)
}

/// The own layer to send after `s` was edited: the current own layer with every managed
/// field set to `s`'s value, or removed where it equals what the field inherits (so a
/// later admin default reaches it). Keys this version does not manage stay as they are.
pub fn own_layer(view: &ProfileView, s: &DeviceSettings) -> Profile {
    let mut own = view.own.clone();
    let house: Box<str> = view.house.clone();
    for key in MANAGED {
        let Some(v) = value_of(s, key) else { continue };
        let keep = Some(&v) != inherited(view, key).as_ref();
        let target = if key.per_house() {
            own.houses.entry(house.clone()).or_default()
        } else {
            &mut own.values
        };
        if keep {
            target.insert(key, v.into());
        } else {
            target.remove(&key);
        }
    }
    own.houses.retain(|_, v| !v.is_empty());
    own.locks.clear();
    own
}

/// What the device form changed (P10.5.2): per field its new own value, or `None` when it
/// follows the default again. Fields the form did not touch are absent.
pub type FieldEdits = BTreeMap<FieldKey, Option<Box<str>>>;

/// The managed fields with an own value in the current house; every other field follows
/// the admin default or the built-in value.
pub fn own_keys(view: &ProfileView) -> BTreeSet<FieldKey> {
    MANAGED
        .into_iter()
        .filter(|&k| view.own.value(k, Some(&view.house)).is_some())
        .collect()
}

/// The fields that follow the default (the device form's "Default (…)" state): every
/// defaultable managed field without an own value.
pub fn inheriting(view: &ProfileView) -> BTreeSet<FieldKey> {
    let own = own_keys(view);
    MANAGED
        .into_iter()
        .filter(|k| k.defaultable() && !own.contains(k))
        .collect()
}

/// The text field `key` shows while it follows the default (the admin default if it
/// parses, else the built-in value); `None` for keys not kept in [`DeviceSettings`].
pub fn inherited_value(view: Option<&ProfileView>, key: FieldKey) -> Option<String> {
    match view {
        Some(v) => inherited(v, key),
        None => value_of(&DeviceSettings::default(), key),
    }
}

/// Sets field `key` of `s` to what it inherits (choosing "Default" in the form).
pub fn set_inherited(s: &mut DeviceSettings, view: &ProfileView, key: FieldKey) {
    if let Some(v) = inherited(view, key) {
        apply_value(s, key, &v);
    }
}

/// The edits between the form as opened and as saved: a field is sent when its value or
/// its "follows the default" state changed.
pub fn field_edits(
    before: &DeviceSettings,
    before_inherit: &BTreeSet<FieldKey>,
    after: &DeviceSettings,
    after_inherit: &BTreeSet<FieldKey>,
) -> FieldEdits {
    let mut edits = FieldEdits::new();
    for key in MANAGED {
        let (old, new) = (value_of(before, key), value_of(after, key));
        let inherits = after_inherit.contains(&key) && key.defaultable();
        if old == new && before_inherit.contains(&key) == inherits {
            continue;
        }
        let Some(new) = new else { continue };
        edits.insert(key, (!inherits).then(|| new.into()));
    }
    edits
}

/// The managed fields `after` changes against `before`, each as an own value. For a save
/// without a known profile (the hub was away): sent as edits at the reconnect, so only
/// these fields override the profile the hub has then (Q-UI-1).
pub fn changed_fields(before: &DeviceSettings, after: &DeviceSettings) -> FieldEdits {
    MANAGED
        .into_iter()
        .filter_map(|key| {
            let new = value_of(after, key)?;
            (value_of(before, key).as_ref() != Some(&new)).then(|| (key, Some(new.into())))
        })
        .collect()
}

/// The own layer to send for `edits` on top of the latest profile; locks are the hub's.
pub fn apply_edits(view: &ProfileView, edits: &FieldEdits) -> Profile {
    let mut own = view.own.clone();
    for (&key, value) in edits {
        let target = if key.per_house() {
            own.houses.entry(view.house.clone()).or_default()
        } else {
            &mut own.values
        };
        match value {
            Some(v) => {
                target.insert(key, v.clone());
            }
            None => {
                target.remove(&key);
            }
        }
    }
    own.houses.retain(|_, v| !v.is_empty());
    own.locks.clear();
    own
}

/// The first upload of a device that ran 1.1 (design §4.6): only the values that differ
/// from the built-in ones; the theme is never among them.
pub fn first_upload(local: &DeviceSettings, house: &str) -> Profile {
    let builtin = DeviceSettings::default();
    let mut values = Values::new();
    let mut house_values = Values::new();
    // in 1.1 the theme was hub-wide: it becomes the admin default only (design §4.6)
    let theme = [
        FieldKey::ThemeMode,
        FieldKey::ThemeDark,
        FieldKey::ThemeLight,
    ];
    for key in MANAGED.into_iter().filter(|k| !theme.contains(k)) {
        let (Some(v), b) = (value_of(local, key), value_of(&builtin, key)) else {
            continue;
        };
        if Some(&v) == b.as_ref() {
            continue;
        }
        if key.per_house() {
            house_values.insert(key, v.into());
        } else {
            values.insert(key, v.into());
        }
    }
    let mut p = Profile {
        values,
        ..Profile::default()
    };
    if !house_values.is_empty() {
        p.houses.insert(house.into(), house_values);
    }
    p
}

/// A `kiosk_orbit` value: `off` (or empty) or seconds in the valid range; `None` when it
/// cannot be read.
fn parse_orbit(v: &str) -> Option<Option<u32>> {
    match v.trim() {
        "" | "off" => Some(None),
        n => n
            .parse()
            .ok()
            .filter(|s| crate::features::screensaver::valid_orbit_s(*s))
            .map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(pairs: &[(FieldKey, &str)]) -> Profile {
        Profile {
            values: pairs.iter().map(|&(k, v)| (k, v.into())).collect(),
            ..Profile::default()
        }
    }

    fn view(own: Profile, defaults: Profile) -> ProfileView {
        ProfileView {
            own,
            defaults,
            rev: 1,
            house: "home".into(),
        }
    }

    #[test]
    fn resolve_uses_own_then_default_then_builtin() {
        let v = view(
            layer(&[(FieldKey::Language, "de")]),
            layer(&[(FieldKey::Language, "en"), (FieldKey::Motion, "expressive")]),
        );
        let s = resolve(&DeviceSettings::default(), &v);
        assert_eq!(s.language.as_deref(), Some("de"), "own");
        assert_eq!(s.prefs.motion, crate::ds::MotionMode::Expressive, "default");
        assert_eq!(s.kiosk, DeviceSettings::default().kiosk, "built-in");
    }

    #[test]
    fn resolve_keeps_bootstrap_fields_local() {
        let local = DeviceSettings {
            startup_role: Some(super::super::settings::ProcessRole::Client),
            startup_hub: Some("hub:7420".into()),
            keyring: true,
            language: Some("de".into()),
            ..DeviceSettings::default()
        };
        let s = resolve(&local, &view(Profile::default(), Profile::default()));
        assert_eq!(s.startup_hub.as_deref(), Some("hub:7420"));
        assert!(s.keyring);
        assert_eq!(s.language, None, "synced fields come from the profile");
    }

    /// Review focus 3: a value one layer cannot read falls through.
    #[test]
    fn bad_value_falls_back_to_next_layer() {
        let v = view(
            layer(&[(FieldKey::Motion, "wobbly"), (FieldKey::Quality, "extreme")]),
            layer(&[(FieldKey::Motion, "reduced")]),
        );
        let s = resolve(&DeviceSettings::default(), &v);
        assert_eq!(s.prefs.motion, crate::ds::MotionMode::Reduced);
        assert_eq!(s.prefs.quality, floorlight_render::Quality::Auto);
    }

    /// Owner E1: the synced `heatmap` field carries an extra source in the same value.
    #[test]
    fn the_heatmap_field_carries_an_extra_source() {
        use crate::features::heat_sources::HeatSource;
        let mut s = DeviceSettings::default();
        assert!(apply_value(&mut s, FieldKey::Heatmap, "sensor:illuminance"));
        assert_eq!(
            s.prefs.heat_extra,
            Some(HeatSource::Sensor("illuminance".into()))
        );
        assert_eq!(
            value_of(&s, FieldKey::Heatmap).as_deref(),
            Some("sensor:illuminance")
        );
        assert!(apply_value(&mut s, FieldKey::Heatmap, "co2"));
        assert_eq!(s.prefs.heat_extra, None);
        assert!(!apply_value(&mut s, FieldKey::Heatmap, "sensor:"));
        assert_eq!(value_of(&s, FieldKey::Heatmap).as_deref(), Some("co2"));
    }

    #[test]
    fn to_values_resolve_round_trip() {
        let mut s = DeviceSettings {
            language: Some("de".into()),
            osk: OskMode::Never,
            device_name: Some("Hall".into()),
            default_view: Some("Kitchen".into()),
            location_room: Some("hall".into()),
            hidden_rooms: vec!["attic".into(), "cellar".into()],
            quick: crate::quick_bar::QuickChoice::Hidden,
            ..DeviceSettings::default()
        };
        s.prefs.heatmap = Some(floorlight_render::heat::HeatValue::Co2);
        s.prefs.room_label_dist_m = 8.5;
        s.kiosk.night = Some((1320, 360));
        s.kiosk.dim_level = 0.35;
        s.media.extra = vec![media_ref("media_player.phone")];
        s.theme = crate::app::theme::ThemeChoice {
            mode: Some(floorlight_protocol::theme::ThemeMode::Dark),
            dark: Some("Neon".into()),
            light: None,
        };
        let empty = view(Profile::default(), Profile::default());
        let own = own_layer(&empty, &s);
        assert_eq!(
            own.value(FieldKey::DefaultView, Some("home")),
            Some("Kitchen")
        );
        assert!(
            !own.values.contains_key(&FieldKey::DefaultView),
            "per house"
        );
        assert_eq!(
            own.value(FieldKey::LocationRoom, Some("home")),
            Some("hall")
        );
        assert_eq!(own.value(FieldKey::LocationRoom, Some("cabin")), None);
        let back = resolve(&DeviceSettings::default(), &view(own, Profile::default()));
        assert_eq!(back, s);
    }

    #[test]
    fn own_layer_drops_values_equal_to_what_is_inherited() {
        let v = view(
            layer(&[
                (FieldKey::Language, "de"),
                (FieldKey::AnnounceMode, "announce"),
            ]),
            layer(&[(FieldKey::Motion, "reduced")]),
        );
        let mut s = resolve(&DeviceSettings::default(), &v);
        s.language = None;
        let own = own_layer(&v, &s);
        assert!(
            !own.values.contains_key(&FieldKey::Language),
            "back to the default"
        );
        assert!(
            !own.values.contains_key(&FieldKey::Motion),
            "equals the admin default"
        );
        assert_eq!(
            own.values.get(&FieldKey::AnnounceMode).map(AsRef::as_ref),
            Some("announce"),
            "an own value that differs stays"
        );
        // a device that wants the built-in value while the admin set another keeps it
        s.prefs.motion = crate::ds::MotionMode::Subtle;
        let own = own_layer(&v, &s);
        assert_eq!(
            own.values.get(&FieldKey::Motion).map(AsRef::as_ref),
            Some("subtle")
        );
    }

    #[test]
    fn first_upload_holds_only_non_builtin_values() {
        let s = DeviceSettings {
            language: Some("de".into()),
            default_view: Some("Kitchen".into()),
            theme: crate::app::theme::ThemeChoice {
                mode: Some(floorlight_protocol::theme::ThemeMode::Light),
                dark: Some("Ember".into()),
                light: None,
            },
            ..DeviceSettings::default()
        };
        let p = first_upload(&s, "home");
        assert_eq!(
            p.values.keys().copied().collect::<Vec<_>>(),
            [FieldKey::Language]
        );
        assert_eq!(
            p.value(FieldKey::DefaultView, Some("home")),
            Some("Kitchen")
        );
        assert!(first_upload(&DeviceSettings::default(), "home").is_empty());
    }

    #[test]
    fn every_managed_key_round_trips_its_default() {
        let d = DeviceSettings::default();
        for key in MANAGED {
            let Some(v) = value_of(&d, key) else { continue };
            let mut s = DeviceSettings::default();
            assert!(apply_value(&mut s, key, &v), "{key:?} = {v:?}");
            assert_eq!(s, d, "{key:?}");
        }
    }

    /// P10.5.2: fields without an own value follow the default; the others do not.
    #[test]
    fn own_keys_are_the_managed_fields_with_an_own_value() {
        let mut own = layer(&[(FieldKey::Language, "de")]);
        own.houses
            .entry("home".into())
            .or_default()
            .insert(FieldKey::DefaultView, "Kitchen".into());
        own.houses
            .entry("cabin".into())
            .or_default()
            .insert(FieldKey::LocationRoom, "x".into());
        let keys = own_keys(&view(own, Profile::default()));
        assert_eq!(
            keys,
            BTreeSet::from([FieldKey::Language, FieldKey::DefaultView])
        );
    }

    /// P10.5.2: choosing "Default" removes the override; an explicit value equal to the
    /// default stays an override; untouched fields are not sent at all.
    #[test]
    fn choosing_default_removes_override() {
        let v = view(
            layer(&[(FieldKey::Language, "de"), (FieldKey::Osk, "never")]),
            layer(&[(FieldKey::Motion, "reduced")]),
        );
        let before = resolve(&DeviceSettings::default(), &v);
        let before_inherit = inheriting(&v);
        assert!(before_inherit.contains(&FieldKey::Motion));
        assert!(!before_inherit.contains(&FieldKey::Language));
        let mut after = before.clone();
        let mut after_inherit = before_inherit.clone();
        // Language back to the default
        after_inherit.insert(FieldKey::Language);
        set_inherited(&mut after, &v, FieldKey::Language);
        assert_eq!(after.language, None, "the built-in: follow the system");
        // Motion explicitly set to its default value
        after_inherit.remove(&FieldKey::Motion);
        let edits = field_edits(&before, &before_inherit, &after, &after_inherit);
        assert_eq!(
            edits,
            FieldEdits::from([
                (FieldKey::Language, None),
                (FieldKey::Motion, Some("reduced".into())),
            ])
        );
        let own = apply_edits(&v, &edits);
        assert_eq!(own.value(FieldKey::Language, None), None);
        assert_eq!(own.value(FieldKey::Motion, None), Some("reduced"));
        assert_eq!(own.value(FieldKey::Osk, None), Some("never"), "untouched");
    }

    /// P10.5.2: an edit made while the form was open does not overwrite a field the form
    /// did not touch (the rail's theme pick).
    #[test]
    fn edits_leave_untouched_fields_to_the_latest_profile() {
        let old = view(Profile::default(), Profile::default());
        let before = resolve(&DeviceSettings::default(), &old);
        let inherit = inheriting(&old);
        let mut after = before.clone();
        after.osk = OskMode::Always;
        // the form takes an edited field out of the "follows the default" set
        let mut after_inherit = inherit.clone();
        after_inherit.remove(&FieldKey::Osk);
        let edits = field_edits(&before, &inherit, &after, &after_inherit);
        assert_eq!(edits.len(), 1);
        // meanwhile the rail set Neon
        let newer = view(layer(&[(FieldKey::ThemeDark, "Neon")]), Profile::default());
        let own = apply_edits(&newer, &edits);
        assert_eq!(own.value(FieldKey::ThemeDark, None), Some("Neon"));
        assert_eq!(own.value(FieldKey::Osk, None), Some("always"));
    }

    #[test]
    fn kiosk_orbit_reads_off_and_bounded_seconds() {
        assert_eq!(parse_orbit("off"), Some(None));
        assert_eq!(parse_orbit(""), Some(None));
        assert_eq!(parse_orbit("90"), Some(Some(90)));
        assert_eq!(parse_orbit("5"), None, "too short: the next layer wins");
        assert_eq!(parse_orbit("soon"), None);
    }
}
