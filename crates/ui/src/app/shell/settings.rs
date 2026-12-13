//! Device settings and profiles: applying them, saving field edits, the theme pick.

use super::*;

impl Shell {
    /// A new profile of this device (phase 10, ADR 0054): a 1.1 device uploads its own
    /// settings once, settings saved while the hub was away are sent now, and the
    /// resolved settings are applied and kept locally (so the next start shows them at
    /// once, before the hub answers).
    pub(super) fn on_profile(&mut self, host: &mut dyn Host) {
        use crate::app::profile;
        let Some((key, view)) = self.state.replica.profile() else {
            return;
        };
        let (key, mut view) = (key.copied(), view.clone());
        let mut local = host.device_settings();
        // every answer to a profile write is a profile
        self.profile_in_flight = false;
        if key.is_some() {
            if let Some((pending, edits)) = self.pending_profile.take() {
                // onto the profile the hub just sent, so edits an admin made meanwhile do
                // not turn the offline save into a conflict (Q-UI-1)
                let own = match &edits {
                    Some(e) => profile::apply_edits(&view, e),
                    None => profile::own_layer(&view, &pending),
                };
                self.send(ClientMsg::SetProfile {
                    target: None,
                    house: view.house.clone(),
                    own: own.clone(),
                    base_rev: view.rev,
                });
                self.profile_in_flight = true;
                // show what the hub will answer with, not its values from before the save
                view.own = own;
            } else if !local.profile_synced && view.rev == 0 && view.own.is_empty() {
                let own = profile::first_upload(&local, &view.house);
                local.profile_synced = true;
                if let Err(e) = host.set_device_settings(&local) {
                    tracing::warn!(error = %e, "cannot store the device settings");
                }
                if !own.is_empty() {
                    tracing::info!("uploading this device's settings to the hub once");
                    self.send(ClientMsg::SetProfile {
                        target: None,
                        house: view.house.clone(),
                        own,
                        base_rev: 0,
                    });
                    self.profile_in_flight = true;
                    // the hub answers with the profile that holds them
                    return;
                }
            }
        }
        let mut eff = profile::resolve(&local, &view);
        eff.profile_synced |= key.is_some();
        if eff != local
            && let Err(e) = host.set_device_settings(&eff)
        {
            tracing::warn!(error = %e, "cannot keep the device profile locally");
        }
        self.apply_device_settings(&eff);
    }

    /// Carries out what an admin asked this device to do (P10.5.4, design §4.5): Reload
    /// loads house, settings and theme anew (a browser reloads the page); Identify shows
    /// the device's name full screen for [`IDENTIFY_MS`].
    pub(super) fn device_do(&mut self, now_ms: u64, host: &mut dyn Host) {
        use floorlight_protocol::DeviceDoKind;
        match self.state.take_device_do() {
            Some(DeviceDoKind::Reload) => {
                if !host.reload_page() {
                    self.send(ClientMsg::GetHouse);
                    self.send(ClientMsg::GetProfile { target: None });
                    if self.state.replica.role() == Some(floorlight_protocol::Role::Admin) {
                        self.send(ClientMsg::GetHubSettings);
                    }
                }
            }
            Some(DeviceDoKind::Identify) => {
                self.ui.identify_name = host
                    .device_settings()
                    .device_name
                    .unwrap_or_else(|| host.process_info().hostname);
                self.ui.identify_until = Some(now_ms + IDENTIFY_MS);
                self.request_redraw();
            }
            None => {}
        }
    }

    /// The device form was saved: its synced fields go to the hub as this device's own
    /// layer; while the hub is away they wait for the next profile. An HA panel session
    /// without an id keeps them for the page only.
    ///
    /// `edits` are the fields the device form changed (P10.5.2); they go on top of the
    /// latest own layer, so a field the form did not touch keeps its newer value. Without
    /// them (a save from elsewhere) every managed field is written from `s`.
    pub(super) fn send_profile_edit(
        &mut self,
        s: &crate::app::settings::DeviceSettings,
        edits: Option<crate::app::profile::FieldEdits>,
    ) {
        use crate::app::profile;
        match self.state.replica.profile() {
            // the hub has not answered the last edit: this one goes out on top of the
            // answer, else its base revision would be stale (review M1)
            Some((Some(_), _)) if self.profile_in_flight => self.queue_profile_edit(s, edits),
            Some((Some(_), view)) => {
                let own = match &edits {
                    Some(e) => profile::apply_edits(view, e),
                    None => profile::own_layer(view, s),
                };
                let msg = ClientMsg::SetProfile {
                    target: None,
                    house: view.house.clone(),
                    own,
                    base_rev: view.rev,
                };
                self.send(msg);
                self.profile_in_flight = true;
            }
            Some((None, _)) => {}
            None => self.queue_profile_edit(s, edits),
        }
    }

