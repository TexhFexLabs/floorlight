//! Device profiles (phase 10, ADR 0054): every screen is a device whose settings resolve
//! in three layers, **device override → admin default → built-in**. Values travel as
//! strings keyed by [`FieldKey`]; each client parses them with its existing per-field
//! parsers, so a value it cannot read simply falls through to the next layer.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::msg::{DeviceId, Role};

/// One synced device setting (design §4.2). The variant order is the wire order: append
/// only, never reorder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FieldKey {
    ThemeMode,
    ThemeDark,
    ThemeLight,
    Language,
    Motion,
    MarkerDensity,
    RoomLabelDist,
    Heatmap,
    Roof,
    KioskIdleHome,
    KioskDim,
    KioskDimLevel,
    KioskNight,
    MediaShow,
    MediaPin,
    MediaExtra,
    Quick,
    Osk,
    Name,
    Quality,
    UiScale,
    AlertShow,
    AnnounceMode,
    AnnounceSpeaker,
    AnnounceMin,
    AnnounceQuiet,
    DefaultView,
    LocationRoom,
    HiddenFloors,
    HiddenRooms,
    /// The kiosk screensaver orbit's idle time (1.3); appended, protocol 6.
    KioskOrbit,
}

impl FieldKey {
    /// Every key, in wire order.
    pub const ALL: [Self; 31] = [
        Self::ThemeMode,
        Self::ThemeDark,
        Self::ThemeLight,
        Self::Language,
        Self::Motion,
        Self::MarkerDensity,
        Self::RoomLabelDist,
        Self::Heatmap,
        Self::Roof,
        Self::KioskIdleHome,
        Self::KioskDim,
        Self::KioskDimLevel,
        Self::KioskNight,
        Self::MediaShow,
        Self::MediaPin,
        Self::MediaExtra,
        Self::Quick,
        Self::Osk,
        Self::Name,
        Self::Quality,
        Self::UiScale,
        Self::AlertShow,
        Self::AnnounceMode,
        Self::AnnounceSpeaker,
        Self::AnnounceMin,
        Self::AnnounceQuiet,
        Self::DefaultView,
        Self::LocationRoom,
        Self::HiddenFloors,
        Self::HiddenRooms,
        Self::KioskOrbit,
    ];

    /// Stable snake_case name, used as the TOML key in the hub's stores.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ThemeMode => "theme_mode",
            Self::ThemeDark => "theme_dark",
            Self::ThemeLight => "theme_light",
            Self::Language => "language",
            Self::Motion => "motion",
            Self::MarkerDensity => "marker_density",
            Self::RoomLabelDist => "room_label_dist",
            Self::Heatmap => "heatmap",
            Self::Roof => "roof",
            Self::KioskIdleHome => "kiosk_idle_home",
            Self::KioskDim => "kiosk_dim",
            Self::KioskDimLevel => "kiosk_dim_level",
            Self::KioskNight => "kiosk_night",
            Self::MediaShow => "media_show",
            Self::MediaPin => "media_pin",
            Self::MediaExtra => "media_extra",
            Self::Quick => "quick",
            Self::Osk => "osk",
            Self::Name => "name",
            Self::Quality => "quality",
            Self::UiScale => "ui_scale",
            Self::AlertShow => "alert_show",
            Self::AnnounceMode => "announce_mode",
            Self::AnnounceSpeaker => "announce_speaker",
            Self::AnnounceMin => "announce_min",
            Self::AnnounceQuiet => "announce_quiet",
            Self::DefaultView => "default_view",
            Self::LocationRoom => "location_room",
            Self::HiddenFloors => "hidden_floors",
            Self::HiddenRooms => "hidden_rooms",
            Self::KioskOrbit => "kiosk_orbit",
        }
    }

    /// The key named `s` (exact match of [`Self::as_str`]).
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// `false` for the hardware- or identity-bound keys that never take an admin default.
    pub const fn defaultable(self) -> bool {
        !matches!(self, Self::Name | Self::Quality)
    }

    /// `true` for keys that point into one house and are stored per house file stem.
    pub const fn per_house(self) -> bool {
        matches!(
            self,
            Self::DefaultView | Self::LocationRoom | Self::HiddenFloors | Self::HiddenRooms
        )
    }
}

/// Field values as strings, ordered so the encoding is stable.
pub type Values = BTreeMap<FieldKey, Box<str>>;

