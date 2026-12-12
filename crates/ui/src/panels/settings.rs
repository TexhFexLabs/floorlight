//! The settings window (phase 6 plan, Task 6.1.1): one window with tabs for this device,
//! Home Assistant, the hub and its devices. Per-device values go through the host, hub-wide
//! ones through the admin messages. No hand-edit workflow is offered (SPEC §10.2).

use floorlight_protocol::{ConnectionState, DeviceInfo, HubSettings};

use super::devices::{DevicesAction, DevicesPanel, ShownCode};
use super::hub_settings::{HubPart, HubSettingsAction, HubSettingsPanel};
use std::collections::{BTreeMap, BTreeSet};

use floorlight_protocol::FieldKey;

use crate::I18n;
use crate::app::profile::FieldEdits;
use crate::app::settings::{
    DeviceSettings, OskMode, ProcessInfo, ProcessRole, SettingsError, format_night, parse_night,
};
use crate::overlay::MarkerDensity;

/// The widest the settings' form column gets; the floating save bar lines up with it.
/// No cap since 1.2.1 (owner): every section spans the window.
/// The settings content column's widest (design system v2 §3.3): forms read as a calm
/// column on wide screens instead of label and control a screen apart.
pub const FORM_MAX_WIDTH: f32 = 820.0;
/// The side navigation's width on wide screens.
const SIDE_NAV_W: f32 = 220.0;
/// The gap between the side navigation and the content.
const SIDE_GAP: f32 = 40.0;

/// A tab of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Device,
    HomeAssistant,
    Hub,
    /// The admin defaults for every device (P10.5.3).
    Defaults,
    Devices,
    Bundle,
    Backups,
}

impl Tab {
    /// Every tab, in the side navigation's order.
    pub const ALL: [Tab; 7] = [
        Tab::Device,
        Tab::HomeAssistant,
        Tab::Hub,
        Tab::Defaults,
        Tab::Devices,
        Tab::Backups,
        Tab::Bundle,
    ];

    /// Only admins see this tab.
    pub fn admin_only(self) -> bool {
        self != Tab::Device
    }

    /// The Fluent key of the tab's name.
    pub fn label_key(self) -> &'static str {
        self.key()
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Device => "settings-tab-device",
            Self::HomeAssistant => "settings-tab-ha",
            Self::Hub => "settings-tab-hub",
            Self::Defaults => "settings-tab-defaults",
            Self::Devices => "settings-tab-devices",
            Self::Bundle => "settings-tab-bundle",
            Self::Backups => "settings-tab-backups",
        }
    }
}

/// What the window asks the shell to do.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsAction {
    /// Validate and store these device settings, then apply them.
    SaveDevice(Box<DeviceSettings>),
    /// Send these admin defaults for every device (P10.5.3).
    SaveDefaults(floorlight_protocol::Profile),
    /// Write another device's profile (P10.5.4): its own layer if a value changed, its
    /// locks if they changed.
    SaveProfileOf {
        target: floorlight_protocol::DeviceKey,
        house: Box<str>,
        own: Option<floorlight_protocol::Profile>,
        base_rev: u64,
        locks: Option<BTreeSet<FieldKey>>,
    },
    /// An admin action on another device (P10.5.4).
    DeviceAction {
        target: floorlight_protocol::DeviceKey,
        action: floorlight_protocol::DeviceActionKind,
    },
    Hub(HubSettingsAction),
    Devices(DevicesAction),
    /// Pick a theme file and send it to the core host.
    ImportTheme,
    /// Play a test announcement on this device's speaker (P10.6.5).
    TestAnnounce,
    /// Restart with the stored startup role and hub.
    Restart,
    /// Open the dashboards and thresholds editor.
    Dashboards,
    /// Export a bundle; credentials only with the tick.
    ExportBundle {
        with_secrets: bool,
    },
    /// Pick a bundle and preview it.
    ImportBundle,
    /// Apply the previewed bundle.
    ApplyBundle {
        with_secrets: bool,
    },
    CancelBundle,
    /// Sign in to HA with username and password (P6.2.1).
    HaLogin {
        url: String,
        username: String,
        password: String,
    },
    HaLoginMfa(String),
    /// Abandon the running sign-in (phase 6 review I2).
    HaLoginCancel,
    /// Ask the core host for the backup list.
    RefreshBackups,
    /// Restore this backup (confirmed).
    RestoreBackup(String),
}

/// The hub as a client sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum HubStatus {
    /// This process is not a client of a hub.
    NotAClient,
    Reachable {
        version: Option<Box<str>>,
    },
    Unreachable(ConnectionState),
}

/// What the window shows besides its own draft.
pub struct SettingsView<'a> {
    pub info: &'a ProcessInfo,
    /// Kiosk mode: no Ultra quality (ADR 0045).
    pub kiosk: bool,
    /// The session may change hub-wide settings.
    pub admin: bool,
    /// The session may switch things (controller or admin); a viewer gets no test
    /// announcement (review I1).
    pub control: bool,
    /// Paired devices exist on this core host (hub roles and clients of a hub).
    pub hub: bool,
    pub hub_settings: Option<&'a HubSettings>,
    pub hub_status: HubStatus,
    pub themes: &'a [floorlight_protocol::theme::ThemePalette],
    pub devices: Option<&'a [DeviceInfo]>,
    pub pair_code: Option<&'a ShownCode>,
    /// The last theme import's answer (`Ok` or the error text).
    pub theme_result: Option<&'a Result<(), floorlight_protocol::Notice>>,
    pub backups: Option<&'a [floorlight_protocol::BackupEntry]>,
    pub ha_login: Option<&'a floorlight_protocol::HaLoginState>,
    /// HA refused the last MFA code and asks again.
    pub ha_login_wrong_code: bool,
    pub bundle_preview: Option<&'a floorlight_protocol::BundleDiff>,
    pub bundle_result: Option<&'a (bool, Vec<floorlight_protocol::Notice>)>,
    pub restore_error: Option<&'a floorlight_protocol::Notice>,
    /// A refused house switch (P7.6.3).
    pub house_error: Option<&'a floorlight_protocol::Notice>,
    /// The session's transport may carry credentials.
    pub secure: bool,
    /// The saved views of the house (for the default view).
    pub views: &'a [String],
    /// The rooms of the house as `(id, label)` (for the location room, P10.6.1).
    pub rooms: &'a [(String, String)],
    /// The floors of the house as `(id, name)` (hidden floors, P10.6.3).
    pub floors: &'a [(String, String)],
    /// Home Assistant's connection, version and entity count (the status card, P8.6.3).
    pub ha_connection: ConnectionState,
    pub ha_info: Option<(&'a str, u32)>,
    /// The built-in palettes, for the theme cards' previews (preview 3).
    /// This device's profile (P10.5.2): the form shows defaults and locks from it.
    pub profile: Option<&'a floorlight_protocol::ProfileView>,
    pub palettes: &'a [floorlight_protocol::theme::ThemePalette],
    pub unix_ms: u64,
    /// Every media player HA knows, with its name (the media pill's pin and extras).
    pub players: &'a [(floorlight_protocol::EntityRef, String)],
    /// Every entity a quick access chip can show, with its name (P8.11.2).
    pub quick: &'a [(floorlight_protocol::EntityRef, String)],
    /// Every TTS engine HA has, with its name (the announcements' voice, P10.5.3).
    pub tts: &'a [(floorlight_protocol::EntityRef, String)],
    /// Every device with a profile (admin, P10.5.4) and this device's key.
    pub profiles: Option<&'a [floorlight_protocol::ProfileEntry]>,
    pub me: Option<floorlight_protocol::DeviceKey>,
    /// The last profile of another device the hub sent (P10.5.4).
    pub other: Option<(
        floorlight_protocol::DeviceKey,
        &'a floorlight_protocol::ProfileView,
    )>,
    /// The last test announcement's state (1.2.1).
    pub announce_test: Option<&'a AnnounceTest>,
}

/// How the last test announcement went (1.2.1): Home Assistant's own words when it did
/// not play it, so a voice that does not speak the language shows up here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnnounceTest {
    /// Sent; the hub has not answered yet.
    Pending,
    /// Home Assistant played it.
    Played,
    /// Home Assistant (or the queue) refused it, with the message.
    Failed(Box<str>),
    /// The hub refused it: too soon after the last test, or not allowed.
    Refused,
    /// No speaker for this device, or Home Assistant has no TTS engine.
    NoSpeaker,
}

/// The window's state.
#[derive(Default)]
pub struct SettingsPanel {
    pub open: bool,
    pub tab: Tab,
    draft: Option<DeviceSettings>,
    /// The settings stored now (the draft is compared to it).
    stored: Option<DeviceSettings>,
    night_text: String,
    error: Option<SettingsError>,
    /// The startup role or hub changed: a restart applies them.
    pub restart_needed: bool,
    pub hub: HubSettingsPanel,
    pub devices: DevicesPanel,
    /// The bundle tab's ticks.
    export_secrets: bool,
    import_secrets: bool,
    /// The backup waiting for its restore confirmation.
    confirm_restore: Option<String>,
    /// The HA login form (P6.2.1); the password is cleared once sent.
    login_url: String,
    login_user: String,
    login_password: String,
    login_code: String,
    /// The default view's menu is open (P8.6.3).
    view_menu: bool,
    room_menu: bool,
    /// The announcement speaker menu is open (P10.6.5).
    speaker_menu: bool,
    /// The device form's dark and light theme menus are open (review I3).
    theme_menus: (bool, bool),
    /// "Test announcement" was clicked: send it with the next action.
    test_announce: bool,
    /// The media pill's pin menu is open (P8.11.1).
    media_pin_open: bool,
    /// "Restart now" was pressed.
    restart_request: bool,
    /// The house menu of the hub tab is open.
    house_menu: bool,
    /// Phone (P8.8.1): a tab's page is shown, not the list of tabs.
    pub phone_detail: bool,
    /// The next `open_with` shows the phone list (the tab bar's Settings).
    pub phone_list: bool,
    /// Another tab was picked while this tab's form is dirty: the shell asks first (P10.5.1).
    pub leave_request: Option<Tab>,
    /// The leave question is open: the save bar hides behind it (P10.5.1).
    pub prompt_open: bool,
    /// This device's profile as last seen (P10.5.2): defaults, own values and locks.
    profile: Option<floorlight_protocol::ProfileView>,
    /// The fields that follow the default in the draft and as stored (P10.5.2).
    inherit: BTreeSet<FieldKey>,
    stored_inherit: BTreeSet<FieldKey>,
    /// The fields an admin locked on this device.
    locks: BTreeSet<FieldKey>,
    /// The fields the last save changed, for the hub (taken by the shell).
    profile_edit: Option<FieldEdits>,
    /// "Reset to defaults" waits for its confirmation.
    confirm_reset: bool,
    /// The reset was confirmed: save at once.
    reset_save: bool,
    /// The Defaults tab's form (P10.5.3).
    defaults: ProfileForm,
    /// The device opened in the Devices tab and its form (P10.5.4).
    other_key: Option<floorlight_protocol::DeviceKey>,
    other: ProfileForm,
    other_actions: OtherActions,
    /// "All devices" was pressed on a dirty form: it closes once the question is answered
    /// with Save or Discard.
    leave_other: bool,
}

/// What saving a settings form gave (the save bar, the leave question, Cmd/Ctrl+S; P10.5.1).
#[derive(Clone, Debug, PartialEq)]
pub enum SaveOutcome {
    /// The form was clean.
    Nothing,
    /// Carry this out to save it (boxed: the device settings are large).
    Saved(Box<SettingsAction>),
    /// The form is invalid; it shows why and keeps its edits.
    Invalid,
}

impl SettingsPanel {
    /// Opens on `tab` with the device's current settings.
    pub fn open_with(&mut self, tab: Tab, current: DeviceSettings) {
        self.open = true;
        self.tab = tab;
        // the tab bar opens the list; a link to a tab (the header, a banner) its page
        self.phone_detail = !std::mem::take(&mut self.phone_list);
        self.night_text = format_night(current.kiosk.night);
        self.draft = Some(current.clone());
        self.stored = Some(current);
        self.error = None;
        let inherit = self
            .profile
            .as_ref()
            .map(crate::app::profile::inheriting)
            .unwrap_or_default();
        self.inherit = inherit.clone();
        self.stored_inherit = inherit;
        self.confirm_reset = false;
    }

    /// Takes a new profile of this device (P10.5.2): a clean form follows its defaults,
    /// own values and locks; a form with edits keeps them.
    pub fn sync_profile(&mut self, view: Option<&floorlight_protocol::ProfileView>) {
        if view == self.profile.as_ref() {
            return;
        }
        let clean = !self.device_dirty();
        self.profile = view.cloned();
        self.locks = view.map(|v| v.own.locks.clone()).unwrap_or_default();
        if clean {
            let inherit = view
                .map(crate::app::profile::inheriting)
                .unwrap_or_default();
            self.inherit = inherit.clone();
            self.stored_inherit = inherit;
        }
    }

    /// What the last save changed, for the hub (P10.5.2); `None` without a profile.
    pub fn take_profile_edit(&mut self) -> Option<FieldEdits> {
        self.profile_edit.take()
    }

    /// The host stored `s`.
    pub fn saved(&mut self, s: DeviceSettings) {
        let before = self.stored.as_ref();
        self.restart_needed |= before
            .is_some_and(|b| b.startup_role != s.startup_role || b.startup_hub != s.startup_hub);
        self.stored = Some(s.clone());
        self.draft = Some(s);
        self.stored_inherit = self.inherit.clone();
        self.error = None;
    }

    /// Storing failed: shown under the form.
    pub fn failed(&mut self, e: SettingsError) {
        self.error = Some(e);
    }

    pub fn error(&self) -> Option<SettingsError> {
        self.error
    }

    /// Tabs this session may see. `profiles`: the core host keeps device profiles, so
    /// there are admin defaults to edit (not in the browser demo).
    pub fn tabs(admin: bool, hub: bool, profiles: bool) -> Vec<Tab> {
        let mut t = vec![Tab::Device];
        if admin {
            t.push(Tab::HomeAssistant);
            t.push(Tab::Hub);
            if profiles {
                t.push(Tab::Defaults);
            }
            if hub {
                t.push(Tab::Devices);
            }
            t.push(Tab::Backups);
            t.push(Tab::Bundle);
        }
        t
    }