    /// Keeps an edit for the next profile from the hub (offline, or while an edit is in
    /// flight); the later edit of a field wins.
    pub(super) fn queue_profile_edit(
        &mut self,
        s: &crate::app::settings::DeviceSettings,
        edits: Option<crate::app::profile::FieldEdits>,
    ) {
        let merged = match (self.pending_profile.take(), edits) {
            (Some((_, Some(mut old))), Some(new)) => {
                old.extend(new);
                Some(old)
            }
            (_, e) => e,
        };
        self.pending_profile = Some((s.clone(), merged));
    }

    /// [`Shell::apply_device_settings`] for tests.
    #[doc(hidden)]
    pub fn apply_device_settings_for_test(&mut self, s: &crate::app::settings::DeviceSettings) {
        self.apply_device_settings(s);
    }

    /// Applies device settings to the running UI (a save, a profile from the hub).
    pub(super) fn apply_device_settings(&mut self, s: &crate::app::settings::DeviceSettings) {
        let lang = s.effective_language(&self.ui.process).to_owned();
        if lang != self.ui.i18n.lang() {
            self.ui.i18n = crate::I18n::new(&lang);
        }
        self.prefs = Some(s.prefs.clone());
        self.ui.osk_mode = s.osk;
        self.ui.media_bar.settings = s.media.clone();
        self.ui.quick_bar.choice = s.quick.clone();
        self.ui.device_name_setting = s.device_name.clone();
        self.state.set_theme_choice(s.theme.clone());
        // a profile that arrives before the user touched anything still sets the start
        // view (the first connect, without a cached profile)
        let home_changed =
            self.default_view != s.default_view || self.location_room != s.location_room;
        self.default_view = s.default_view.clone();
        self.set_ui_scale(s.ui_scale);
        self.ui.alerts.show = s.alert_show;
        self.set_hidden_ids(&s.hidden_floors, &s.hidden_rooms);
        if self.location_room != s.location_room {
            self.location_room = s.location_room.clone();
            self.refresh_room_first();
        }
        if home_changed && !self.user_input {
            self.start_view_done = false;
            self.start_view();
        }
        if self.idle.as_ref().is_some_and(|m| m.settings() != s.kiosk) {
            // new timings start fresh with the next input or timer
            self.idle = None;
        }
        if !self.ui.settings.device_dirty() {
            self.ui.settings.saved(s.clone());
        }
        self.request_redraw();
    }