/// One layer of settings: global values, per-house values (keyed by house file stem) and
/// the admin locks (only meaningful on a device's own layer).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub values: Values,
    pub houses: BTreeMap<Box<str>, Values>,
    pub locks: BTreeSet<FieldKey>,
}

impl Profile {
    /// The value of `key` in this layer, looking in `houses[house]` for per-house keys.
    pub fn value(&self, key: FieldKey, house: Option<&str>) -> Option<&str> {
        if key.per_house() {
            self.houses.get(house?)?.get(&key).map(AsRef::as_ref)
        } else {
            self.values.get(&key).map(AsRef::as_ref)
        }
    }

    /// `true` when the layer holds no value at all (locks are not values).
    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.houses.values().all(BTreeMap::is_empty)
    }
}

/// What a device sees of its profile: its own overrides, the admin defaults and the
/// revision its own layer was last written at.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileView {
    pub own: Profile,
    /// The admin defaults; `locks` is always empty here.
    pub defaults: Profile,
    pub rev: u64,
    /// The file stem of the house the hub serves: per-house values are read from
    /// `houses[house]`.
    pub house: Box<str>,
}

impl ProfileView {
    /// Like [`ProfileView::get`] for the served house.
    pub fn current(&self, key: FieldKey) -> (Option<&str>, Source) {
        self.get(key, Some(&self.house))
    }
}

/// Which layer answered a lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Own,
    Default,
    Builtin,
}

impl ProfileView {
    /// Resolves `key`: own override, else admin default (only for defaultable keys), else
    /// `(None, Builtin)` and the caller uses its built-in value.
    pub fn get(&self, key: FieldKey, house: Option<&str>) -> (Option<&str>, Source) {
        if let Some(v) = self.own.value(key, house) {
            return (Some(v), Source::Own);
        }
        if key.defaultable()
            && let Some(v) = self.defaults.value(key, house)
        {
            return (Some(v), Source::Default);
        }
        (None, Source::Builtin)
    }

    /// `true` when an admin locked `key` on this device.
    pub fn is_locked(&self, key: FieldKey) -> bool {
        self.own.locks.contains(&key)
    }
}

/// Which device a profile belongs to (design §4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DeviceKey {
    /// A native client or paired browser, by its pairing token's device id.
    Paired(DeviceId),
    /// The hub's own display (hub+app) and the standalone app.
    Local,
    /// A browser in the Home Assistant panel: the 128-bit id it keeps in `localStorage`.
    Browser([u8; 16]),
}

/// What kind of screen a device is, for the Devices tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceKind {
    App,
    Browser,
    HubDisplay,
}

/// One row of the Devices tab (`ServerMsg::Profiles`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub key: DeviceKey,
    pub name: Box<str>,
    pub kind: DeviceKind,
    pub role: Role,
    pub online: bool,
    /// Unix milliseconds; 0 = never.
    pub last_seen_ms: u64,
    /// The HA user who first opened an HA panel browser.
    pub first_user: Option<Box<str>>,
}

/// An admin action on a device (`ClientMsg::DeviceAction`, design §4.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceActionKind {
    /// The device reloads house, settings and theme.
    Reload,
    /// The device shows its name full-screen for 5 s.
    Identify,
    /// Clears every override (not the name, not the locks).
    Reset,
    /// Copies another device's overrides (not its name, location room or locks).
    CopyFrom(DeviceKey),
    /// Forgets the device (a paired device is also revoked).
    Remove,
    Rename(Box<str>),
}

/// What the hub tells a device to do (`ServerMsg::DeviceDo`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceDoKind {
    Reload,
    Identify,
}