    /// The device form or the hub form has unsaved edits (the leave prompt; review M3).
    pub fn is_dirty(&self) -> bool {
        self.device_dirty()
            || self.hub.is_dirty()
            || self.defaults.is_dirty()
            || self.other.is_dirty()
    }

    /// The form on `tab` has unsaved edits (P10.5.1). Tabs without a form are never dirty.
    pub fn tab_dirty(&self, tab: Tab) -> bool {
        match tab {
            Tab::Device => self.device_dirty(),
            Tab::HomeAssistant => self.hub.part_dirty(HubPart::Access),
            Tab::Hub => self.hub.part_dirty(HubPart::Hub),
            Tab::Defaults => self.defaults.is_dirty(),
            Tab::Devices => self.other.is_dirty(),
            Tab::Bundle | Tab::Backups => false,
        }
    }

    /// The tab whose form is dirty: the current one first, then the others in the side
    /// navigation's order. The leave question names it.
    pub fn dirty_tab(&self) -> Option<Tab> {
        std::iter::once(self.tab)
            .chain(Tab::ALL)
            .find(|&t| self.tab_dirty(t))
    }

    /// Saves the form on `tab` (P10.5.1).
    pub fn save_tab(&mut self, tab: Tab) -> SaveOutcome {
        if !self.tab_dirty(tab) {
            return SaveOutcome::Nothing;
        }
        let hub = |r: Result<Option<HubSettingsAction>, _>| match r {
            Ok(Some(a)) => SaveOutcome::Saved(Box::new(SettingsAction::Hub(a))),
            Ok(None) => SaveOutcome::Nothing,
            Err(super::hub_settings::InvalidDraft) => SaveOutcome::Invalid,
        };
        match tab {
            Tab::Device => self
                .save_candidate()
                .map_or(SaveOutcome::Invalid, |a| SaveOutcome::Saved(Box::new(a))),
            Tab::HomeAssistant => hub(self.hub.save_action(HubPart::Access)),
            Tab::Hub => hub(self.hub.save_action(HubPart::Hub)),
            Tab::Defaults => self.defaults.save().map_or(SaveOutcome::Invalid, |p| {
                SaveOutcome::Saved(Box::new(SettingsAction::SaveDefaults(
                    floorlight_protocol::Profile {
                        values: p.own.values,
                        ..Default::default()
                    },
                )))
            }),
            Tab::Devices => self.save_other(),
            Tab::Bundle | Tab::Backups => SaveOutcome::Nothing,
        }
    }

    /// Drops the edits of the form on `tab` (P10.5.1).
    pub fn discard_tab(&mut self, tab: Tab) {
        match tab {
            Tab::Device => self.discard_device(),
            Tab::HomeAssistant => self.hub.discard_part(HubPart::Access),
            Tab::Hub => self.hub.discard_part(HubPart::Hub),
            Tab::Defaults => self.defaults.discard(),
            Tab::Devices => self.other.discard(),
            Tab::Bundle | Tab::Backups => {}
        }
    }

    /// Takes the latest defaults and the opened device's profile (P10.5.3, P10.5.4).
    fn sync_forms(&mut self, v: &SettingsView<'_>) {
        self.defaults
            .set_view(v.profile.map(|p| ProfileForm::defaults_view(&p.defaults)));
        if let (Some(key), Some((k, view))) = (self.other_key, v.other)
            && k == key
        {
            self.other.set_view(Some(view.clone()));
        }
        // "All devices" on a dirty form: Save or Discard closes it, Cancel keeps it
        if self.leave_other && !self.prompt_open {
            self.leave_other = false;
            if !self.other.is_dirty() {
                self.close_other();
            }
        }
    }

    fn close_other(&mut self) {
        self.other_key = None;
        self.other = ProfileForm::default();
        self.other_actions = OtherActions::default();
    }

    /// Saves the opened device's form (P10.5.4).
    fn save_other(&mut self) -> SaveOutcome {
        let Some(target) = self.other_key else {
            return SaveOutcome::Nothing;
        };
        let (house, base_rev) = match self.other.view.as_ref() {
            Some(v) => (v.house.clone(), v.rev),
            None => return SaveOutcome::Nothing,
        };
        match self.other.save() {
            Some(p) => SaveOutcome::Saved(Box::new(SettingsAction::SaveProfileOf {
                target,
                house,
                own: p.values.then_some(p.own),
                base_rev,
                locks: p.locks,
            })),
            None => SaveOutcome::Invalid,
        }
    }

    /// The Devices tab (P10.5.4): every device, or the opened one's form and actions.
    fn devices_tab(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        let t = crate::ds::tokens(ui.ctx());
        let Some(list) = v.profiles else {
            // a core host without device profiles: the paired devices as before
            return self
                .devices
                .body(
                    ui,
                    i18n,
                    v.devices,
                    v.pair_code,
                    v.unix_ms,
                    v.info.pair_base.as_deref(),
                )
                .map(SettingsAction::Devices);
        };
        let Some(key) = self.other_key else {
            // adding a device first, then every device there is
            let pairing = self.devices.pairing(
                ui,
                i18n,
                v.pair_code,
                v.unix_ms,
                v.info.pair_base.as_deref(),
            );
            ui.add_space(t.space[4]);
            ui.label(crate::ds::text::eyebrow(&i18n.t("devices-all"), &t));
            ui.add_space(t.space[1]);
            let mut action = self
                .devices
                .profiles_list(ui, i18n, list, v.me, v.unix_ms)
                .map(SettingsAction::Devices);
            if let Some(SettingsAction::Devices(DevicesAction::Open(k))) = action.clone() {
                if Some(k) == v.me {
                    // this device: its own form
                    self.tab = Tab::Device;
                    action = None;
                } else {
                    self.close_other();
                    self.other_key = Some(k);
                    self.other_actions.rename = list
                        .iter()
                        .find(|e| e.key == k)
                        .map(|e| e.name.to_string())
                        .unwrap_or_default();
                }
            }
            if let Some(a) = pairing {
                action = Some(SettingsAction::Devices(a));
            }
            return action;
        };
        let entry = list.iter().find(|e| e.key == key);
        let mut action = self.other_actions.show(ui, i18n, key, entry, list);
        ui.add_space(t.space[4]);
        self.other.lockable = key != floorlight_protocol::DeviceKey::Local;
        self.other.show(ui, i18n, v, FormKind::Other);
        ui.add_space(t.space[4]);
        if let Some(a) = self.other_actions.danger(ui, i18n, key) {
            action = Some(a);
        }
        if matches!(
            &action,
            Some(SettingsAction::DeviceAction {
                action: floorlight_protocol::DeviceActionKind::Remove,
                ..
            })
        ) {
            self.close_other();
        }
        action
    }