    /// Opens the settings window and carries out what it asked for (P6.1.1).
    pub(super) fn settings_actions(&mut self, host: &mut dyn Host) {
        use crate::panels::settings::SettingsAction;
        if let Some(tab) = self.ui.settings_request.take() {
            // settings are always the page (design system v2: no window over the editor)
            self.ui.process = host.process_info();
            self.ui.settings.open_with(tab, host.device_settings());
            self.ui.set_page(Page::Settings(tab));
            self.ui.dashboard.switch_page(Page::Settings(tab));
            if self.state.replica.role() == Some(floorlight_protocol::Role::Admin) {
                self.ui.hub_settings_action =
                    Some(crate::panels::hub_settings::HubSettingsAction::Refresh);
                if self.ui.hub {
                    self.ui.devices_action = Some(crate::panels::devices::DevicesAction::Refresh);
                }
            }
            self.request_redraw();
        }
        match self.ui.settings_action.take() {
            Some(SettingsAction::SaveDevice(s)) => {
                if let Err(e) = s.validate() {
                    self.ui.settings.failed(e);
                } else {
                    let before = host.device_settings();
                    match host.set_device_settings(&s) {
                        Ok(()) => {
                            // without a profile (hub away) the changed fields, so the
                            // reconnect does not override an admin's edits (Q-UI-1)
                            let edits = self.ui.settings.take_profile_edit().or_else(|| {
                                before
                                    .profile_synced
                                    .then(|| crate::app::profile::changed_fields(&before, &s))
                            });
                            self.send_profile_edit(&s, edits);
                            self.apply_device_settings(&s);
                            self.ui.settings.saved(*s);
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "cannot store the device settings");
                            self.ui
                                .settings
                                .failed(crate::app::settings::SettingsError::Store);
                        }
                    }
                }
                self.request_redraw();
            }
            Some(SettingsAction::SaveDefaults(p)) => {
                self.send(ClientMsg::SetDefaults(p));
                self.request_redraw();
            }
            Some(SettingsAction::SaveProfileOf {
                target,
                house,
                own,
                base_rev,
                locks,
            }) => {
                if let Some(own) = own {
                    self.send(ClientMsg::SetProfile {
                        target: Some(target),
                        house,
                        own,
                        base_rev,
                    });
                }
                if let Some(locks) = locks {
                    self.send(ClientMsg::SetLocks { target, locks });
                }
                self.request_redraw();
            }
            Some(SettingsAction::DeviceAction { target, action }) => {
                let listed = !matches!(
                    action,
                    floorlight_protocol::DeviceActionKind::Identify
                        | floorlight_protocol::DeviceActionKind::Reload
                );
                self.send(ClientMsg::DeviceAction { target, action });
                // names, removals and copies show in the list
                if listed {
                    self.send(ClientMsg::ListProfiles);
                }
                self.request_redraw();
            }
            Some(SettingsAction::Hub(a)) => self.ui.hub_settings_action = Some(a),
            Some(SettingsAction::Devices(a)) => self.ui.devices_action = Some(a),
            Some(SettingsAction::ImportTheme) => {
                host.pick_file(crate::app::host::FilePurpose::Theme)
            }
            Some(SettingsAction::TestAnnounce) => self.state.send_announce_test(&self.client),
            Some(SettingsAction::Restart) => host.restart(),
            Some(SettingsAction::ExportBundle { with_secrets }) => {
                self.send(ClientMsg::ExportBundle { with_secrets });
            }
            Some(SettingsAction::ImportBundle) => {
                host.pick_file(crate::app::host::FilePurpose::Bundle)
            }
            Some(SettingsAction::ApplyBundle { with_secrets }) => {
                if let Some(bytes) = self.pending_bundle.take() {
                    self.send(ClientMsg::ImportBundle {
                        bytes,
                        with_secrets,
                        apply: true,
                    });
                }
            }
            Some(SettingsAction::CancelBundle) => {
                self.pending_bundle = None;
                self.state.clear_bundle();
                self.request_redraw();
            }
            Some(SettingsAction::HaLogin {
                url,
                username,
                password,
            }) => {
                self.state.clear_ha_login();
                self.send(ClientMsg::HaLogin {
                    url: url.into(),
                    username: username.into(),
                    password: floorlight_protocol::Secret(password.into()),
                });
            }
            Some(SettingsAction::HaLoginMfa(code)) => self.send(ClientMsg::HaLoginMfa {
                code: floorlight_protocol::Secret(code.into()),
            }),
            Some(SettingsAction::HaLoginCancel) => {
                self.state.clear_ha_login();
                self.send(ClientMsg::HaLoginCancel);
                self.request_redraw();
            }
            Some(SettingsAction::RefreshBackups) => self.send(ClientMsg::ListBackups),
            Some(SettingsAction::RestoreBackup(name)) => {
                // an open editor with unsaved edits keeps them; the restore arrives as a
                // new house revision and goes through the usual conflict path
                self.send(ClientMsg::RestoreBackup { name: name.into() });
            }
            Some(SettingsAction::Dashboards) => {
                self.ui.dashboard_setup_action = Some(
                    self.ui
                        .dashboard_setup
                        .open(self.state.replica.dashboards()),
                );
                self.request_redraw();
            }
            None => {}
        }
        if let Some((name, bytes)) = self.state.take_bundle_download()
            && let Err(e) = host.save_file(&name, bytes)
        {
            tracing::warn!(error = %e, "cannot save the bundle");
        }
        let picked = host.take_file();
        if let Some(f) = picked
            .as_ref()
            .filter(|f| f.purpose == crate::app::host::FilePurpose::Bundle)
            && (f.too_large || f.bytes.len() > floorlight_protocol::MAX_UPLOAD_BYTES)
        {
            // larger than one hub message: refused here, the session stays (review I1)
            self.state.bundle_refused(
                floorlight_protocol::Notice::new("bundle-error-upload-too-large")
                    .arg("mib", floorlight_protocol::MAX_UPLOAD_BYTES >> 20),
            );
            self.request_redraw();
        } else if let Some(f) = picked
            .as_ref()
            .filter(|f| f.purpose == crate::app::host::FilePurpose::Bundle)
        {
            self.pending_bundle = Some(f.bytes.clone());
            self.send(ClientMsg::ImportBundle {
                bytes: f.bytes.clone(),
                with_secrets: false,
                apply: false,
            });
        }
        if let Some(f) = picked
            .as_ref()
            .filter(|f| f.purpose == crate::app::host::FilePurpose::Underlay)
        {
            self.underlay_picked(f);
        }
        if let Some(f) = picked
            && f.purpose == crate::app::host::FilePurpose::Theme
        {
            if f.too_large {
                self.state.theme_refused(
                    floorlight_protocol::Notice::new("theme-error-too-large").arg("kib", 64),
                );
                self.request_redraw();
                return;
            }
            match String::from_utf8(f.bytes) {
                Ok(text) => {
                    let msg = ClientMsg::ImportTheme {
                        file_name: f.name.into(),
                        text: text.into(),
                    };
                    if let Err(e) = self.client.send(msg) {
                        tracing::warn!(error = %e, "theme import could not be queued");
                    }
                }
                Err(_) => tracing::warn!("the theme file is not UTF-8 text"),
            }
        }
    }

    /// The rail popover's pick (P8.3.1, P10.4.2): this device's theme, for every role.
    /// It switches at once and is saved in the device's profile right away (no save
    /// bar); a theme the admin locked on this device does not switch.
    pub(super) fn apply_theme_pick(&mut self, name: &str, host: &mut dyn Host) {
        use floorlight_protocol::theme::ThemeMode;
        let found = self
            .state
            .replica
            .theme()
            .map_or(&self.ui.builtin_palettes[..], |t| &t.palettes[..])
            .iter()
            .find(|p| p.name.as_ref() == name)
            .cloned();
        let Some(pal) = found else {
            return;
        };
        if self.theme_locked(pal.dark) {
            return;
        }
        let mut s = host.device_settings();
        s.theme.mode = Some(if pal.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        });
        let slot = if pal.dark {
            &mut s.theme.dark
        } else {
            &mut s.theme.light
        };
        *slot = Some(name.to_owned());
        if let Err(e) = host.set_device_settings(&s) {
            tracing::warn!(error = %e, "cannot keep the theme pick locally");
        }
        self.apply_device_settings(&s);
        // at once, also without the hub's themes (the built-ins), and only once
        self.apply_theme(&pal);
        self.state.mark_theme_shown(&pal);
        // only the theme fields: the whole layer would drop own values that equal the
        // admin default (Q-UI-2)
        let slot_key = if pal.dark {
            floorlight_protocol::FieldKey::ThemeDark
        } else {
            floorlight_protocol::FieldKey::ThemeLight
        };
        let edits = [floorlight_protocol::FieldKey::ThemeMode, slot_key]
            .into_iter()
            .map(|k| (k, crate::app::profile::value_of(&s, k).map(Into::into)))
            .collect();
        self.send_profile_edit(&s, Some(edits));
        self.request_redraw();
    }

    /// The admin locked this device's theme mode or its theme of base `dark` (ADR 0054).
    pub(super) fn theme_locked(&self, dark: bool) -> bool {
        use floorlight_protocol::FieldKey;
        let key = if dark {
            FieldKey::ThemeDark
        } else {
            FieldKey::ThemeLight
        };
        self.state
            .replica
            .profile()
            .is_some_and(|(_, v)| v.is_locked(FieldKey::ThemeMode) || v.is_locked(key))
    }

    /// Shows or hides the media pill on this device (owner E7) and saves it in the
    /// device's profile, field by field like the theme pick.
    pub(super) fn set_media_show(&mut self, on: bool, host: &mut dyn Host) {
        let mut s = host.device_settings();
        s.media.show = on;
        if let Err(e) = host.set_device_settings(&s) {
            tracing::warn!(error = %e, "cannot keep the media pill setting locally");
        }
        self.apply_device_settings(&s);
        let k = floorlight_protocol::FieldKey::MediaShow;
        let edits =
            std::iter::once((k, crate::app::profile::value_of(&s, k).map(Into::into))).collect();
        self.send_profile_edit(&s, Some(edits));
        self.request_redraw();
    }
}