/// Removes every entry of `values` that equals the built-in value for its key (design
/// §4.6: a 1.1 device uploads only what it actually changed).
pub fn strip_builtin(values: &mut Values, builtin: &Values) {
    values.retain(|k, v| builtin.get(k) != Some(v));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vals(pairs: &[(FieldKey, &str)]) -> Values {
        pairs.iter().map(|&(k, v)| (k, v.into())).collect()
    }

    #[test]
    fn own_beats_default_beats_builtin() {
        let view = ProfileView {
            own: Profile {
                values: vals(&[(FieldKey::ThemeDark, "Neon")]),
                ..Profile::default()
            },
            defaults: Profile {
                values: vals(&[(FieldKey::ThemeDark, "Ember"), (FieldKey::Language, "de")]),
                ..Profile::default()
            },
            rev: 3,
            house: "home".into(),
        };
        assert_eq!(
            view.get(FieldKey::ThemeDark, None),
            (Some("Neon"), Source::Own)
        );
        assert_eq!(
            view.get(FieldKey::Language, None),
            (Some("de"), Source::Default)
        );
        assert_eq!(view.get(FieldKey::Motion, None), (None, Source::Builtin));
    }

    #[test]
    fn per_house_values_do_not_leak_between_houses() {
        let mut own = Profile::default();
        own.houses
            .insert("home".into(), vals(&[(FieldKey::LocationRoom, "kitchen")]));
        let view = ProfileView {
            own,
            ..ProfileView::default()
        };
        assert_eq!(
            view.get(FieldKey::LocationRoom, Some("home")),
            (Some("kitchen"), Source::Own)
        );
        assert_eq!(
            view.get(FieldKey::LocationRoom, Some("cabin")),
            (None, Source::Builtin)
        );
        assert_eq!(
            view.get(FieldKey::LocationRoom, None),
            (None, Source::Builtin)
        );
    }

    #[test]
    fn per_house_key_ignores_global_values() {
        let view = ProfileView {
            own: Profile {
                values: vals(&[(FieldKey::LocationRoom, "kitchen")]),
                ..Profile::default()
            },
            ..ProfileView::default()
        };
        assert_eq!(
            view.get(FieldKey::LocationRoom, Some("home")),
            (None, Source::Builtin)
        );
    }

    #[test]
    fn name_and_quality_are_never_defaulted() {
        let view = ProfileView {
            defaults: Profile {
                values: vals(&[(FieldKey::Quality, "ultra"), (FieldKey::Name, "Wall")]),
                ..Profile::default()
            },
            ..ProfileView::default()
        };
        assert_eq!(view.get(FieldKey::Quality, None), (None, Source::Builtin));
        assert_eq!(view.get(FieldKey::Name, None), (None, Source::Builtin));
    }

    #[test]
    fn field_key_round_trips() {
        for k in FieldKey::ALL {
            assert_eq!(FieldKey::parse(k.as_str()), Some(k), "{k:?}");
        }
        assert_eq!(FieldKey::parse("Theme_Mode"), None);
        let names: BTreeSet<_> = FieldKey::ALL.iter().map(|k| k.as_str()).collect();
        assert_eq!(names.len(), FieldKey::ALL.len(), "names are unique");
    }

    #[test]
    fn all_lists_every_variant_in_wire_order() {
        for (i, k) in FieldKey::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i, "{k:?}");
        }
    }

    #[test]
    fn strip_builtin_removes_equal_values_only() {
        let builtin = vals(&[(FieldKey::Language, "en"), (FieldKey::Motion, "full")]);
        let mut v = vals(&[
            (FieldKey::Language, "en"),
            (FieldKey::Motion, "reduced"),
            (FieldKey::Heatmap, "on"),
        ]);
        strip_builtin(&mut v, &builtin);
        assert_eq!(
            v,
            vals(&[(FieldKey::Motion, "reduced"), (FieldKey::Heatmap, "on")])
        );
    }

    #[test]
    fn locks_report_through_the_view() {
        let mut view = ProfileView::default();
        view.own.locks.insert(FieldKey::ThemeDark);
        assert!(view.is_locked(FieldKey::ThemeDark));
        assert!(!view.is_locked(FieldKey::ThemeLight));
        assert!(view.own.is_empty(), "locks are not values");
    }

    #[test]
    fn postcard_round_trip() {
        let mut own = Profile {
            values: vals(&[(FieldKey::ThemeMode, "dark"), (FieldKey::UiScale, "1.10")]),
            ..Profile::default()
        };
        own.houses.insert(
            "home".into(),
            vals(&[(FieldKey::HiddenRooms, "attic,cellar")]),
        );
        own.locks.insert(FieldKey::ThemeMode);
        let view = ProfileView {
            own,
            defaults: Profile {
                values: vals(&[(FieldKey::Language, "de")]),
                ..Profile::default()
            },
            rev: 42,
            house: "home".into(),
        };
        let bytes = postcard::to_allocvec(&view).expect("encode");
        let back: ProfileView = postcard::from_bytes(&bytes).expect("decode");
        assert_eq!(back, view);
    }
}