    /// The page head of an opened device (P10.5.4): a way back to every device, the
    /// device's name as the title and its state under it.
    fn device_head(&mut self, ui: &mut egui::Ui, i18n: &I18n, v: &SettingsView<'_>) {
        let t = crate::ds::tokens(ui.ctx());
        let (Some(key), Some(list)) = (self.other_key, v.profiles) else {
            return;
        };
        let entry = list.iter().find(|e| e.key == key);
        // breadcrumb: "‹ Devices", flush with the title
        let back = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = t.space[0];
                let r1 = crate::ds::icon::show(ui, crate::ds::icon::Icon::ChevronLeft, 14.0, t.dim);
                let r2 = ui.add(
                    egui::Label::new(
                        crate::ds::text::small(i18n.t(Tab::Devices.key()), &t).color(t.dim),
                    )
                    .sense(egui::Sense::click()),
                );
                r1.union(r2)
            })
            .inner
            .interact(egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if back.clicked() {
            if self.other.is_dirty() {
                // the shell asks Save / Discard / Cancel first (P10.5.1)
                self.leave_other = true;
                self.leave_request = Some(Tab::Devices);
            } else {
                self.close_other();
                return;
            }
        }
        ui.add_space(t.space[1]);
        ui.spacing_mut().item_spacing.y = t.space[0];
        ui.horizontal(|ui| {
            if let Some(e) = entry {
                crate::ds::icon::show(ui, super::devices::kind_icon(e.kind), 22.0, t.dim);
            }
            ui.label(
                egui::RichText::new(entry.map_or("", |e| &*e.name))
                    .font(crate::ds::text::font(
                        crate::ds::text::Weight::Regular,
                        t.size.section,
                    ))
                    .color(t.text),
            );
        });
        if let Some(e) = entry {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = t.space[1];
                crate::ds::surfaces::StatusDot::new(if e.online { t.ok } else { t.faint }).show(ui);
                let mut parts = vec![if e.online {
                    i18n.t("devices-online").into_owned()
                } else if e.last_seen_ms == 0 {
                    i18n.t("devices-never-seen").into_owned()
                } else {
                    super::devices::ago(i18n, v.unix_ms, e.last_seen_ms)
                }];
                if let Some(u) = &e.first_user {
                    let mut args = crate::FluentArgs::new();
                    args.set("user", u.to_string());
                    parts.push(i18n.t_args("devices-first-user", Some(&args)).into_owned());
                }
                ui.label(crate::ds::text::small(parts.join(" · "), &t).color(t.dim));
            });
        }
    }

    /// The device form differs from what is stored (the unsaved-changes bar).
    pub fn device_dirty(&self) -> bool {
        let Some(d) = self.draft.as_ref() else {
            return false;
        };
        if self.inherit != self.stored_inherit {
            return true;
        }
        let mut candidate = d.clone();
        if let Ok(n) = parse_night(&self.night_text) {
            candidate.kiosk.night = n;
        } else {
            return true;
        }
        self.stored.as_ref() != Some(&candidate)
    }

    /// Drops the changes of both forms (leaving without saving).
    pub fn discard(&mut self) {
        self.discard_device();
        self.hub.discard();
        self.defaults.discard();
        self.other.discard();
    }

    /// Drops the device form's changes (the unsaved-changes bar).
    pub fn discard_device(&mut self) {
        if let Some(s) = self.stored.clone() {
            self.night_text = format_night(s.kiosk.night);
            self.draft = Some(s);
        }
        self.inherit = self.stored_inherit.clone();
        self.error = None;
    }

    /// The device form as settings to store, or the validation error (shown on the form).
    fn save_candidate(&mut self) -> Option<SettingsAction> {
        let mut candidate = self.draft.clone()?;
        match parse_night(&self.night_text).and_then(|n| {
            candidate.kiosk.night = n;
            candidate.validate()
        }) {
            Ok(()) => {
                // the fields this save changes, for the hub (P10.5.2)
                self.profile_edit = match (&self.profile, &self.stored) {
                    (Some(_), Some(before)) => Some(crate::app::profile::field_edits(
                        before,
                        &self.stored_inherit,
                        &candidate,
                        &self.inherit,
                    )),
                    _ => None,
                };
                Some(SettingsAction::SaveDevice(Box::new(candidate)))
            }
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }

    /// Draws the settings as a full page (P8.3.1, D10; the design's layout in P8.6.3): the
    /// side navigation, the tab's title and hint, its sections, and the unsaved-changes bar.
    pub fn show_page(
        &mut self,
        root: &mut egui::Ui,
        i18n: &I18n,
        v: SettingsView<'_>,
    ) -> Option<SettingsAction> {
        use crate::ds::icon::Icon;
        use crate::ds::nav::{SideGroup, SideItem, SideNav};
        let tabs = Self::tabs(v.admin, v.hub, v.profile.is_some());
        if !tabs.contains(&self.tab) {
            self.tab = Tab::Device;
        }
        self.hub.sync(v.hub_settings);
        self.sync_profile(v.profile);
        self.sync_forms(&v);
        let t = crate::ds::tokens(root.ctx());
        let mut action = None;
        // every device with a profile when the hub keeps them, else the paired ones
        let devices_badge = match v.profiles {
            Some(p) => Some(p.len().to_string()),
            None => v.devices.map(|d| d.len().to_string()),
        };
        let backups_badge = v.backups.map(|b| b.len().to_string());
        let label = |tab: Tab| i18n.t(tab.key()).into_owned();
        let labels: Vec<(Tab, String)> = Tab::ALL.iter().map(|&x| (x, label(x))).collect();
        let name_of = |tab: Tab| {
            labels
                .iter()
                .find(|(x, _)| *x == tab)
                .map_or("", |(_, l)| l.as_str())
        };
        let local = [SideItem {
            id: Tab::Device,
            icon: Icon::Monitor,
            label: name_of(Tab::Device),
            badge: None,
        }];
        let hub_items: Vec<SideItem<'_, Tab>> = tabs
            .iter()
            .filter(|x| **x != Tab::Device)
            .map(|&x| SideItem {
                id: x,
                icon: match x {
                    Tab::HomeAssistant => Icon::House,
                    Tab::Hub => Icon::Server,
                    Tab::Defaults => Icon::SlidersHorizontal,
                    Tab::Devices => Icon::Smartphone,
                    Tab::Backups => Icon::History,
                    _ => Icon::FileArchive,
                },
                label: name_of(x),
                badge: match x {
                    Tab::Devices => devices_badge.as_deref(),
                    Tab::Backups => backups_badge.as_deref(),
                    _ => None,
                },
            })
            .collect();
        let g_local = i18n.t("settings-group-local");
        let g_hub = i18n.t("settings-group-hub");
        let mut groups = vec![SideGroup {
            title: &g_local,
            items: &local,
        }];
        if !hub_items.is_empty() {
            groups.push(SideGroup {
                title: &g_hub,
                items: &hub_items,
            });
        }
        let title = self
            .stored
            .as_ref()
            .and_then(|s| s.device_name.clone())
            .unwrap_or_else(|| v.info.hostname.clone());
        let eyebrow = i18n.t("settings-title");
        let mut pick = None;
        let phone = crate::ds::layout::Breakpoint::of(root.ctx().content_rect().size())
            == crate::ds::layout::Breakpoint::Phone;
        let mut back = false;
        let mut form: Option<egui::Rect> = None;
        // the page's area: below the header, above a phone's tab bar
        let page_rect = root.available_rect_before_wrap();
        // a centred column at most the page width (design system v2)
        let mx = t.page_margin(page_rect.width());
        let my = if phone { t.space[3] } else { t.space[4] };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(t.bg).inner_margin(egui::Margin {
                left: mx as i8,
                right: mx as i8,
                top: my as i8,
                bottom: t.space[3] as i8,
            }))
            .show(root, |ui| {
                ui.scope_builder(
                    egui::UiBuilder::new().scope_id(egui::Id::unique("settings-page-body")),
                    |ui| {
                        let wide = ui.available_width() >= 900.0;
                        let content =
                            |ui: &mut egui::Ui,
                             this: &mut Self,
                             action: &mut Option<SettingsAction>,
                             form: &mut Option<egui::Rect>| {
                                *form = Some(ui.max_rect());
                                egui::ScrollArea::vertical()
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_max_width(ui.available_width().min(FORM_MAX_WIDTH));
                                        if this.tab == Tab::Devices
                                            && this.other_key.is_some()
                                            && v.profiles.is_some()
                                        {
                                            // own spacing for the head only
                                            ui.scope(|ui| this.device_head(ui, i18n, &v));
                                        } else {
                                            ui.label(crate::ds::text::display(
                                                name_of(this.tab),
                                                &t,
                                                true,
                                            ));
                                            let hint_key = format!("{}-hint", this.tab.key());
                                            let hint = i18n.t(&hint_key);
                                            if !hint.ends_with("-hint") {
                                                ui.label(
                                                    crate::ds::text::small(hint.as_ref(), &t)
                                                        .color(t.dim),
                                                );
                                            }
                                        }
                                        ui.add_space(t.space[4]);
                                        if let Some(a) = this.tab_body(ui, i18n, &v) {
                                            *action = Some(a);
                                        }
                                        // room for the floating save bar
                                        ui.add_space(
                                            crate::ds::surfaces::DirtyBar::HEIGHT
                                                + 2.0 * crate::ds::surfaces::DirtyBar::MARGIN,
                                        );
                                    });
                            };
                        if phone && !self.phone_detail {
                            // phone: the list of tabs first (spec §4.5)
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    pick = SideNav::new(&eyebrow, &title, &groups, None).show(ui);
                                });
                        } else if phone {
                            // an opened device has its own way back (to the devices)
                            let device_open = self.tab == Tab::Devices
                                && self.other_key.is_some()
                                && v.profiles.is_some();
                            if !device_open
                                && crate::ds::widgets::Button::new(&eyebrow)
                                    .icon(Icon::ChevronLeft)
                                    .kind(crate::ds::widgets::ButtonKind::Ghost)
                                    .size(crate::ds::widgets::ButtonSize::S)
                                    .show(ui)
                                    .clicked()
                            {
                                back = true;
                            }
                            ui.add_space(t.space[1]);
                            content(ui, self, &mut action, &mut form);
                        } else if wide {
                            ui.horizontal_top(|ui| {
                                // centre side navigation + form on very wide screens
                                let total = SIDE_NAV_W + SIDE_GAP + FORM_MAX_WIDTH;
                                let pad = ((ui.available_width() - total) / 2.0).max(0.0);
                                ui.add_space(pad);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(SIDE_NAV_W, ui.available_height()),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(SIDE_NAV_W);
                                        pick =
                                            SideNav::new(&eyebrow, &title, &groups, Some(self.tab))
                                                .show(ui);
                                    },
                                );
                                ui.add_space(SIDE_GAP);
                                ui.vertical(|ui| {
                                    ui.set_max_width(FORM_MAX_WIDTH);
                                    content(ui, self, &mut action, &mut form);
                                });
                            });
                        } else {
                            let opts: Vec<(Tab, &str)> =
                                tabs.iter().map(|&x| (x, name_of(x))).collect();
                            let mut tab = self.tab;
                            ui.horizontal_wrapped(|ui| {
                                if crate::ds::widgets::Segmented::new(
                                    "settings-tabs",
                                    &mut tab,
                                    &opts,
                                )
                                .show(ui)
                                .changed()
                                {
                                    pick = Some(tab);
                                }
                            });
                            ui.add_space(t.space[3]);
                            content(ui, self, &mut action, &mut form);
                        }
                    },
                );
            });
        if back {
            self.phone_detail = false;
        }
        if let Some(tab) = pick {
            if tab == self.tab {
                self.phone_detail |= phone;
            } else if self.tab_dirty(self.tab) {
                // leaving a dirty form asks first (P10.5.1)
                self.leave_request = Some(tab);
            } else {
                self.phone_detail |= phone;
                self.tab = tab;
                if tab == Tab::Backups {
                    action = Some(SettingsAction::RefreshBackups);
                }
            }
        }
        // the save bar floats over the form column at the bottom of the screen (P10.5.1)
        let shown = !phone || self.phone_detail;
        if let Some(form) = form
            && shown
            && !self.prompt_open
        {
            // phone: the page's width inside the margins; wide: exactly the form's cards
            let margin = crate::ds::surfaces::DirtyBar::MARGIN;
            let span = if phone {
                page_rect.shrink2(egui::vec2(margin, 0.0))
            } else {
                let right = form.min.x + form.width().min(FORM_MAX_WIDTH);
                egui::Rect::from_x_y_ranges(form.min.x..=right, page_rect.y_range())
            };
            let bar = crate::ds::surfaces::DirtyBar::new(
                self.tab_dirty(self.tab),
                &i18n.t("settings-dirty"),
                &i18n.t("settings-discard"),
                &i18n.t("settings-save"),
            )
            .show_floating(root.ctx(), "settings-dirty-bar", span);
            match bar {
                crate::ds::surfaces::DirtyAction::Save => {
                    if let SaveOutcome::Saved(a) = self.save_tab(self.tab) {
                        action = Some(*a);
                    }
                }
                crate::ds::surfaces::DirtyAction::Discard => self.discard_tab(self.tab),
                crate::ds::surfaces::DirtyAction::None => {}
            }
        }
        if std::mem::take(&mut self.restart_request) {
            action = Some(SettingsAction::Restart);
        }
        action
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        v: SettingsView<'_>,
    ) -> Option<SettingsAction> {
        if !self.open {
            return None;
        }
        let tabs = Self::tabs(v.admin, v.hub, v.profile.is_some());
        if !tabs.contains(&self.tab) {
            self.tab = Tab::Device;
        }
        self.hub.sync(v.hub_settings);
        self.sync_profile(v.profile);
        self.sync_forms(&v);
        let mut action = None;
        let mut open = true;
        let screen = ctx.content_rect();
        egui::Window::new(i18n.t("settings-title"))
            .id(egui::Id::unique("settings-window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .max_width((screen.width() - 32.0).max(280.0))
            .max_height((screen.height() - 48.0).max(240.0))
            .show(ctx, |ui| {
                action = self.show_body(ui, i18n, &v, &tabs, Some(screen.height()));
            });
        if !open {
            self.open = false;
            self.devices.cancel_revoke();
        }
        action
    }

    fn show_body(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
        tabs: &[Tab],
        window_h: Option<f32>,
    ) -> Option<SettingsAction> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            for t in tabs {
                let b = egui::Button::selectable(self.tab == *t, i18n.t(t.key()))
                    .min_size(egui::vec2(44.0, 36.0));
                if ui.add(b).clicked() && self.tab != *t {
                    if self.tab_dirty(self.tab) {
                        // leaving a dirty form asks first (P10.5.1)
                        self.leave_request = Some(*t);
                    } else {
                        self.tab = *t;
                        if *t == Tab::Backups {
                            action = Some(SettingsAction::RefreshBackups);
                        }
                    }
                }
            }
        });
        ui.separator();
        let footer = self.tab == Tab::Device;
        // save and its error sit above the form: always visible, whatever scrolls
        if footer {
            if let Some(a) = self.device_footer(ui, i18n, v) {
                action = Some(a);
            }
            ui.separator();
        } else {
            // the hub forms' save bar (P10.5.1: no inline save buttons any more)
            let bar = crate::ds::surfaces::DirtyBar::new(
                self.tab_dirty(self.tab),
                &i18n.t("settings-dirty"),
                &i18n.t("settings-discard"),
                &i18n.t("settings-save"),
            )
            .show(ui);
            match bar {
                crate::ds::surfaces::DirtyAction::Save => {
                    if let SaveOutcome::Saved(a) = self.save_tab(self.tab) {
                        action = Some(*a);
                    }
                }
                crate::ds::surfaces::DirtyAction::Discard => self.discard_tab(self.tab),
                crate::ds::surfaces::DirtyAction::None => {}
            }
        }
        let mut scroll = egui::ScrollArea::vertical();
        if let Some(h) = window_h {
            scroll = scroll.max_height(if footer {
                // the tabs and the footer keep their room on small screens
                (h * 0.55).min(h - 260.0).max(100.0)
            } else {
                (h - 140.0).max(120.0)
            });
        }
        scroll.show(ui, |ui| {
            if let Some(a) = self.tab_body(ui, i18n, v) {
                action = Some(a);
            }
        });
        action
    }

    /// The content of the current tab.
    fn tab_body(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        let mut action = None;
        match self.tab {
            Tab::Device => {
                self.device_tab(ui, i18n, v);
                if std::mem::take(&mut self.reset_save) {
                    action = self.save_candidate();
                }
                if std::mem::take(&mut self.test_announce) && action.is_none() {
                    action = Some(SettingsAction::TestAnnounce);
                }
            }
            Tab::HomeAssistant => {
                self.ha_status(ui, i18n, v);
                // the add-on reaches HA through the Supervisor: nothing to sign in (P8.G.3)
                let addon = v.hub_settings.is_some_and(|h| h.addon);
                if !addon && let Some(a) = self.login_form(ui, i18n, v) {
                    action = Some(a);
                }
                if !addon && v.hub_settings.is_some() {
                    self.hub.body_part(
                        ui,
                        i18n,
                        v.themes,
                        v.palettes,
                        super::hub_settings::EntityLists {
                            quick: v.quick,
                            tts: v.tts,
                        },
                        HubPart::Access,
                    );
                }
            }
            Tab::Hub => {
                if let Some(s) = v.hub_settings
                    && let Some(a) = super::hub_settings::house_picker(
                        ui,
                        i18n,
                        s,
                        v.house_error,
                        &mut self.house_menu,
                    )
                {
                    action = Some(SettingsAction::Hub(a));
                }
                if v.hub_settings.is_none() {
                    ui.label(i18n.t("devices-loading"));
                } else {
                    self.hub.body_part(
                        ui,
                        i18n,
                        v.themes,
                        v.palettes,
                        super::hub_settings::EntityLists {
                            quick: v.quick,
                            tts: v.tts,
                        },
                        HubPart::Hub,
                    );
                }
                let t = crate::ds::tokens(ui.ctx());
                ui.add_space(t.space[3]);
                ui.horizontal(|ui| {
                    if crate::ds::widgets::Button::new(&i18n.t("settings-import-theme"))
                        .kind(crate::ds::widgets::ButtonKind::Secondary)
                        .icon(crate::ds::icon::Icon::Upload)
                        .show(ui)
                        .clicked()
                    {
                        action = Some(SettingsAction::ImportTheme);
                    }
                    match v.theme_result {
                        Some(Ok(())) => {
                            ui.label(
                                crate::ds::text::small(
                                    i18n.t("settings-theme-imported").as_ref(),
                                    &t,
                                )
                                .color(t.ok),
                            );
                        }
                        Some(Err(e)) => {
                            ui.label(crate::ds::text::small(i18n.notice(e), &t).color(t.alert));
                        }
                        None => {}
                    }
                });
            }
            Tab::Defaults => action = self.defaults_tab(ui, i18n, v),
            Tab::Bundle => action = self.bundle_tab(ui, i18n, v),
            Tab::Backups => {
                if let Some(a) = self.backups_tab(ui, i18n, v) {
                    action = Some(a);
                }
            }
            Tab::Devices => action = self.devices_tab(ui, i18n, v),
        }
        action
    }

    fn device_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n, v: &SettingsView<'_>) {
        let t = crate::ds::tokens(ui.ctx());
        // role, hub status, version, hub address (the mockup's info grid)
        let role = i18n.t(v.info.role.key()).into_owned();
        let mut args = crate::FluentArgs::new();
        args.set("app", v.info.version);
        let (version, mismatch) = match &v.hub_status {
            HubStatus::Reachable { version: Some(h) } if &**h != v.info.version => {
                args.set("hub", h.to_string());
                (
                    i18n.t_args("settings-version-mismatch", Some(&args))
                        .into_owned(),
                    true,
                )
            }
            _ => (format!("floorlight {}", v.info.version), false),
        };
        let status = match &v.hub_status {
            HubStatus::NotAClient => None,
            HubStatus::Reachable { .. } => Some(i18n.t("settings-hub-reachable").into_owned()),
            HubStatus::Unreachable(_) => Some(i18n.t("settings-hub-unreachable").into_owned()),
        };
        let l_role = i18n.t("settings-role");
        let l_status = i18n.t("settings-hub-status");
        let l_version = i18n.t("settings-version");
        let l_hub = i18n.t("settings-hub");
        let mut items: Vec<(&str, &str, bool)> = vec![(&l_role, &role, false)];
        if let Some(st) = &status {
            items.push((&l_status, st, false));
        }
        items.push((&l_version, &version, false));
        if let Some(h) = &v.info.hub {
            items.push((&l_hub, h.as_str(), true));
        }
        crate::ds::surfaces::Card::new().show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::ds::surfaces::KeyValueGrid::new(&items)
                .columns(4)
                .show(ui);
        });
        if mismatch {
            ui.label(text_warn(&i18n.t("settings-version-mismatch-hint"), &t));
        }
        // a refused save: at the top, where it is seen whatever scrolled
        if let Some(e) = self.error {
            ui.add_space(t.space[2]);
            crate::ds::surfaces::Banner::new(
                crate::ds::surfaces::BannerKind::Alert,
                i18n.t(e.key()).as_ref(),
            )
            .show(ui);
        }
        ui.add_space(t.space[4]);
        let Some(d) = self.draft.as_mut() else {
            ui.label(i18n.t("devices-loading"));
            return;
        };
        // P10.5.2: "Default (…)" per field, locks, "Use default"
        let defaults = default_texts(self.profile.as_ref(), i18n, v);
        let locked = i18n.t("field-locked");
        let use_default = i18n.t("field-use-default");
        let before = d.clone();
        let night_before = self.night_text.clone();
        let mut fx = Fields {
            inherit: &self.inherit,
            locks: &self.locks,
            admin: v.admin,
            defaults: &defaults,
            locked: &locked,
            use_default: &use_default,
            picked: None,
            lock_toggle: None,
            toggled: None,
        };

        let mut menus = FormMenus {
            view: self.view_menu,
            media_pin: self.media_pin_open,
            room: self.room_menu,
            speaker: self.speaker_menu,
            theme_dark: self.theme_menus.0,
            theme_light: self.theme_menus.1,
            test_announce: false,
        };
        form_sections(
            ui,
            i18n,
            v,
            d,
            &mut self.night_text,
            &mut fx,
            &mut menus,
            FormKind::This,
        );
        self.view_menu = menus.view;
        self.room_menu = menus.room;
        self.speaker_menu = menus.speaker;
        self.theme_menus = (menus.theme_dark, menus.theme_light);
        self.test_announce |= menus.test_announce;
        self.media_pin_open = menus.media_pin;
        let picked = fx.picked;
        track_inherit(
            &before,
            &night_before,
            d,
            &mut self.night_text,
            &mut self.inherit,
            picked.zip(self.profile.as_ref()),
        );
        // "Reset to defaults" (P10.5.2): every field this device may change follows the
        // defaults again, after a confirmation
        if let Some(view) = self.profile.as_ref() {
            ui.add_space(t.space[4]);
            if crate::ds::widgets::Button::new(&i18n.t("settings-reset-defaults"))
                .kind(crate::ds::widgets::ButtonKind::Secondary)
                .icon(crate::ds::icon::Icon::RotateCcw)
                .show(ui)
                .clicked()
            {
                self.confirm_reset = true;
            }
            if self.confirm_reset {
                let title = i18n.t("settings-reset-title");
                let mut answer = None;
                crate::ds::surfaces::Dialog::new("settings-reset-confirm", &title)
                    .width(380.0)
                    .show(ui.ctx(), |w| {
                        w.label(
                            crate::ds::text::body(i18n.t("settings-reset-body").as_ref(), &t)
                                .color(t.dim),
                        );
                        w.add_space(t.space[3]);
                        w.with_layout(egui::Layout::right_to_left(egui::Align::Center), |w| {
                            if crate::ds::widgets::Button::new(&i18n.t("settings-reset-confirm"))
                                .kind(crate::ds::widgets::ButtonKind::Primary)
                                .show(w)
                                .clicked()
                            {
                                answer = Some(true);
                            }
                            if crate::ds::widgets::Button::new(&i18n.t("settings-cancel"))
                                .kind(crate::ds::widgets::ButtonKind::Ghost)
                                .show(w)
                                .clicked()
                            {
                                answer = Some(false);
                            }
                        });
                    });
                if let Some(yes) = answer {
                    self.confirm_reset = false;
                    if yes {
                        for key in crate::app::profile::MANAGED {
                            let read_only = self.locks.contains(&key) && !v.admin;
                            if key.defaultable() && !read_only {
                                self.inherit.insert(key);
                                crate::app::profile::set_inherited(d, view, key);
                            }
                        }
                        self.night_text = format_night(d.kiosk.night);
                        self.reset_save = true;
                    }
                }
            }
        }
        if self.restart_needed && v.info.restart_supported {
            ui.add_space(t.space[3]);
            ui.horizontal(|ui| {
                ui.label(crate::ds::text::small(
                    i18n.t("settings-restart-needed").as_ref(),
                    &t,
                ));
                if crate::ds::widgets::Button::new(&i18n.t("settings-restart"))
                    .kind(crate::ds::widgets::ButtonKind::Secondary)
                    .size(crate::ds::widgets::ButtonSize::S)
                    .show(ui)
                    .clicked()
                {
                    self.restart_request = true;
                }
            });
        }
    }

    /// The Defaults tab (P10.5.3): what every device uses unless it chose its own value.
    fn defaults_tab(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        self.defaults.show(ui, i18n, v, FormKind::Defaults);
        None
    }

    /// The Home Assistant status card: connection, URL, version and entity count.
    fn ha_status(&mut self, ui: &mut egui::Ui, i18n: &I18n, v: &SettingsView<'_>) {
        let t = crate::ds::tokens(ui.ctx());
        let (key, color) = match v.ha_connection {
            ConnectionState::Connected => ("settings-ha-connected", t.ok),
            ConnectionState::AuthFailed => ("settings-ha-auth-failed", t.alert),
            ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => {
                ("settings-ha-connecting", t.warn)
            }
            _ => ("settings-ha-offline", t.alert),
        };
        crate::ds::surfaces::Card::new().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                crate::ds::surfaces::StatusDot::new(color).show(ui);
                ui.label(crate::ds::text::title(i18n.t(key).as_ref(), &t));
            });
            if v.hub_settings.is_some_and(|h| h.addon) {
                ui.label(
                    crate::ds::text::small(i18n.t("settings-ha-addon").as_ref(), &t).color(t.dim),
                );
            } else if let Some(url) = v.hub_settings.and_then(|h| h.ha_url.as_deref()) {
                ui.label(crate::ds::text::mono(url, &t).color(t.dim));
            }
            if let Some((version, count)) = v.ha_info {
                let mut args = crate::FluentArgs::new();
                args.set("version", version.to_owned());
                args.set("n", i64::from(count));
                ui.label(
                    crate::ds::text::small(
                        i18n.t_args("settings-ha-info", Some(&args)).as_ref(),
                        &t,
                    )
                    .color(t.dim),
                );
            }
        });
        ui.add_space(t.space[4]);
    }

    fn login_form(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        use crate::ds::layout::row;
        use crate::ds::surfaces::Section;
        use crate::ds::widgets::{Button, ButtonKind, TextField};
        use floorlight_protocol::HaLoginState;
        let t = crate::ds::tokens(ui.ctx());
        let mut action = None;
        if !v.secure {
            Section::new(&i18n.t("ha-login-title")).show(ui, |ui| {
                ui.label(
                    crate::ds::text::small(
                        i18n.t("ha-login-failed-insecure-transport").as_ref(),
                        &t,
                    )
                    .color(t.warn),
                );
            });
            ui.add_space(t.space[4]);
            return None;
        }
        if self.login_url.is_empty()
            && let Some(u) = v.hub_settings.and_then(|h| h.ha_url.as_deref())
        {
            self.login_url = u.to_owned();
        }
        Section::new(&i18n.t("ha-login-title")).show(ui, |ui| match v.ha_login {
            Some(HaLoginState::NeedMfa { module }) => {
                let mut args = crate::FluentArgs::new();
                args.set("module", module.to_string());
                ui.label(crate::ds::text::body(
                    i18n.t_args("ha-login-mfa", Some(&args)).as_ref(),
                    &t,
                ));
                if v.ha_login_wrong_code {
                    ui.label(
                        crate::ds::text::small(i18n.t("ha-login-failed-invalid-code").as_ref(), &t)
                            .color(t.alert),
                    );
                }
                TextField::new(&mut self.login_code)
                    .mono()
                    .placeholder("123456")
                    .width(160.0)
                    .show(ui);
                ui.horizontal(|ui| {
                    let ready = !self.login_code.trim().is_empty();
                    if ui
                        .add_enabled_ui(ready, |ui| {
                            Button::new(&i18n.t("ha-login-confirm"))
                                .kind(ButtonKind::Primary)
                                .show(ui)
                        })
                        .inner
                        .clicked()
                    {
                        action = Some(SettingsAction::HaLoginMfa(std::mem::take(
                            &mut self.login_code,
                        )));
                    }
                    if Button::new(&i18n.t("editor-cancel"))
                        .kind(ButtonKind::Ghost)
                        .show(ui)
                        .clicked()
                    {
                        self.login_code.clear();
                        action = Some(SettingsAction::HaLoginCancel);
                    }
                });
            }
            state => {
                row(ui, &i18n.t("hub-settings-ha-url"), None, |ui| {
                    TextField::new(&mut self.login_url)
                        .mono()
                        .placeholder("ws://homeassistant.local:8123/api/websocket") // i18n-ok: an example value
                        .width(crate::ds::layout::FIELD_W_WIDE)
                        .show(ui);
                });
                crate::ds::surfaces::Section::separator(ui);
                row(ui, &i18n.t("ha-login-user"), None, |ui| {
                    TextField::new(&mut self.login_user)
                        .width(crate::ds::layout::FIELD_W_WIDE)
                        .show(ui);
                });
                crate::ds::surfaces::Section::separator(ui);
                row(ui, &i18n.t("ha-login-password"), None, |ui| {
                    TextField::new(&mut self.login_password)
                        .password()
                        .width(crate::ds::layout::FIELD_W_WIDE)
                        .show(ui);
                });
                let ready = !self.login_url.trim().is_empty()
                    && !self.login_user.trim().is_empty()
                    && !self.login_password.is_empty();
                // the action sits in the controls' column, its answer to its left
                let row_h = crate::ds::layout::control_h(&t);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), row_h),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        if ui
                            .add_enabled_ui(ready, |ui| {
                                Button::new(&i18n.t("ha-login-sign-in"))
                                    .kind(ButtonKind::Primary)
                                    .show(ui)
                            })
                            .inner
                            .clicked()
                        {
                            action = Some(SettingsAction::HaLogin {
                                url: self.login_url.trim().to_owned(),
                                username: self.login_user.trim().to_owned(),
                                password: std::mem::take(&mut self.login_password),
                            });
                        }
                        match state {
                            Some(HaLoginState::Done) => {
                                ui.label(
                                    crate::ds::text::small(i18n.t("ha-login-done").as_ref(), &t)
                                        .color(t.ok),
                                );
                            }
                            Some(HaLoginState::Failed { code }) => {
                                let key = format!("ha-login-failed-{code}");
                                ui.label(
                                    crate::ds::text::small(i18n.t(&key).as_ref(), &t)
                                        .color(t.alert),
                                );
                            }
                            _ => {}
                        }
                    },
                );
            }
        });
        ui.label(crate::ds::text::small(i18n.t("ha-login-or-token").as_ref(), &t).color(t.faint));
        ui.add_space(t.space[4]);
        action
    }

    fn backups_tab(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        use crate::ds::widgets::{Button, ButtonKind, ButtonSize};
        let t = crate::ds::tokens(ui.ctx());
        let mut action = None;
        if let Some(e) = v.restore_error {
            crate::ds::surfaces::Banner::new(
                crate::ds::surfaces::BannerKind::Alert,
                &i18n.notice(e),
            )
            .show(ui);
            ui.add_space(t.space[2]);
        }
        let Some(list) = v.backups else {
            ui.label(crate::ds::text::small(i18n.t("devices-loading").as_ref(), &t).color(t.dim));
            return None;
        };
        if list.is_empty() {
            crate::ds::surfaces::EmptyState::new(
                crate::ds::icon::Icon::History,
                i18n.t("backups-none").as_ref(),
                i18n.t("backups-hint").as_ref(),
            )
            .show(ui);
            return None;
        }
        crate::ds::surfaces::Card::new().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (i, b) in list.iter().enumerate() {
                if i > 0 {
                    crate::ds::surfaces::Section::separator(ui);
                }
                ui.horizontal(|ui| {
                    ui.set_min_height(t.touch(36.0));
                    ui.label(crate::ds::text::mono(format_utc(b.unix_ms), &t));
                    ui.add_space(t.space[2]);
                    let (key, c) = match b.kind {
                        floorlight_protocol::BackupKind::Rolling => ("backups-kind-rolling", t.dim),
                        floorlight_protocol::BackupKind::Daily => ("backups-kind-daily", t.info),
                        floorlight_protocol::BackupKind::Migration => {
                            ("backups-kind-migration", t.warn)
                        }
                    };
                    crate::ds::surfaces::Pill::new(&i18n.t(key), c).show(ui);
                    ui.add_space(t.space[2]);
                    ui.label(
                        crate::ds::text::small(format!("{} KiB", b.bytes.div_ceil(1024)), &t)
                            .color(t.dim),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.confirm_restore.as_deref() == Some(&*b.name) {
                            if Button::new(&i18n.t("editor-cancel"))
                                .kind(ButtonKind::Ghost)
                                .size(ButtonSize::S)
                                .show(ui)
                                .clicked()
                            {
                                self.confirm_restore = None;
                            }
                            if Button::new(&i18n.t("backups-restore-confirm"))
                                .kind(ButtonKind::Danger)
                                .size(ButtonSize::S)
                                .show(ui)
                                .clicked()
                            {
                                action = Some(SettingsAction::RestoreBackup(b.name.to_string()));
                                self.confirm_restore = None;
                            }
                        } else if Button::new(&i18n.t("backups-restore"))
                            .kind(ButtonKind::Secondary)
                            .size(ButtonSize::S)
                            .show(ui)
                            .clicked()
                        {
                            self.confirm_restore = Some(b.name.to_string());
                        }
                    });
                });
            }
        });
        ui.add_space(t.space[2]);
        ui.label(crate::ds::text::small(i18n.t("backups-hint").as_ref(), &t).color(t.faint));
        action
    }

    fn bundle_tab(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        use crate::ds::surfaces::Section;
        use crate::ds::widgets::{Button, ButtonKind, Checkbox};
        let t = crate::ds::tokens(ui.ctx());
        let mut action = None;
        // rows like every other tab: label and help left, the control right (1.2.1)
        Section::new(&i18n.t("bundle-export")).show(ui, |ui| {
            let with = self.export_secrets;
            crate::ds::layout::row_with(
                ui,
                &i18n.t("bundle-include-credentials"),
                None,
                |ui| {
                    if with {
                        ui.label(
                            crate::ds::text::small(i18n.t("bundle-secrets-warning").as_ref(), &t)
                                .color(t.warn),
                        );
                        if !v.secure {
                            ui.label(
                                crate::ds::text::small(
                                    i18n.t("bundle-secrets-insecure").as_ref(),
                                    &t,
                                )
                                .color(t.dim),
                            );
                        }
                    }
                },
                |ui| {
                    crate::ds::widgets::Switch::new(&mut self.export_secrets).show(ui);
                },
            );
            Section::separator(ui);
            crate::ds::layout::row(
                ui,
                &i18n.t("bundle-export-row"),
                Some(&i18n.t("bundle-export-row-hint")),
                |ui| {
                    if Button::new(&i18n.t("bundle-export-button"))
                        .kind(ButtonKind::Secondary)
                        .icon(crate::ds::icon::Icon::Download)
                        .show(ui)
                        .clicked()
                    {
                        action = Some(SettingsAction::ExportBundle {
                            with_secrets: self.export_secrets,
                        });
                    }
                },
            );
        });
        ui.add_space(t.space[4]);
        Section::new(&i18n.t("bundle-import")).show(ui, |ui| match v.bundle_preview {
            None => {
                crate::ds::layout::row(
                    ui,
                    &i18n.t("bundle-import-row"),
                    Some(&i18n.t("bundle-import-row-hint")),
                    |ui| {
                        if Button::new(&i18n.t("bundle-import-button"))
                            .kind(ButtonKind::Secondary)
                            .icon(crate::ds::icon::Icon::Upload)
                            .show(ui)
                            .clicked()
                        {
                            action = Some(SettingsAction::ImportBundle);
                        }
                    },
                );
            }
            Some(d) => {
                let mut args = crate::FluentArgs::new();
                args.set("version", d.app_version.to_string());
                ui.label(crate::ds::text::body(
                    i18n.t_args("bundle-from-version", Some(&args)).as_ref(),
                    &t,
                ));
                let list = |ui: &mut egui::Ui, key: &str, items: &[Box<str>]| {
                    if !items.is_empty() {
                        ui.label(crate::ds::text::eyebrow(i18n.t(key).as_ref(), &t));
                        for it in items {
                            ui.label(crate::ds::text::mono(format!("· {it}"), &t));
                        }
                    }
                };
                list(ui, "bundle-houses-new", &d.houses_new);
                list(ui, "bundle-themes-new", &d.themes_new);
                list(ui, "bundle-themes-kept", &d.themes_kept);
                list(ui, "bundle-config-changes", &d.config_changes);
                if d.has_credentials {
                    Checkbox::new(
                        &mut self.import_secrets,
                        &i18n.t("bundle-include-credentials"),
                    )
                    .show(ui);
                    if self.import_secrets && !v.secure {
                        ui.label(
                            crate::ds::text::small(i18n.t("bundle-secrets-insecure").as_ref(), &t)
                                .color(t.dim),
                        );
                    }
                }
                ui.horizontal(|ui| {
                    if Button::new(&i18n.t("bundle-apply"))
                        .kind(ButtonKind::Primary)
                        .show(ui)
                        .clicked()
                    {
                        action = Some(SettingsAction::ApplyBundle {
                            with_secrets: d.has_credentials && self.import_secrets,
                        });
                    }
                    if Button::new(&i18n.t("editor-cancel"))
                        .kind(ButtonKind::Ghost)
                        .show(ui)
                        .clicked()
                    {
                        action = Some(SettingsAction::CancelBundle);
                    }
                });
            }
        });
        if let Some((ok, notes)) = v.bundle_result {
            ui.add_space(t.space[2]);
            let color = if *ok { t.text } else { t.alert };
            for n in notes {
                ui.label(crate::ds::text::small(i18n.notice(n), &t).color(color));
            }
        }
        action
    }

    /// Save, restart and the error: under the scrolled form, always visible.
    fn device_footer(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        let mut action = None;
        let d = self.draft.as_ref()?;
        let mut candidate = d.clone();
        let night = parse_night(&self.night_text);
        if let Ok(n) = night {
            candidate.kiosk.night = n;
        }
        let changed = self.stored.as_ref() != Some(&candidate);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(changed, egui::Button::new(i18n.t("settings-save")))
                .clicked()
            {
                // the same path as the save bar: field edits, not the whole layer (Q-UI-2)
                action = self.save_candidate();
            }
            if self.restart_needed
                && v.info.restart_supported
                && ui.button(i18n.t("settings-restart")).clicked()
            {
                action = Some(SettingsAction::Restart);
            }
        });
        if self.restart_needed {
            ui.weak(i18n.t("settings-restart-needed"));
        }
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().error_fg_color, i18n.t(e.key()));
        }
        action
    }
}

/// After a frame of a profile form (P10.5.2, P10.5.3): a changed control makes its field an
/// own value; `picked` is the field whose "Use default" was clicked, with the profile it
/// inherits from.
fn track_inherit(
    before: &DeviceSettings,
    night_before: &str,
    d: &mut DeviceSettings,
    night_text: &mut String,
    inherit: &mut BTreeSet<FieldKey>,
    picked: Option<(FieldKey, &floorlight_protocol::ProfileView)>,
) {
    use crate::app::profile::{MANAGED, set_inherited, value_of};
    for key in MANAGED {
        let changed = if key == FieldKey::KioskNight {
            night_text != night_before
        } else {
            value_of(before, key) != value_of(d, key)
        };
        if changed {
            inherit.remove(&key);
        }
    }
    if let Some((key, view)) = picked {
        inherit.insert(key);
        set_inherited(d, view, key);
        if key == FieldKey::KioskNight {
            *night_text = format_night(d.kiosk.night);
        }
    }
}

/// The admin actions on an opened device (P10.5.4, design §4.5).
#[derive(Default)]
struct OtherActions {
    /// The new name being typed.
    rename: String,
    copy_menu: bool,
    confirm_reset: bool,
    confirm_remove: bool,
}

impl OtherActions {
    /// The actions card on top of an opened device (design §4.5): name, copy from,
    /// identify and reload, each a settings row with its control on the right.
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        key: floorlight_protocol::DeviceKey,
        entry: Option<&floorlight_protocol::ProfileEntry>,
        list: &[floorlight_protocol::ProfileEntry],
    ) -> Option<SettingsAction> {
        use crate::ds::icon::Icon;
        use crate::ds::layout::row;
        use crate::ds::surfaces::Section;
        use crate::ds::widgets::{Button, ButtonKind, ButtonSize, TextField};
        use floorlight_protocol::DeviceActionKind as A;
        let mut picked: Option<A> = None;
        let button = |ui: &mut egui::Ui, label: &str, icon: Icon| {
            Button::new(&i18n.t(label))
                .icon(icon)
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::M)
                .show(ui)
                .clicked()
        };
        Section::new(&i18n.t("devices-actions")).show(ui, |ui| {
            row(
                ui,
                &i18n.t("devices-rename"),
                Some(&i18n.t("devices-rename-hint")),
                |ui| {
                    // the button stands right of the field: on a wide row the control
                    // is laid out right to left, on a narrow one left to right
                    let rtl = ui.layout().prefer_right_to_left();
                    if !rtl {
                        TextField::new(&mut self.rename)
                            .width(crate::ds::layout::FIELD_W)
                            .show(ui);
                    }
                    let name = self.rename.trim().to_owned();
                    let changed = !name.is_empty() && entry.is_none_or(|e| *e.name != *name);
                    let clicked = ui
                        .add_enabled_ui(changed, |ui| {
                            Button::new(&i18n.t("devices-rename-do"))
                                .kind(ButtonKind::Secondary)
                                .size(ButtonSize::M)
                                .show(ui)
                                .clicked()
                        })
                        .inner;
                    if clicked {
                        picked = Some(A::Rename(name.as_str().into()));
                    }
                    if rtl {
                        TextField::new(&mut self.rename)
                            .width(crate::ds::layout::FIELD_W)
                            .show(ui);
                    }
                },
            );
            // Copy from …: another device's own values (not its name, room or locks)
            let others: Vec<&floorlight_protocol::ProfileEntry> =
                list.iter().filter(|e| e.key != key).collect();
            if !others.is_empty() {
                Section::separator(ui);
                row(
                    ui,
                    &i18n.t("devices-copy-from-label"),
                    Some(&i18n.t("devices-copy-from-hint")),
                    |ui| {
                        let mut names = vec![i18n.t("devices-copy-from").into_owned()];
                        names.extend(others.iter().map(|e| e.name.to_string()));
                        if let Some(i) = select_menu(
                            ui,
                            "devices-copy-from",
                            &names[0],
                            &names,
                            &mut self.copy_menu,
                        ) && i > 0
                        {
                            picked = Some(A::CopyFrom(others[i - 1].key));
                        }
                    },
                );
            }
            Section::separator(ui);
            row(
                ui,
                &i18n.t("devices-identify-label"),
                Some(&i18n.t("devices-identify-hint")),
                |ui| {
                    if button(ui, "devices-identify", Icon::Eye) {
                        picked = Some(A::Identify);
                    }
                },
            );
            Section::separator(ui);
            row(
                ui,
                &i18n.t("devices-reload-label"),
                Some(&i18n.t("devices-reload-hint")),
                |ui| {
                    if button(ui, "devices-reload", Icon::RotateCcw) {
                        picked = Some(A::Reload);
                    }
                },
            );
        });
        picked.map(|action| SettingsAction::DeviceAction {
            target: key,
            action,
        })
    }

    /// The card under the form: reset to the defaults and remove, both confirmed.
    fn danger(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        key: floorlight_protocol::DeviceKey,
    ) -> Option<SettingsAction> {
        use crate::ds::icon::Icon;
        use crate::ds::layout::row;
        use crate::ds::surfaces::Section;
        use floorlight_protocol::DeviceActionKind as A;
        let mut picked: Option<A> = None;
        Section::new(&i18n.t("devices-danger")).show(ui, |ui| {
            row(
                ui,
                &i18n.t("settings-reset-defaults"),
                Some(&i18n.t("devices-reset-hint")),
                |ui| {
                    if confirm_button(
                        ui,
                        i18n,
                        &mut self.confirm_reset,
                        &i18n.t("devices-reset"),
                        &i18n.t("devices-reset-confirm"),
                        Icon::RotateCcw,
                    ) {
                        picked = Some(A::Reset);
                    }
                },
            );
            Section::separator(ui);
            row(
                ui,
                &i18n.t("devices-remove-device"),
                Some(&i18n.t("devices-remove-hint")),
                |ui| {
                    if confirm_button(
                        ui,
                        i18n,
                        &mut self.confirm_remove,
                        &i18n.t("devices-remove"),
                        &i18n.t("devices-remove-confirm"),
                        Icon::Trash2,
                    ) {
                        picked = Some(A::Remove);
                    }
                },
            );
        });
        picked.map(|action| SettingsAction::DeviceAction {
            target: key,
            action,
        })
    }
}

/// A button that asks first: `ask` opens `really` (danger) and Cancel; `true` once confirmed.
fn confirm_button(
    ui: &mut egui::Ui,
    i18n: &I18n,
    open: &mut bool,
    ask: &str,
    really: &str,
    icon: crate::ds::icon::Icon,
) -> bool {
    use crate::ds::widgets::{Button, ButtonKind, ButtonSize};
    if !*open {
        if Button::new(ask)
            .icon(icon)
            .kind(ButtonKind::Secondary)
            .size(ButtonSize::M)
            .show(ui)
            .clicked()
        {
            *open = true;
        }
        return false;
    }
    let mut yes = false;
    if Button::new(really)
        .kind(ButtonKind::Danger)
        .size(ButtonSize::M)
        .show(ui)
        .clicked()
    {
        *open = false;
        yes = true;
    }
    if Button::new(&i18n.t("editor-cancel"))
        .kind(ButtonKind::Ghost)
        .size(ButtonSize::M)
        .show(ui)
        .clicked()
    {
        *open = false;
    }
    yes
}

/// A form over one profile (P10.5.3, P10.5.4): the admin defaults or another device's
/// profile. Its "Default (…)" values come from the view's default layer, so the defaults
/// are held as a view whose own layer is the defaults and whose default layer is empty.
#[derive(Default)]
struct ProfileForm {
    /// The latest profile the form edits.
    view: Option<floorlight_protocol::ProfileView>,
    draft: Option<DeviceSettings>,
    stored: Option<DeviceSettings>,
    night_text: String,
    /// The fields that follow the default, in the draft and as stored.
    inherit: BTreeSet<FieldKey>,
    stored_inherit: BTreeSet<FieldKey>,
    /// The admin locks (another device's form only), in the draft and as stored.
    locks: BTreeSet<FieldKey>,
    stored_locks: BTreeSet<FieldKey>,
    /// Locks act on this device. Not on the hub's own display: it writes as an admin,
    /// which no lock binds (review M6).
    lockable: bool,
    error: Option<SettingsError>,
    menus: FormMenus,
}

/// What saving a [`ProfileForm`] gives.
struct ProfileSave {
    /// The own layer with the form's edits on top of the latest one.
    own: floorlight_protocol::Profile,
    /// A value changed (else only the locks did).
    values: bool,
    /// The new locks, if they changed.
    locks: Option<BTreeSet<FieldKey>>,
}

impl ProfileForm {
    /// The defaults `p` as the view a [`ProfileForm`] edits.
    fn defaults_view(p: &floorlight_protocol::Profile) -> floorlight_protocol::ProfileView {
        floorlight_protocol::ProfileView {
            own: floorlight_protocol::Profile {
                values: p.values.clone(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Takes the latest profile; a clean form follows it, a dirty one keeps its edits and
    /// saves them onto the latest profile.
    fn set_view(&mut self, view: Option<floorlight_protocol::ProfileView>) {
        if view == self.view {
            return;
        }
        let clean = !self.is_dirty();
        self.view = view;
        if clean || self.draft.is_none() {
            self.reload();
        }
    }

    /// The form as the profile is now.
    fn reload(&mut self) {
        let Some(view) = self.view.as_ref() else {
            *self = Self::default();
            return;
        };
        let s = crate::app::profile::resolve(&DeviceSettings::default(), view);
        self.night_text = format_night(s.kiosk.night);
        self.draft = Some(s.clone());
        self.stored = Some(s);
        self.inherit = crate::app::profile::inheriting(view);
        self.stored_inherit = self.inherit.clone();
        self.locks = view.own.locks.clone();
        self.stored_locks = self.locks.clone();
        self.error = None;
    }

    fn is_dirty(&self) -> bool {
        let Some(d) = self.draft.as_ref() else {
            return false;
        };
        if self.inherit != self.stored_inherit || self.locks != self.stored_locks {
            return true;
        }
        let Ok(night) = parse_night(&self.night_text) else {
            return true;
        };
        let mut candidate = d.clone();
        candidate.kiosk.night = night;
        self.stored.as_ref() != Some(&candidate)
    }

    fn discard(&mut self) {
        if let Some(s) = self.stored.clone() {
            self.night_text = format_night(s.kiosk.night);
            self.draft = Some(s);
        }
        self.inherit = self.stored_inherit.clone();
        self.locks = self.stored_locks.clone();
        self.error = None;
    }

    /// The edits to send: the latest own layer with this form's changes on top, so fields
    /// the form does not show (and edits made meanwhile) are kept. `None` (and the form
    /// says why) while it is invalid.
    fn save(&mut self) -> Option<ProfileSave> {
        use crate::app::profile::{apply_edits, field_edits};
        let (Some(view), Some(stored)) = (self.view.as_ref(), self.stored.as_ref()) else {
            return None;
        };
        let mut candidate = self.draft.clone()?;
        if let Err(e) = parse_night(&self.night_text).and_then(|n| {
            candidate.kiosk.night = n;
            candidate.validate()
        }) {
            self.error = Some(e);
            return None;
        }
        let edits = field_edits(stored, &self.stored_inherit, &candidate, &self.inherit);
        let own = apply_edits(view, &edits);
        let locks = (self.locks != self.stored_locks).then(|| self.locks.clone());
        self.stored = Some(candidate.clone());
        self.draft = Some(candidate);
        self.stored_inherit = self.inherit.clone();
        self.stored_locks = self.locks.clone();
        self.error = None;
        Some(ProfileSave {
            own,
            values: !edits.is_empty(),
            locks,
        })
    }

    /// Draws the form's sections; `kind` is [`FormKind::Other`] (with a lock per field) or
    /// [`FormKind::Defaults`].
    fn show(&mut self, ui: &mut egui::Ui, i18n: &I18n, v: &SettingsView<'_>, kind: FormKind) {
        let t = crate::ds::tokens(ui.ctx());
        if let Some(e) = self.error {
            crate::ds::surfaces::Banner::new(
                crate::ds::surfaces::BannerKind::Alert,
                i18n.t(e.key()).as_ref(),
            )
            .show(ui);
            ui.add_space(t.space[2]);
        }
        let (Some(d), Some(view)) = (self.draft.as_mut(), self.view.as_ref()) else {
            ui.label(i18n.t("devices-loading"));
            return;
        };
        let defaults = default_texts(Some(view), i18n, v);
        let (locked, use_default) = (i18n.t("field-locked"), i18n.t("field-use-default"));
        let (lock, lock_on) = (i18n.t("field-lock"), i18n.t("field-lock-on"));
        let before = d.clone();
        let night_before = self.night_text.clone();
        let mut fx = Fields {
            inherit: &self.inherit,
            locks: &self.locks,
            admin: true,
            defaults: &defaults,
            locked: &locked,
            use_default: &use_default,
            picked: None,
            lock_toggle: (kind == FormKind::Other && self.lockable).then_some((&*lock, &*lock_on)),
            toggled: None,
        };
        form_sections(
            ui,
            i18n,
            v,
            d,
            &mut self.night_text,
            &mut fx,
            &mut self.menus,
            kind,
        );
        let (picked, toggled) = (fx.picked, fx.toggled);
        track_inherit(
            &before,
            &night_before,
            d,
            &mut self.night_text,
            &mut self.inherit,
            picked.map(|k| (k, view)),
        );
        if let Some(key) = toggled
            && !self.locks.remove(&key)
        {
            self.locks.insert(key);
        }
    }
}

/// The devices' fields menus that stay open across frames.
#[derive(Default)]
struct FormMenus {
    view: bool,
    theme_dark: bool,
    theme_light: bool,
    media_pin: bool,
    room: bool,
    speaker: bool,
    /// "Test announcement" was clicked this frame (P10.6.5).
    test_announce: bool,
}

/// Which profile a form edits (P10.5.2–P10.5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormKind {
    /// This device: every field, plus the local start settings and the keyring.
    This,
    /// Another device (an admin in the Devices tab): no local settings, no name (renamed
    /// through the action), every quality.
    Other,
    /// The admin defaults: no device-only field.
    Defaults,
}

/// The sections of the device form (P10.5.2) and of the Defaults tab (P10.5.3): with
/// [`FormKind::Defaults`] the device-only fields (quality, the per-house default view, the keyring,
/// the start settings and the name) are left out.
#[expect(
    clippy::too_many_arguments,
    reason = "the form's parts are borrowed from different owners (panel, defaults form)"
)]
fn form_sections(
    ui: &mut egui::Ui,
    i18n: &I18n,
    v: &SettingsView<'_>,
    d: &mut DeviceSettings,
    night_text: &mut String,
    fx: &mut Fields<'_>,
    menus: &mut FormMenus,
    kind: FormKind,
) {
    let device = kind != FormKind::Defaults;
    use crate::ds::layout::row;
    use crate::ds::surfaces::Section;
    use crate::ds::widgets::{Segmented, Slider, Stepper, Switch, TextField};
    let t = crate::ds::tokens(ui.ctx());
    // --- Display
    Section::new(&i18n.t("settings-section-display")).show(ui, |ui| {
        let system = i18n.t("settings-language-system");
        let mut lang = match d.language.as_deref() {
            Some("de") => 1usize,
            Some(_) => 2,
            None => 0,
        };
        fx.row(
            ui,
            FieldKey::Language,
            &i18n.t("settings-language"),
            Some(&i18n.t("settings-language-hint")),
            |ui| {
                let opts = [(0usize, system.as_ref()), (1, "Deutsch"), (2, "English")];
                if Segmented::new("set-lang", &mut lang, &opts)
                    .show(ui)
                    .changed()
                {
                    d.language = match lang {
                        1 => Some("de".into()),
                        2 => Some("en".into()),
                        _ => None,
                    };
                }
            },
        );
        Section::separator(ui);
        if device {
            fx.row(
                ui,
                FieldKey::Quality,
                &i18n.t("settings-quality"),
                Some(&i18n.t("settings-quality-hint")),
                |ui| {
                    let choices = if kind == FormKind::This {
                        quality_choices(cfg!(target_arch = "wasm32"), v.kiosk)
                    } else {
                        quality_choices(false, false)
                    };
                    let labels: Vec<String> = choices
                        .iter()
                        .map(|q| {
                            i18n.t(&format!("settings-quality-{}", q.as_str()))
                                .into_owned()
                        })
                        .collect();
                    let opts: Vec<(floorlight_render::Quality, &str)> = choices
                        .iter()
                        .zip(&labels)
                        .map(|(q, l)| (*q, l.as_str()))
                        .collect();
                    Segmented::new("set-quality", &mut d.prefs.quality, &opts).show(ui);
                },
            );
            Section::separator(ui);
        }
        fx.row(
            ui,
            FieldKey::UiScale,
            &i18n.t("settings-ui-scale"),
            Some(&i18n.t("settings-ui-scale-hint")),
            |ui| {
                use crate::app::settings::UiScale;
                let pct = |x: f32| format!("{x:.0} %");
                let mut x = f32::from(d.ui_scale.pct());
                let range = f32::from(UiScale::MIN)..=f32::from(UiScale::MAX);
                if Stepper::new(&mut x, f32::from(UiScale::STEP), range, &pct)
                    .show(ui)
                    .changed()
                {
                    d.ui_scale = UiScale::new(x.round() as u16);
                }
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::MarkerDensity,
            &i18n.t("settings-markers"),
            Some(&i18n.t("settings-markers-hint")),
            |ui| {
                let labels = [
                    i18n.t(density_key(MarkerDensity::All)),
                    i18n.t(density_key(MarkerDensity::Important)),
                    i18n.t(density_key(MarkerDensity::None)),
                ];
                let opts = [
                    (MarkerDensity::All, labels[0].as_ref()),
                    (MarkerDensity::Important, labels[1].as_ref()),
                    (MarkerDensity::None, labels[2].as_ref()),
                ];
                Segmented::new("set-markers", &mut d.prefs.marker_density, &opts).show(ui);
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::AlertShow,
            &i18n.t("settings-alert-show"),
            Some(&i18n.t("settings-alert-show-hint")),
            |ui| {
                use crate::alerts_ui::AlertShow;
                let labels = [
                    i18n.t("settings-alert-show-all"),
                    i18n.t("settings-alert-show-warning"),
                    i18n.t("settings-alert-show-none"),
                ];
                let opts = [
                    (AlertShow::All, labels[0].as_ref()),
                    (AlertShow::WarningUp, labels[1].as_ref()),
                    (AlertShow::None, labels[2].as_ref()),
                ];
                Segmented::new("set-alert-show", &mut d.alert_show, &opts).show(ui);
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::RoomLabelDist,
            &i18n.t("settings-label-distance"),
            Some(&i18n.t("settings-label-distance-hint")),
            |ui| {
                let (lo, hi) = crate::app::host::ROOM_LABEL_DIST_RANGE_M;
                Slider::new(&mut d.prefs.room_label_dist_m, lo..=hi)
                    .suffix(" m")
                    .width(crate::ds::layout::FIELD_W)
                    .show(ui);
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::Motion,
            &i18n.t("settings-motion"),
            Some(&i18n.t("settings-motion-hint")),
            |ui| {
                use crate::ds::MotionMode;
                let labels = [
                    i18n.t("settings-motion-subtle"),
                    i18n.t("settings-motion-expressive"),
                    i18n.t("settings-motion-reduced"),
                ];
                let opts = [
                    (MotionMode::Subtle, labels[0].as_ref()),
                    (MotionMode::Expressive, labels[1].as_ref()),
                    (MotionMode::Reduced, labels[2].as_ref()),
                ];
                Segmented::new("set-motion", &mut d.prefs.motion, &opts).show(ui);
            },
        );
        if device {
            Section::separator(ui);
            fx.row(
                ui,
                FieldKey::DefaultView,
                &i18n.t("settings-default-view"),
                Some(&i18n.t("settings-default-view-hint")),
                |ui| {
                    let home = i18n.t("settings-default-view-home").into_owned();
                    let current = d.default_view.clone().unwrap_or_else(|| home.clone());
                    let mut names: Vec<String> = vec![home.clone()];
                    names.extend(v.views.iter().cloned());
                    if let Some(i) =
                        select_menu(ui, "set-default-view", &current, &names, &mut menus.view)
                    {
                        d.default_view = (i > 0).then(|| names[i].clone());
                    }
                },
            );
            Section::separator(ui);
            fx.row(
                ui,
                FieldKey::LocationRoom,
                &i18n.t("settings-location-room"),
                Some(&i18n.t("settings-location-room-hint")),
                |ui| {
                    let none = i18n.t("settings-location-room-none").into_owned();
                    let mut names: Vec<String> = vec![none];
                    names.extend(v.rooms.iter().map(|(_, n)| n.clone()));
                    let at = d
                        .location_room
                        .as_deref()
                        .and_then(|id| v.rooms.iter().position(|(r, _)| r == id))
                        .map_or(0, |i| i + 1);
                    if let Some(i) =
                        select_menu(ui, "set-location-room", &names[at], &names, &mut menus.room)
                    {
                        d.location_room = (i > 0).then(|| v.rooms[i - 1].0.clone());
                    }
                },
            );
            if v.floors.len() > 1 {
                Section::separator(ui);
                fx.row(
                    ui,
                    FieldKey::HiddenFloors,
                    &i18n.t("settings-hidden-floors"),
                    Some(&i18n.t("settings-hidden-hint")),
                    |ui| id_checks(ui, v.floors, &mut d.hidden_floors),
                );
            }
            Section::separator(ui);
            fx.row(
                ui,
                FieldKey::HiddenRooms,
                &i18n.t("settings-hidden-rooms"),
                Some(&i18n.t("settings-hidden-hint")),
                |ui| id_checks(ui, v.rooms, &mut d.hidden_rooms),
            );
        }
    });
    ui.add_space(t.space[4]);

    // --- Theme (design §1, review I3): the rail's choice as rows with default and lock;
    // the defaults of every device stay in the Hub tab (owner, 2026-12-05)
    if device {
        theme_section(ui, i18n, v, d, fx, menus);
        ui.add_space(t.space[4]);
    }

    // --- Input & security
    Section::new(&i18n.t("settings-section-input")).show(ui, |ui| {
        fx.row(
            ui,
            FieldKey::Osk,
            &i18n.t("settings-osk"),
            Some(&i18n.t("settings-osk-hint")),
            |ui| {
                let labels = [
                    i18n.t(osk_key(OskMode::Auto)),
                    i18n.t(osk_key(OskMode::Always)),
                    i18n.t(osk_key(OskMode::Never)),
                ];
                let opts = [
                    (OskMode::Auto, labels[0].as_ref()),
                    (OskMode::Always, labels[1].as_ref()),
                    (OskMode::Never, labels[2].as_ref()),
                ];
                Segmented::new("set-osk", &mut d.osk, &opts).show(ui);
            },
        );
        if kind == FormKind::This && v.info.keyring {
            Section::separator(ui);
            row(
                ui,
                &i18n.t("settings-keyring"),
                Some(&i18n.t("settings-keyring-hint")),
                |ui| {
                    Switch::new(&mut d.keyring).show(ui);
                },
            );
        }
    });
    ui.add_space(t.space[4]);

    // --- Bottom bars (P8.11.1, design §11.4)
    Section::new(&i18n.t("settings-bottom-bars")).show(ui, |ui| {
        fx.row(
            ui,
            FieldKey::MediaShow,
            &i18n.t("settings-media-bar"),
            Some(&i18n.t("settings-media-bar-hint")),
            |ui| {
                Switch::new(&mut d.media.show).show(ui);
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::Quick,
            &i18n.t("settings-quick"),
            Some(&i18n.t("settings-quick-hint")),
            |ui| {
                use crate::quick_bar::QuickChoice;
                let mut pick = match d.quick {
                    QuickChoice::Hub => 0u8,
                    QuickChoice::Hidden => 1,
                    QuickChoice::List(_) => 2,
                };
                let labels = [
                    i18n.t("settings-quick-hub"),
                    i18n.t("settings-quick-hidden"),
                    i18n.t("settings-quick-own"),
                ];
                let opts = [
                    (0u8, labels[0].as_ref()),
                    (1, labels[1].as_ref()),
                    (2, labels[2].as_ref()),
                ];
                if Segmented::new("set-quick", &mut pick, &opts)
                    .show(ui)
                    .changed()
                {
                    d.quick = match pick {
                        0 => QuickChoice::Hub,
                        1 => QuickChoice::Hidden,
                        _ => QuickChoice::List(Vec::new()),
                    };
                }
            },
        );
        if let crate::quick_bar::QuickChoice::List(list) = &mut d.quick {
            crate::quick_bar::list_editor(ui, "device", list, v.quick, i18n);
        }
        if d.media.show && !v.players.is_empty() {
            Section::separator(ui);
            let auto = i18n.t("settings-media-pin-auto").into_owned();
            let names: Vec<String> = std::iter::once(auto)
                .chain(v.players.iter().map(|(_, n)| n.clone()))
                .collect();
            let at = d
                .media
                .pin
                .as_ref()
                .and_then(|p| v.players.iter().position(|(e, _)| e == p))
                .map_or(0, |i| i + 1);
            fx.row(
                ui,
                FieldKey::MediaPin,
                &i18n.t("settings-media-pin"),
                Some(&i18n.t("settings-media-pin-hint")),
                |ui| {
                    if let Some(i) = select_menu(
                        ui,
                        "set-media-pin",
                        &names[at],
                        &names,
                        &mut menus.media_pin,
                    ) {
                        d.media.pin = (i > 0).then(|| v.players[i - 1].0.clone());
                    }
                },
            );
        }
    });
    ui.add_space(t.space[4]);

    // --- Announcements (P10.6.5): the core host speaks new alerts; only with a hub's
    // profile (a device without one has no core host that reads them)
    if kind != FormKind::This || !fx.defaults.is_empty() {
        announce_section(ui, i18n, v, d, fx, menus, kind);
        ui.add_space(t.space[4]);
    }

    if kind == FormKind::This {
        // --- Start
        Section::new(&i18n.t("settings-startup")).show(ui, |ui| {
            if v.info.restart_supported {
                row(
                    ui,
                    &i18n.t("settings-startup-role"),
                    Some(&i18n.t("settings-restart-needed")),
                    |ui| {
                        let roles = [
                            ProcessRole::Standalone,
                            ProcessRole::HubApp,
                            ProcessRole::Hub,
                            ProcessRole::Client,
                        ];
                        let labels: Vec<String> =
                            roles.iter().map(|r| i18n.t(r.key()).into_owned()).collect();
                        let opts: Vec<(ProcessRole, &str)> = roles
                            .iter()
                            .copied()
                            .zip(labels.iter().map(String::as_str))
                            .collect();
                        let mut role = d.startup_role.unwrap_or_default();
                        if Segmented::new("set-role", &mut role, &opts)
                            .show(ui)
                            .changed()
                        {
                            d.startup_role = Some(role);
                        }
                    },
                );
                if d.startup_role == Some(ProcessRole::Client) {
                    Section::separator(ui);
                    row(ui, &i18n.t("settings-startup-hub"), None, |ui| {
                        let mut text = d.startup_hub.clone().unwrap_or_default();
                        if TextField::new(&mut text)
                            .mono()
                            .placeholder("server:7420") // i18n-ok: an example value
                            .width(crate::ds::layout::FIELD_W)
                            .show(ui)
                            .changed()
                        {
                            d.startup_hub =
                                (!text.trim().is_empty()).then(|| text.trim().to_owned());
                        }
                    });
                }
                Section::separator(ui);
            }
            fx.row(
                ui,
                FieldKey::Name,
                &i18n.t("settings-device-name"),
                Some(&i18n.t("settings-device-name-hint")),
                |ui| {
                    let mut text = d.device_name.clone().unwrap_or_default();
                    if TextField::new(&mut text)
                        .placeholder(&v.info.hostname)
                        .width(crate::ds::layout::FIELD_W)
                        .show(ui)
                        .changed()
                    {
                        d.device_name = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                    }
                },
            );
        });
        ui.add_space(t.space[4]);
    }
    // --- Kiosk
    Section::new(&i18n.t("settings-kiosk")).show(ui, |ui| {
        let secs = |v: f32| format!("{v:.0} s");
        fx.row(
            ui,
            FieldKey::KioskIdleHome,
            &i18n.t("settings-kiosk-home"),
            None,
            |ui| {
                let mut x = d.kiosk.idle_home_s as f32;
                if Stepper::new(&mut x, 10.0, 10.0..=3600.0, &secs)
                    .show(ui)
                    .changed()
                {
                    d.kiosk.idle_home_s = x.round() as u32;
                }
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::KioskDim,
            &i18n.t("settings-kiosk-dim"),
            None,
            |ui| {
                let mut x = d.kiosk.dim_s as f32;
                if Stepper::new(&mut x, 10.0, 20.0..=7200.0, &secs)
                    .show(ui)
                    .changed()
                {
                    d.kiosk.dim_s = x.round() as u32;
                }
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::KioskDimLevel,
            &i18n.t("settings-kiosk-dim-level"),
            None,
            |ui| {
                let mut pct = (d.kiosk.dim_level * 100.0).round();
                if Slider::new(&mut pct, 5.0..=100.0)
                    .suffix(" %")
                    .width(crate::ds::layout::FIELD_W)
                    .show(ui)
                    .changed()
                {
                    d.kiosk.dim_level = pct / 100.0;
                }
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::KioskNight,
            &i18n.t("settings-kiosk-night"),
            Some(&i18n.t("settings-kiosk-night-hint")),
            |ui| {
                TextField::new(night_text)
                    .mono()
                    .placeholder("22:00-06:00")
                    .width(crate::ds::layout::FIELD_W)
                    .show(ui);
            },
        );
        Section::separator(ui);
        // the screensaver orbit (1.3): 0 on the stepper is off
        let off = i18n.t("settings-kiosk-orbit-off");
        let orbit_txt = |v: f32| {
            if v < 10.0 {
                off.to_string()
            } else {
                format!("{v:.0} s")
            }
        };
        fx.row(
            ui,
            FieldKey::KioskOrbit,
            &i18n.t("settings-kiosk-orbit"),
            Some(&i18n.t("settings-kiosk-orbit-hint")),
            |ui| {
                let mut x = d.kiosk.orbit_s.unwrap_or(0) as f32;
                if Stepper::new(&mut x, 10.0, 0.0..=3600.0, &orbit_txt)
                    .show(ui)
                    .changed()
                {
                    let s = x.round() as u32;
                    d.kiosk.orbit_s = (s >= 10).then_some(s);
                }
            },
        );
    });
}

/// The theme rows of a device form: mode, dark theme, light theme. A theme of the other
/// base or one the hub no longer has is not offered; an empty choice shows the first one.
fn theme_section(
    ui: &mut egui::Ui,
    i18n: &I18n,
    v: &SettingsView<'_>,
    d: &mut DeviceSettings,
    fx: &mut Fields<'_>,
    menus: &mut FormMenus,
) {
    use crate::ds::surfaces::Section;
    use crate::ds::widgets::Segmented;
    use crate::panels::hub_settings::mode_key;
    use floorlight_protocol::theme::ThemeMode;
    Section::new(&i18n.t("hub-settings-section-themes")).show(ui, |ui| {
        fx.row(
            ui,
            FieldKey::ThemeMode,
            &i18n.t("hub-settings-theme-mode"),
            Some(&i18n.t("hub-settings-theme-mode-hint")),
            |ui| {
                let labels = [ThemeMode::Auto, ThemeMode::Dark, ThemeMode::Light]
                    .map(|m| (m, i18n.t(mode_key(m)).into_owned()));
                let opts: Vec<(ThemeMode, &str)> =
                    labels.iter().map(|(m, l)| (*m, l.as_str())).collect();
                let mut mode = d.theme.mode.unwrap_or_default();
                if Segmented::new("set-theme-mode", &mut mode, &opts)
                    .show(ui)
                    .changed()
                {
                    d.theme.mode = Some(mode);
                }
            },
        );
        for (key, label, dark) in [
            (FieldKey::ThemeDark, "hub-settings-theme-dark", true),
            (FieldKey::ThemeLight, "hub-settings-theme-light", false),
        ] {
            Section::separator(ui);
            fx.row(ui, key, &i18n.t(label), None, |ui| {
                let names: Vec<String> = v
                    .themes
                    .iter()
                    .filter(|p| p.dark == dark)
                    .map(|p| p.name.to_string())
                    .collect();
                let (pick, open) = if dark {
                    (&mut d.theme.dark, &mut menus.theme_dark)
                } else {
                    (&mut d.theme.light, &mut menus.theme_light)
                };
                let Some(first) = names.first() else {
                    ui.label(crate::ds::text::mono("–", &crate::ds::tokens(ui.ctx())));
                    return;
                };
                let current = pick
                    .as_ref()
                    .filter(|n| names.contains(n))
                    .unwrap_or(first)
                    .clone();
                let id = if dark {
                    "set-theme-dark"
                } else {
                    "set-theme-light"
                };
                if let Some(i) = select_menu(ui, id, &current, &names, open) {
                    *pick = Some(names[i].clone());
                }
            });
        }
    });
}

/// The announcement fields (P10.6.5): on or off, the speaker, the least severe alert,
/// quiet hours (the kiosk night or an own window) and, on this device, a test.
fn announce_section(
    ui: &mut egui::Ui,
    i18n: &I18n,
    v: &SettingsView<'_>,
    d: &mut DeviceSettings,
    fx: &mut Fields<'_>,
    menus: &mut FormMenus,
    kind: FormKind,
) {
    use crate::app::settings::AnnounceMin;
    use crate::ds::surfaces::Section;
    use crate::ds::widgets::{Button, ButtonKind, Segmented, Stepper, Switch};
    Section::new(&i18n.t("settings-section-announce")).show(ui, |ui| {
        fx.row(
            ui,
            FieldKey::AnnounceMode,
            &i18n.t("settings-announce"),
            Some(&i18n.t("settings-announce-hint")),
            |ui| {
                Switch::new(&mut d.announce.on).show(ui);
            },
        );
        Section::separator(ui);
        let auto = i18n.t("settings-announce-speaker-auto").into_owned();
        let mut names: Vec<String> = std::iter::once(auto)
            .chain(v.players.iter().map(|(_, n)| n.clone()))
            .collect();
        let at = match &d.announce.speaker {
            None => 0,
            Some(id) => match v.players.iter().position(|(e, _)| e.id.as_str() == id) {
                Some(i) => i + 1,
                None => {
                    // a player HA does not list (yet): keep it selectable
                    names.push(id.clone());
                    names.len() - 1
                }
            },
        };
        fx.row(
            ui,
            FieldKey::AnnounceSpeaker,
            &i18n.t("settings-announce-speaker"),
            Some(&i18n.t("settings-announce-speaker-hint")),
            |ui| {
                if let Some(i) = select_menu(
                    ui,
                    "set-announce-speaker",
                    &names[at],
                    &names,
                    &mut menus.speaker,
                ) {
                    d.announce.speaker = match i {
                        0 => None,
                        i if i <= v.players.len() => {
                            Some(v.players[i - 1].0.id.as_str().to_owned())
                        }
                        _ => d.announce.speaker.clone(),
                    };
                }
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::AnnounceMin,
            &i18n.t("settings-announce-min"),
            Some(&i18n.t("settings-announce-min-hint")),
            |ui| {
                let labels = [
                    i18n.t("settings-alert-show-all"),
                    i18n.t("settings-announce-min-warning"),
                    i18n.t("settings-announce-min-critical"),
                ];
                let opts = [
                    (AnnounceMin::All, labels[0].as_ref()),
                    (AnnounceMin::Warning, labels[1].as_ref()),
                    (AnnounceMin::Critical, labels[2].as_ref()),
                ];
                Segmented::new("set-announce-min", &mut d.announce.min, &opts).show(ui);
            },
        );
        Section::separator(ui);
        fx.row(
            ui,
            FieldKey::AnnounceQuiet,
            &i18n.t("settings-announce-quiet"),
            Some(&i18n.t("settings-announce-quiet-hint")),
            |ui| {
                let mut own = d.announce.quiet.is_some();
                let labels = [
                    i18n.t("settings-announce-quiet-night"),
                    i18n.t("settings-announce-quiet-own"),
                ];
                let opts = [(false, labels[0].as_ref()), (true, labels[1].as_ref())];
                if Segmented::new("set-announce-quiet", &mut own, &opts)
                    .show(ui)
                    .changed()
                {
                    d.announce.quiet = own.then_some((22 * 60, 7 * 60));
                }
                if let Some((a, b)) = d.announce.quiet.as_mut() {
                    let hm = |x: f32| {
                        let m = x.round() as u16;
                        format!("{:02}:{:02}", m / 60, m % 60)
                    };
                    for m in [a, b] {
                        let mut x = f32::from(*m);
                        if Stepper::new(&mut x, 30.0, 0.0..=1410.0, &hm)
                            .show(ui)
                            .changed()
                        {
                            *m = x.round() as u16;
                        }
                    }
                }
            },
        );
        if kind == FormKind::This && v.control {
            Section::separator(ui);
            let t = crate::ds::tokens(ui.ctx());
            crate::ds::layout::row_with(
                ui,
                &i18n.t("settings-announce-test"),
                Some(&i18n.t("settings-announce-test-hint")),
                |ui| {
                    let (text, color) = match v.announce_test {
                        None => return,
                        Some(AnnounceTest::Pending) => {
                            (i18n.t("settings-announce-test-pending").into_owned(), t.dim)
                        }
                        Some(AnnounceTest::Played) => {
                            (i18n.t("settings-announce-test-played").into_owned(), t.ok)
                        }
                        Some(AnnounceTest::Refused) => (
                            i18n.t("settings-announce-test-refused").into_owned(),
                            t.alert,
                        ),
                        Some(AnnounceTest::NoSpeaker) => (
                            i18n.t("settings-announce-test-no-speaker").into_owned(),
                            t.alert,
                        ),
                        Some(AnnounceTest::Failed(e)) => (
                            format!("{}: {e}", i18n.t("settings-announce-test-failed")),
                            t.alert,
                        ),
                    };
                    ui.label(crate::ds::text::small(&text, &t).color(color));
                },
                |ui| {
                    if Button::new(&i18n.t("settings-announce-test-button"))
                        .kind(ButtonKind::Secondary)
                        .icon(crate::ds::icon::Icon::Volume2)
                        .show(ui)
                        .clicked()
                    {
                        menus.test_announce = true;
                    }
                },
            );
        }
    });
}

/// One device-form row's profile state (P10.5.2): "Default (…)" while the field follows
/// the default, a lock an admin set, and the "Use default" link on an own value.
struct Fields<'a> {
    inherit: &'a BTreeSet<FieldKey>,
    locks: &'a BTreeSet<FieldKey>,
    admin: bool,
    /// "Default (…)" per field; empty without a profile (nothing to follow then).
    defaults: &'a BTreeMap<FieldKey, String>,
    locked: &'a str,
    use_default: &'a str,
    /// The field whose "Use default" was clicked this frame.
    picked: Option<FieldKey>,
    /// Another device's form (P10.5.4): a lock per field, labelled "Lock" / "Locked".
    lock_toggle: Option<(&'a str, &'a str)>,
    /// The field whose lock was clicked this frame.
    toggled: Option<FieldKey>,
}

impl Fields<'_> {
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        key: FieldKey,
        label: &str,
        help: Option<&str>,
        control: impl FnOnce(&mut egui::Ui),
    ) {
        let t = crate::ds::tokens(ui.ctx());
        let locked = self.locks.contains(&key);
        let read_only = locked && !self.admin;
        let default = self
            .inherit
            .contains(&key)
            .then(|| self.defaults.get(&key))
            .flatten();
        let can_use_default = !read_only
            && key.defaultable()
            && default.is_none()
            && self.defaults.contains_key(&key);
        let mut clicked = false;
        let mut toggled = false;
        let lock_toggle = self.lock_toggle;
        crate::ds::layout::row_with(
            ui,
            label,
            help,
            |ui| {
                // one meta line: the lock first, then where the value comes from
                if default.is_none() && lock_toggle.is_none() && !locked && !can_use_default {
                    return;
                }
                ui.add_space(t.space[0]);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = t.space[3];
                    let chip = |ui: &mut egui::Ui,
                                icon: crate::ds::icon::Icon,
                                text: &str,
                                c: egui::Color32,
                                sense: bool| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = t.space[1];
                            crate::ds::icon::inline(ui, icon, c);
                            let label = egui::Label::new(crate::ds::text::small(text, &t).color(c));
                            if sense {
                                ui.add(label.sense(egui::Sense::click()))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            } else {
                                ui.add(label);
                                false
                            }
                        })
                        .inner
                    };
                    if let Some((lock, lock_on)) = lock_toggle {
                        // another device's form: the admin locks or unlocks the field
                        toggled = if locked {
                            chip(ui, crate::ds::icon::Icon::Lock, lock_on, t.accent, true)
                        } else {
                            chip(ui, crate::ds::icon::Icon::LockOpen, lock, t.dim, true)
                        };
                    } else if locked {
                        chip(ui, crate::ds::icon::Icon::Lock, self.locked, t.dim, false);
                    }
                    if let Some(d) = default {
                        ui.label(
                            crate::ds::text::small(d.as_str(), &t)
                                .italics()
                                .color(t.faint),
                        );
                    }
                    if can_use_default
                        && ui
                            .add(
                                egui::Label::new(
                                    crate::ds::text::small(self.use_default, &t)
                                        .underline()
                                        .color(t.dim),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        clicked = true;
                    }
                });
            },
            |ui| {
                ui.add_enabled_ui(!read_only, |ui| {
                    if default.is_some() {
                        ui.multiply_opacity(0.6);
                    }
                    control(ui);
                });
            },
        );
        if clicked {
            self.picked = Some(key);
        }
        if toggled {
            self.toggled = Some(key);
        }
    }
}

/// "Default (…)" for every defaultable field, with the value it inherits from `view`
/// (P10.5.2); empty without a profile.
fn default_texts(
    view: Option<&floorlight_protocol::ProfileView>,
    i18n: &I18n,
    v: &SettingsView<'_>,
) -> BTreeMap<FieldKey, String> {
    use crate::app::profile::{MANAGED, apply_value, inherited_value};
    let Some(view) = view else {
        return BTreeMap::new();
    };
    MANAGED
        .into_iter()
        .filter(|k| k.defaultable())
        .filter_map(|key| {
            let mut probe = DeviceSettings::default();
            if let Some(text) = inherited_value(Some(view), key) {
                apply_value(&mut probe, key, &text);
            }
            let shown = shown_value(key, &probe, i18n, v)?;
            let mut args = crate::FluentArgs::new();
            args.set("value", shown);
            Some((key, i18n.t_args("field-default", Some(&args)).into_owned()))
        })
        .collect()
}

/// One checkbox per `(id, label)`; checked ids are in `ids` (hidden floors and rooms,
/// P10.6.3). Ids of other houses in `ids` stay untouched.
fn id_checks(ui: &mut egui::Ui, items: &[(String, String)], ids: &mut Vec<String>) {
    use crate::ds::widgets::Checkbox;
    ui.vertical(|ui| {
        for (id, label) in items {
            let mut on = ids.contains(id);
            if Checkbox::new(&mut on, label).show(ui).changed() {
                if on {
                    ids.push(id.clone());
                } else {
                    ids.retain(|x| x != id);
                }
            }
        }
    });
}

/// The floors the hidden floors field offers: `(id, name)`.
pub(crate) fn floor_choices(house: &floorlight_house::House) -> Vec<(String, String)> {
    house
        .floors
        .iter()
        .map(|f| (f.id.as_str().to_owned(), f.name.clone()))
        .collect()
}

/// The rooms the location room picker offers (P10.6.1): `(id, name)`, the floor's name
/// added when the house has more than one floor.
pub(crate) fn room_choices(house: &floorlight_house::House) -> Vec<(String, String)> {
    let floors = house.floors.len() > 1;
    house
        .floors
        .iter()
        .flat_map(|f| {
            f.rooms.iter().map(move |r| {
                let label = if floors {
                    format!("{} · {}", r.name, f.name)
                } else {
                    r.name.clone()
                };
                (r.id.as_str().to_owned(), label)
            })
        })
        .collect()
}

/// How the device form shows field `key` of `s` in words (P10.5.2); `None` for fields the
/// form does not show.
fn shown_value(
    key: FieldKey,
    s: &DeviceSettings,
    i18n: &I18n,
    v: &SettingsView<'_>,
) -> Option<String> {
    use crate::ds::MotionMode;
    use crate::quick_bar::QuickChoice;
    let t = |k: &str| i18n.t(k).into_owned();
    Some(match key {
        FieldKey::Language => match s.language.as_deref() {
            Some("de") => "Deutsch".into(),
            Some(_) => "English".into(),
            None => t("settings-language-system"),
        },
        FieldKey::MarkerDensity => t(density_key(s.prefs.marker_density)),
        FieldKey::RoomLabelDist => format!("{:.0} m", s.prefs.room_label_dist_m),
        FieldKey::UiScale => format!("{} %", s.ui_scale.pct()),
        FieldKey::AlertShow => t(match s.alert_show {
            crate::alerts_ui::AlertShow::All => "settings-alert-show-all",
            crate::alerts_ui::AlertShow::WarningUp => "settings-alert-show-warning",
            crate::alerts_ui::AlertShow::None => "settings-alert-show-none",
        }),
        FieldKey::HiddenFloors | FieldKey::HiddenRooms => {
            let (ids, items) = if key == FieldKey::HiddenFloors {
                (&s.hidden_floors, v.floors)
            } else {
                (&s.hidden_rooms, v.rooms)
            };
            let names: Vec<&str> = items
                .iter()
                .filter(|(id, _)| ids.contains(id))
                .map(|(_, n)| n.as_str())
                .collect();
            if names.is_empty() {
                t("settings-hidden-none")
            } else {
                names.join(", ")
            }
        }
        FieldKey::Motion => t(match s.prefs.motion {
            MotionMode::Subtle => "settings-motion-subtle",
            MotionMode::Expressive => "settings-motion-expressive",
            MotionMode::Reduced => "settings-motion-reduced",
        }),
        FieldKey::DefaultView => s
            .default_view
            .clone()
            .unwrap_or_else(|| t("settings-default-view-home")),
        FieldKey::LocationRoom => s
            .location_room
            .as_deref()
            .and_then(|id| v.rooms.iter().find(|(r, _)| r == id))
            .map_or_else(|| t("settings-location-room-none"), |(_, n)| n.clone()),
        FieldKey::Osk => t(osk_key(s.osk)),
        FieldKey::MediaShow => t(if s.media.show {
            "panel-state-on"
        } else {
            "panel-state-off"
        }),
        FieldKey::Quick => t(match s.quick {
            QuickChoice::Hub => "settings-quick-hub",
            QuickChoice::Hidden => "settings-quick-hidden",
            QuickChoice::List(_) => "settings-quick-own",
        }),
        FieldKey::MediaPin => s
            .media
            .pin
            .as_ref()
            .and_then(|p| v.players.iter().find(|(e, _)| e == p))
            .map_or_else(|| t("settings-media-pin-auto"), |(_, n)| n.clone()),
        FieldKey::KioskIdleHome => format!("{} s", s.kiosk.idle_home_s),
        FieldKey::KioskDim => format!("{} s", s.kiosk.dim_s),
        FieldKey::KioskDimLevel => format!("{:.0} %", s.kiosk.dim_level * 100.0),
        FieldKey::KioskOrbit => s
            .kiosk
            .orbit_s
            .map_or_else(|| t("settings-kiosk-orbit-off"), |o| format!("{o} s")),
        FieldKey::KioskNight => {
            let n = format_night(s.kiosk.night);
            if n.is_empty() { "–".into() } else { n }
        }
        FieldKey::AnnounceMode => t(if s.announce.on {
            "panel-state-on"
        } else {
            "panel-state-off"
        }),
        FieldKey::AnnounceSpeaker => s
            .announce
            .speaker
            .as_ref()
            .map(|id| {
                v.players
                    .iter()
                    .find(|(e, _)| e.id.as_str() == id)
                    .map_or_else(|| id.clone(), |(_, n)| n.clone())
            })
            .unwrap_or_else(|| t("settings-announce-speaker-auto")),
        FieldKey::AnnounceMin => t(match s.announce.min {
            crate::app::settings::AnnounceMin::All => "settings-alert-show-all",
            crate::app::settings::AnnounceMin::Warning => "settings-announce-min-warning",
            crate::app::settings::AnnounceMin::Critical => "settings-announce-min-critical",
        }),
        FieldKey::AnnounceQuiet => match s.announce.quiet {
            None => t("settings-announce-quiet-night"),
            q => format_night(q),
        },
        FieldKey::ThemeMode => t(crate::panels::hub_settings::mode_key(
            s.theme.mode.unwrap_or_default(),
        )),
        FieldKey::ThemeDark | FieldKey::ThemeLight => {
            // no default set: the row shows the first theme of that base
            let dark = key == FieldKey::ThemeDark;
            let pick = if dark { &s.theme.dark } else { &s.theme.light };
            match pick {
                Some(name) => name.clone(),
                None => v.themes.iter().find(|p| p.dark == dark)?.name.to_string(),
            }
        }
        _ => return None,
    })
}

fn density_key(m: MarkerDensity) -> &'static str {
    match m {
        MarkerDensity::All => "markers-all",
        MarkerDensity::Important => "markers-important",
        MarkerDensity::None => "markers-none",
    }
}

fn osk_key(m: OskMode) -> &'static str {
    match m {
        OskMode::Auto => "settings-osk-auto",
        OskMode::Always => "settings-osk-always",
        OskMode::Never => "settings-osk-never",
    }
}

/// `YYYY-MM-DD HH:MM UTC` for Unix milliseconds (the backup list).
pub fn format_utc(unix_ms: u64) -> String {
    let s = unix_ms / 1000;
    let z = (s / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        s % 86_400 / 3600,
        s % 3600 / 60
    )
}

/// A warning-coloured small text.
fn text_warn(s: &str, t: &crate::ds::Tokens) -> egui::RichText {
    crate::ds::text::small(s, t).color(t.warn)
}

/// A select field with a popover list of `names`; returns the picked index.
pub(crate) fn select_menu(
    ui: &mut egui::Ui,
    id: &str,
    current: &str,
    names: &[String],
    open: &mut bool,
) -> Option<usize> {
    use crate::ds::widgets::{MenuItem, Select};
    let w = crate::ds::layout::FIELD_W.min(ui.available_width());
    let r = ui
        .allocate_ui(egui::vec2(w, 40.0), |ui| {
            ui.set_width(w);
            Select::new(current).open(*open).show(ui)
        })
        .inner;
    if r.clicked() {
        *open = !*open;
    }
    let mut pick = None;
    crate::ds::surfaces::Popover::new(id, r.rect)
        .width(w)
        .show(ui.ctx(), open, |ui| {
            for (i, n) in names.iter().enumerate() {
                if MenuItem::new(n).selected(n == current).show(ui).clicked() {
                    pick = Some(i);
                }
            }
        });
    if pick.is_some() {
        *open = false;
    }
    pick
}

/// The quality levels a device offers, Auto first. Ultra only on a desktop: not on the
/// web client (`web`) and not in kiosk mode (ADR 0045).
pub fn quality_choices(web: bool, kiosk: bool) -> &'static [floorlight_render::Quality] {
    use floorlight_render::Quality::*;
    if web || kiosk {
        &[Auto, High, Medium, Low]
    } else {
        &[Auto, Ultra, High, Medium, Low]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0045: Ultra is offered on desktops only, never on the web client or a kiosk.
    #[test]
    fn ultra_hidden_on_web_and_kiosk() {
        use floorlight_render::Quality;
        assert!(quality_choices(false, false).contains(&Quality::Ultra));
        assert!(
            !quality_choices(true, false).contains(&Quality::Ultra),
            "web"
        );
        assert!(
            !quality_choices(false, true).contains(&Quality::Ultra),
            "kiosk"
        );
        for c in [quality_choices(true, true), quality_choices(false, false)] {
            assert_eq!(c[0], Quality::Auto);
            assert!(c.contains(&Quality::Low) && c.contains(&Quality::High));
        }
    }
}
