//! Hub-wide settings (P3.1.5): the HA URL, theme, port and web client. Admin only. The
//! token itself never reaches a client; the panel only shows whether one is stored.
//! P6.1.1 folds this into the settings UI.

use floorlight_protocol::HubSettings;
use floorlight_protocol::theme::{ThemeMode, ThemePalette};

use crate::I18n;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubSettingsAction {
    Refresh,
    Save(HubSettings),
    /// Store the HA URL and token on the core host (P3.1.6).
    SetCredentials {
        url: String,
        token: String,
    },
    /// Serve another house of the houses folder, by file stem (P7.6.3).
    SelectHouse(String),
}

/// A draft that cannot be saved yet (P10.5.1); the form shows the reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidDraft;

/// The editable copy of the settings.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    ha_url: String,
    /// The theme mode and the picked dark and light themes (P5.3.1; `None`: built-in).
    mode: ThemeMode,
    theme_dark: Option<String>,
    theme_light: Option<String>,
    port: String,
    web: bool,
    /// A new HA token being typed (never filled from the hub: it never sends it).
    token: String,
    /// The alert thresholds (P8.6.3); `f32` for the steppers.
    open_min: f32,
    unavailable_min: f32,
    battery_pct: f32,
    /// The quick access default list (P8.11.2).
    pub(crate) quick: Vec<floorlight_protocol::EntityRef>,
    /// The announcements' TTS engine (P10.5.3); `None`: the first one HA has.
    tts_engine: Option<String>,
    /// The voice's language (1.2.1); `None`: each device's language.
    tts_language: Option<String>,
}

impl Draft {
    fn of(s: &HubSettings) -> Self {
        Self {
            ha_url: s.ha_url.as_deref().unwrap_or_default().into(),
            mode: ThemeMode::parse(s.theme.as_deref()),
            theme_dark: s.theme_dark.as_deref().map(Into::into),
            theme_light: s.theme_light.as_deref().map(Into::into),
            port: s.port.to_string(),
            web: s.web,
            token: String::new(),
            open_min: s.alerts.open_min as f32,
            unavailable_min: s.alerts.unavailable_min as f32,
            battery_pct: s.alerts.battery_pct as f32,
            quick: s.quick.clone(),
            tts_engine: s.tts_engine.as_deref().map(Into::into),
            tts_language: s.tts_language.as_deref().map(Into::into),
        }
    }

    /// The settings to send; `None` while the port is not a number.
    fn to_settings(&self, base: &HubSettings) -> Option<HubSettings> {
        // an unchanged mode keeps the stored text (`None` and "auto" both mean Auto)
        let theme = if ThemeMode::parse(base.theme.as_deref()) == self.mode {
            base.theme.clone()
        } else {
            Some(self.mode.as_str().into())
        };
        Some(HubSettings {
            addon: base.addon,
            tts_engine: self.tts_engine.as_deref().map(Into::into),
            tts_language: self.tts_language.as_deref().map(Into::into),
            // read-only: the core host fills it from Home Assistant
            tts_voices: base.tts_voices.clone(),
            quick: self.quick.clone(),
            // the URL changes only together with the token (`SetCredentials`, review I1)
            ha_url: base.ha_url.clone(),
            theme,
            theme_dark: self.theme_dark.as_deref().map(Into::into),
            theme_light: self.theme_light.as_deref().map(Into::into),
            port: self.port.trim().parse().ok().filter(|&p| p != 0)?,
            web: self.web,
            has_token: base.has_token,
            credentials_allowed: base.credentials_allowed,
            // read-only: `ClientMsg::SelectHouse` switches the house (P7.6.3)
            house: base.house.clone(),
            houses: base.houses.clone(),
            alerts: floorlight_protocol::AlertThresholds {
                open_min: self.open_min.round() as u32,
                unavailable_min: self.unavailable_min.round() as u32,
                battery_pct: self.battery_pct.round() as u32,
            },
        })
    }
}

/// Which part of the hub form a tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubPart {
    /// Everything (the legacy window).
    All,
    /// The HA URL and token (Settings → Home Assistant).
    Access,
    /// Themes, server, notifications (Settings → Hub).
    Hub,
}

/// The entities the hub form picks from (P8.11.2, P10.5.3), each with its name.
#[derive(Clone, Copy, Debug, Default)]
pub struct EntityLists<'a> {
    /// What a quick access chip can show.
    pub quick: &'a [(floorlight_protocol::EntityRef, String)],
    /// Home Assistant's TTS engines.
    pub tts: &'a [(floorlight_protocol::EntityRef, String)],
}

#[derive(Debug, Default)]
pub struct HubSettingsPanel {
    pub open: bool,
    draft: Option<Draft>,
    /// The settings the draft was made from (a new answer resets the draft).
    base: Option<HubSettings>,
    /// The TTS engine's menu is open (P10.5.3).
    tts_menu: bool,
    /// The voice language's menu is open and its search text (1.2.1).
    lang_menu: bool,
    lang_query: String,
}

impl HubSettingsPanel {
    pub fn open(&mut self) -> HubSettingsAction {
        self.open = true;
        self.draft = None;
        self.base = None;
        HubSettingsAction::Refresh
    }

    /// Takes a new answer from the core host. A clean draft follows the new base; a
    /// draft with edits keeps them and saves onto the new base (review M3).
    pub fn sync(&mut self, current: Option<&HubSettings>) {
        if let Some(c) = current
            && self.base.as_ref() != Some(c)
        {
            let fresh = Draft::of(c);
            if !self.is_dirty() || self.draft.as_ref() == Some(&fresh) {
                self.draft = Some(fresh);
            }
            self.base = Some(c.clone());
        }
    }

    /// The draft differs from the settings it was made from (the leave prompt, review M3).
    pub fn is_dirty(&self) -> bool {
        self.part_dirty(HubPart::All)
    }

    /// One part of the form has unsaved edits (P10.5.1): the access part is a typed new
    /// token, the hub part every other field.
    pub fn part_dirty(&self, part: HubPart) -> bool {
        let (Some(d), Some(b)) = (&self.draft, &self.base) else {
            return false;
        };
        let access = !d.token.trim().is_empty();
        let hub = Draft {
            token: String::new(),
            ..d.clone()
        } != Draft::of(b);
        match part {
            HubPart::All => access || hub,
            HubPart::Access => access,
            HubPart::Hub => hub,
        }
    }

    /// What saving `part` sends (the save bar, the leave question, Cmd/Ctrl+S; P10.5.1).
    /// `Ok(None)`: nothing to save.
    ///
    /// # Errors
    /// [`InvalidDraft`] while the draft cannot be sent (a bad port, a token without a URL);
    /// the form says why.
    pub fn save_action(
        &mut self,
        part: HubPart,
    ) -> Result<Option<HubSettingsAction>, InvalidDraft> {
        let (Some(d), Some(base)) = (self.draft.as_mut(), self.base.as_ref()) else {
            return Ok(None);
        };
        let access = part != HubPart::Hub && !d.token.trim().is_empty();
        if access {
            if d.ha_url.trim().is_empty() {
                return Err(InvalidDraft);
            }
            return Ok(Some(HubSettingsAction::SetCredentials {
                url: d.ha_url.trim().into(),
                token: std::mem::take(&mut d.token),
            }));
        }
        if part == HubPart::Access {
            return Ok(None);
        }
        match d.to_settings(base) {
            Some(s) if s != *base => Ok(Some(HubSettingsAction::Save(s))),
            Some(_) => Ok(None),
            None => Err(InvalidDraft),
        }
    }

    /// Drops the draft's edits.
    pub fn discard(&mut self) {
        self.draft = self.base.as_ref().map(Draft::of);
    }

    /// Drops the edits of one part only (P10.5.1).
    pub fn discard_part(&mut self, part: HubPart) {
        match part {
            HubPart::Access => {
                if let Some(d) = &mut self.draft {
                    d.token.clear();
                }
            }
            HubPart::Hub => {
                if let (Some(d), Some(b)) = (&mut self.draft, &self.base) {
                    let token = std::mem::take(&mut d.token);
                    *d = Draft {
                        token,
                        ..Draft::of(b)
                    };
                }
            }
            HubPart::All => self.discard(),
        }
    }

    /// One part of the form: the HA tab shows the access, the hub tab the rest (P8.6.3).
    /// Call [`HubSettingsPanel::sync`] first; the settings' save bar saves it (P10.5.1).
    pub fn body_part(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        themes: &[ThemePalette],
        palettes: &[floorlight_protocol::theme::ThemePalette],
        lists: EntityLists<'_>,
        part: HubPart,
    ) {
        let EntityLists { quick, tts } = lists;
        let hub_part = part != HubPart::Access;
        let access_part = part != HubPart::Hub;
        let (Some(d), Some(base)) = (self.draft.as_mut(), self.base.as_ref()) else {
            ui.label(i18n.t("devices-loading"));
            return;
        };
        use crate::ds::layout::row;
        use crate::ds::surfaces::Section;
        use crate::ds::widgets::{Segmented, Switch, TextField};
        let t = crate::ds::tokens(ui.ctx());
        // --- appearance: theme mode and the dark and light themes
        if hub_part {
            Section::new(&i18n.t("hub-settings-section-themes")).show(ui, |ui| {
                row(
                    ui,
                    &i18n.t("hub-settings-theme-mode"),
                    Some(&i18n.t("hub-settings-theme-mode-hint")),
                    |ui| {
                        let labels = [
                            i18n.t(mode_key(ThemeMode::Auto)),
                            i18n.t(mode_key(ThemeMode::Dark)),
                            i18n.t(mode_key(ThemeMode::Light)),
                        ];
                        let opts = [
                            (ThemeMode::Auto, labels[0].as_ref()),
                            (ThemeMode::Dark, labels[1].as_ref()),
                            (ThemeMode::Light, labels[2].as_ref()),
                        ];
                        Segmented::new("hub-theme-mode", &mut d.mode, &opts).show(ui);
                    },
                );
                for (key, dark) in [
                    ("hub-settings-theme-dark", true),
                    ("hub-settings-theme-light", false),
                ] {
                    Section::separator(ui);
                    ui.label(crate::ds::text::body(i18n.t(key).as_ref(), &t));
                    ui.add_space(t.space[1]);
                    let names: Vec<String> = themes
                        .iter()
                        .filter(|x| x.dark == dark)
                        .map(|x| x.name.to_string())
                        .collect();
                    let pick = if dark {
                        &mut d.theme_dark
                    } else {
                        &mut d.theme_light
                    };
                    let builtin = i18n.t("hub-settings-theme-builtin");
                    theme_cards(ui, &names, palettes, pick, &builtin);
                }
            });
            ui.add_space(t.space[4]);
            // --- the server: port and web client
            Section::new(&i18n.t("hub-settings-section-server")).show(ui, |ui| {
                row(
                    ui,
                    &i18n.t("hub-settings-port"),
                    Some(&i18n.t("hub-settings-port-hint")),
                    |ui| {
                        TextField::new(&mut d.port).mono().width(110.0).show(ui);
                    },
                );
                Section::separator(ui);
                row(
                    ui,
                    &i18n.t("hub-settings-web"),
                    Some(&i18n.t("hub-settings-web-hint")),
                    |ui| {
                        Switch::new(&mut d.web).show(ui);
                    },
                );
            });
            ui.add_space(t.space[4]);
        }
        // --- Home Assistant access: the URL and the stored token
        if access_part {
            Section::new(&i18n.t("hub-settings-section-access")).show(ui, |ui| {
                row(ui, &i18n.t("hub-settings-ha-url"), None, |ui| {
                    ui.label(crate::ds::text::mono(
                        if d.ha_url.is_empty() {
                            "–"
                        } else {
                            d.ha_url.as_str()
                        },
                        &t,
                    ));
                });
                Section::separator(ui);
                row(ui, &i18n.t("hub-settings-token"), None, |ui| {
                    let (key, c) = if base.has_token {
                        ("hub-settings-token-stored", t.ok)
                    } else {
                        ("hub-settings-token-missing", t.warn)
                    };
                    crate::ds::surfaces::Pill::new(&i18n.t(key), c).show(ui);
                });
                Section::separator(ui);
                if base.credentials_allowed {
                    // the save bar stores the typed token (P10.5.1)
                    row(ui, &i18n.t("hub-settings-new-token"), None, |ui| {
                        TextField::new(&mut d.token)
                            .password()
                            .width(crate::ds::layout::FIELD_W_WIDE)
                            .show(ui);
                    });
                } else {
                    crate::ds::surfaces::Banner::new(
                        crate::ds::surfaces::BannerKind::Warn,
                        &i18n.t("hub-settings-insecure"),
                    )
                    .show(ui);
                }
            });
        }
        if !hub_part {
            return;
        }
        // the alert thresholds (P8.6.3, ADR 0043); the hub tab is admin-only
        ui.add_space(t.space[2]);
        crate::ds::surfaces::Section::new(&i18n.t("hub-settings-alerts")).show(ui, |ui| {
            use crate::ds::layout::row;
            use crate::ds::widgets::Stepper;
            let mins = |v: f32| format!("{v:.0} min");
            let pct = |v: f32| format!("{v:.0} %");
            row(ui, &i18n.t("hub-settings-alert-open"), None, |ui| {
                Stepper::new(&mut d.open_min, 1.0, 1.0..=1440.0, &mins).show(ui);
            });
            crate::ds::surfaces::Section::separator(ui);
            row(ui, &i18n.t("hub-settings-alert-unavailable"), None, |ui| {
                Stepper::new(&mut d.unavailable_min, 1.0, 1.0..=1440.0, &mins).show(ui);
            });
            crate::ds::surfaces::Section::separator(ui);
            row(ui, &i18n.t("hub-settings-alert-battery"), None, |ui| {
                Stepper::new(&mut d.battery_pct, 5.0, 5.0..=100.0, &pct).show(ui);
            });
        });
        // the quick access default list (P8.11.2, ADR 0047)
        ui.add_space(t.space[2]);
        crate::ds::surfaces::Section::new(&i18n.t("hub-settings-quick")).show(ui, |ui| {
            ui.label(
                crate::ds::text::small(
                    i18n.t("hub-settings-quick-hint"),
                    &crate::ds::tokens(ui.ctx()),
                )
                .color(crate::ds::tokens(ui.ctx()).dim),
            );
            crate::quick_bar::list_editor(ui, "hub", &mut d.quick, quick, i18n);
        });
        // the voice of the announcements (P10.5.3, design §4.5)
        ui.add_space(t.space[2]);
        crate::ds::surfaces::Section::new(&i18n.t("hub-settings-section-announce")).show(
            ui,
            |ui| {
                row(
                    ui,
                    &i18n.t("hub-settings-tts"),
                    Some(&i18n.t("hub-settings-tts-hint")),
                    |ui| {
                        let mut names = vec![i18n.t("hub-settings-tts-auto").into_owned()];
                        names.extend(tts.iter().map(|(_, n)| n.clone()));
                        // a stored engine HA does not list (any more) is still shown
                        let missing = d
                            .tts_engine
                            .as_ref()
                            .filter(|e| !tts.iter().any(|(r, _)| r.id.as_str() == e.as_str()));
                        if let Some(e) = missing {
                            names.push(e.clone());
                        }
                        let at = match &d.tts_engine {
                            None => 0,
                            Some(e) => tts
                                .iter()
                                .position(|(r, _)| r.id.as_str() == e.as_str())
                                .map_or(names.len() - 1, |i| i + 1),
                        };
                        if let Some(i) = super::settings::select_menu(
                            ui,
                            "hub-tts-engine",
                            &names[at],
                            &names,
                            &mut self.tts_menu,
                        ) {
                            d.tts_engine = match i {
                                0 => None,
                                i if i <= tts.len() => Some(tts[i - 1].0.id.as_str().to_owned()),
                                _ => d.tts_engine.take(),
                            };
                        }
                    },
                );
                // the language that voice speaks (1.2.1): HA Cloud knows `de-DE`, not `de`
                let engine = d.tts_engine.clone().or_else(|| {
                    tts.iter()
                        .map(|(r, _)| r.id.as_str())
                        .min()
                        .map(str::to_owned)
                });
                let codes: &[Box<str>] = engine
                    .as_deref()
                    .and_then(|e| base.tts_voices.iter().find(|v| &*v.engine == e))
                    .map_or(&[], |v| v.languages.as_slice());
                // a language the new engine does not speak goes back to Automatic
                if !codes.is_empty()
                    && let Some(l) = &d.tts_language
                    && !codes.iter().any(|c| c.eq_ignore_ascii_case(l))
                {
                    d.tts_language = None;
                }
                crate::ds::surfaces::Section::separator(ui);
                row(
                    ui,
                    &i18n.t("hub-settings-tts-language"),
                    Some(&i18n.t("hub-settings-tts-language-hint")),
                    |ui| {
                        if let Some(pick) = language_menu(
                            ui,
                            i18n,
                            d.tts_language.as_deref(),
                            codes,
                            &mut self.lang_menu,
                            &mut self.lang_query,
                        ) {
                            d.tts_language = pick;
                        }
                    },
                );
            },
        );
        // the floating save bar saves (P10.5.1); a bad port is said here
        if d.to_settings(base).is_none() {
            ui.add_space(t.space[1]);
            ui.label(
                crate::ds::text::small(i18n.t("hub-settings-bad-port").as_ref(), &t).color(t.alert),
            );
        }
    }
}

/// The voice language's select (1.2.1): "Automatic" and every language of the engine,
/// by name, searchable, the common ones first. `Some(pick)` when one was picked
/// (`None` = Automatic).
fn language_menu(
    ui: &mut egui::Ui,
    i18n: &I18n,
    current: Option<&str>,
    codes: &[Box<str>],
    open: &mut bool,
    query: &mut String,
) -> Option<Option<String>> {
    use crate::ds::widgets::{MenuItem, Select, TextField};
    use crate::lang_names::{display, matches, ordered};
    let t = crate::ds::tokens(ui.ctx());
    let lang = i18n.lang();
    let auto = i18n.t("hub-settings-tts-language-auto").into_owned();
    let shown = current.map_or_else(|| auto.clone(), |c| display(c, lang));
    let w = crate::ds::layout::FIELD_W.min(ui.available_width());
    let r = ui
        .allocate_ui(egui::vec2(w, 40.0), |ui| {
            ui.set_width(w);
            Select::new(&shown).open(*open).show(ui)
        })
        .inner;
    if r.clicked() {
        *open = !*open;
        query.clear();
    }
    let mut pick = None;
    let search_id = egui::Id::unique("hub-tts-language-search");
    // as wide as a name with its code, flush with the select's right edge
    let pw = 320.0_f32.max(w);
    let anchor = egui::Rect::from_x_y_ranges(r.rect.max.x - pw..=r.rect.max.x, r.rect.y_range());
    crate::ds::surfaces::Popover::new("hub-tts-language", anchor)
        .width(pw)
        .show(ui.ctx(), open, |ui| {
            if codes.len() > 8 {
                let f = TextField::new(query)
                    .id(search_id)
                    .placeholder(&i18n.t("hub-settings-tts-language-search"))
                    .show(ui);
                if r.clicked() {
                    f.request_focus();
                }
                ui.add_space(t.space[1]);
            }
            let (top, rest) = ordered(codes, lang);
            let hit = |i: &usize| matches(&codes[*i], query);
            let top: Vec<usize> = top.into_iter().filter(hit).collect();
            let rest: Vec<usize> = rest.into_iter().filter(hit).collect();
            egui::ScrollArea::vertical()
                .max_height(340.0)
                // one height while searching, so the list does not jump above/below
                .auto_shrink([false, codes.len() <= 8])
                .show(ui, |ui| {
                    if query.trim().is_empty()
                        && MenuItem::new(&auto)
                            .selected(current.is_none())
                            .show(ui)
                            .clicked()
                    {
                        pick = Some(None);
                    }
                    let mut group = |ui: &mut egui::Ui, key: &str, ix: &[usize]| {
                        if ix.is_empty() {
                            return;
                        }
                        ui.add_space(t.space[1]);
                        ui.label(crate::ds::text::eyebrow(&i18n.t(key), &t));
                        for &i in ix {
                            let code = &*codes[i];
                            let name = display(code, lang);
                            let on = current.is_some_and(|c| c.eq_ignore_ascii_case(code));
                            if MenuItem::new(&name)
                                .detail(code)
                                .selected(on)
                                .show(ui)
                                .clicked()
                            {
                                pick = Some(Some(code.to_owned()));
                            }
                        }
                    };
                    group(ui, "hub-settings-tts-language-common", &top);
                    group(ui, "hub-settings-tts-language-all", &rest);
                    if top.is_empty() && rest.is_empty() {
                        ui.label(
                            crate::ds::text::small(
                                i18n.t(if codes.is_empty() {
                                    "hub-settings-tts-language-unknown"
                                } else {
                                    "hub-settings-tts-language-none"
                                })
                                .as_ref(),
                                &t,
                            )
                            .color(t.dim),
                        );
                    }
                });
        });
    if pick.is_some() {
        *open = false;
    }
    pick
}

/// The TTS engines Home Assistant has (`tts.*` entities), by name (P10.5.3).
pub fn tts_engines(
    replica: &floorlight_core::Replica,
) -> Vec<(floorlight_protocol::EntityRef, String)> {
    let mut v: Vec<(floorlight_protocol::EntityRef, String)> = replica
        .entities()
        .filter(|(e, _)| e.domain() == "tts")
        .map(|(e, s)| {
            let name = crate::devices::media::text(s, "friendly_name").unwrap_or(e.id.as_str());
            (e.clone(), name.to_owned())
        })
        .collect();
    v.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| a.0.id.as_str().cmp(b.0.id.as_str()))
    });
    v
}

/// The active house (P7.6.3): a combo of the houses folder; picking another one asks the
/// core host to serve it. `error` is the last refused switch.
pub fn house_picker(
    ui: &mut egui::Ui,
    i18n: &I18n,
    s: &HubSettings,
    error: Option<&floorlight_protocol::Notice>,
    open: &mut bool,
) -> Option<HubSettingsAction> {
    let mut action = None;
    let t = crate::ds::tokens(ui.ctx());
    crate::ds::surfaces::Section::new(&i18n.t("hub-settings-house")).show(ui, |ui| {
        let shown = s.house.as_deref().map_or_else(
            || i18n.t("hub-settings-house-other").to_string(),
            Into::into,
        );
        let names: Vec<String> = s.houses.iter().map(|h| h.to_string()).collect();
        crate::ds::layout::row(
            ui,
            &i18n.t("hub-settings-house"),
            Some(&i18n.t("hub-settings-house-hint")),
            |ui| {
                if let Some(i) = super::settings::select_menu(ui, "hub-house", &shown, &names, open)
                    && s.house.as_deref() != Some(names[i].as_str())
                {
                    action = Some(HubSettingsAction::SelectHouse(names[i].clone()));
                }
            },
        );
        if let Some(e) = error {
            ui.label(crate::ds::text::small(i18n.notice(e), &t).color(t.alert));
        }
    });
    ui.add_space(t.space[4]);
    action
}

/// The theme grid (preview 3): one card per theme with a mini preview (background, a
/// panel with two text lines and an accent pill), the first card "Built-in". `pick` is
/// `None` for the built-in default. Returns the cards' centres (tests).
pub fn theme_cards(
    ui: &mut egui::Ui,
    names: &[String],
    palettes: &[floorlight_protocol::theme::ThemePalette],
    pick: &mut Option<String>,
    builtin: &str,
) -> Vec<egui::Pos2> {
    use crate::ds::color::from_linear;
    let t = crate::ds::tokens(ui.ctx());
    let gap = t.space[2];
    let (cols, w) = crate::ds::layout::columns(ui.available_width(), 128.0, gap);
    let mut centres = Vec::new();
    let mut entries: Vec<Option<&str>> = vec![None];
    entries.extend(names.iter().map(|n| Some(n.as_str())));
    for row in entries.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for name in row {
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(w, 96.0), egui::Sense::click());
                centres.push(rect.center());
                let selected = pick.as_deref() == *name;
                let pal = name.and_then(|n| palettes.iter().find(|p| &*p.name == n));
                let (bg, panel, text, dim, accent) = match pal {
                    Some(p) => (
                        from_linear(p.background),
                        from_linear(p.panel),
                        from_linear(p.text),
                        from_linear(p.dim),
                        from_linear(p.accent),
                    ),
                    None => (t.bg, t.panel, t.text, t.dim, t.accent),
                };
                let p = ui.painter();
                p.rect_filled(rect, t.radius.section, t.card);
                let border = if selected {
                    t.accent
                } else if resp.hovered() {
                    t.line2
                } else {
                    t.line
                };
                p.rect_stroke(
                    rect,
                    t.radius.section,
                    egui::Stroke::new(if selected { 1.5 } else { 1.0 }, border),
                    egui::StrokeKind::Inside,
                );
                let prev = egui::Rect::from_min_size(
                    rect.min + egui::vec2(6.0, 6.0),
                    egui::vec2(rect.width() - 12.0, 56.0),
                );
                p.rect_filled(prev, t.radius.button, bg);
                let pan = egui::Rect::from_min_size(
                    prev.min + egui::vec2(8.0, 8.0),
                    egui::vec2(prev.width() * 0.55, 40.0),
                );
                p.rect_filled(pan, 4.0, panel);
                p.line_segment(
                    [
                        pan.min + egui::vec2(6.0, 11.0),
                        pan.min + egui::vec2(pan.width() * 0.7, 11.0),
                    ],
                    egui::Stroke::new(2.0, text),
                );
                p.line_segment(
                    [
                        pan.min + egui::vec2(6.0, 20.0),
                        pan.min + egui::vec2(pan.width() * 0.5, 20.0),
                    ],
                    egui::Stroke::new(2.0, dim),
                );
                let pill = egui::Rect::from_min_size(
                    pan.min + egui::vec2(6.0, 27.0),
                    egui::vec2(22.0, 7.0),
                );
                p.rect_filled(pill, 999.0, accent);
                p.circle_filled(
                    egui::pos2(prev.max.x - 12.0, prev.min.y + 12.0),
                    4.0,
                    accent,
                );
                let label = name.unwrap_or(builtin);
                let g = p.layout_no_wrap(
                    label.to_owned(),
                    crate::ds::text::font(crate::ds::text::Weight::Regular, t.size.small),
                    if selected { t.text } else { t.dim },
                );
                p.galley(egui::pos2(rect.min.x + 8.0, rect.max.y - 24.0), g, t.text);
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label)
                });
                if resp.clicked() {
                    *pick = name.map(str::to_owned);
                }
            }
        });
        ui.add_space(gap);
    }
    centres
}

/// The label key of a theme mode (also used by the device form's theme row).
pub(crate) fn mode_key(m: ThemeMode) -> &'static str {
    match m {
        ThemeMode::Auto => "hub-settings-theme-auto",
        ThemeMode::Dark => "hub-settings-theme-dark-mode",
        ThemeMode::Light => "hub-settings-theme-light-mode",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> HubSettings {
        HubSettings {
            addon: false,
            tts_engine: None,
            tts_language: None,
            tts_voices: Vec::new(),
            quick: Vec::new(),
            ha_url: Some("ws://ha:8123/api/websocket".into()),
            theme: None,
            theme_dark: None,
            theme_light: None,
            port: 7420,
            web: true,
            has_token: true,
            credentials_allowed: false,
            house: None,
            houses: Vec::new(),
            alerts: Default::default(),
        }
    }

    /// Preview 3: the themes are cards with a mini preview; a click picks one.
    #[test]
    fn theme_card_click_picks_the_theme() {
        let palettes = crate::ds::gallery::builtin_palettes();
        let names: Vec<String> = palettes
            .iter()
            .filter(|p| p.dark)
            .map(|p| p.name.to_string())
            .collect();
        assert!(names.len() >= 2);
        let ctx = egui::Context::default();
        let mut pick: Option<String> = None;
        let mut centres = Vec::new();
        for i in 0..3 {
            let mut events = Vec::new();
            if i == 2 {
                let at = centres[1];
                events.push(egui::Event::PointerMoved(at));
                events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                });
            }
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                centres = theme_cards(ui, &names, &palettes, &mut pick, "Built-in");
            });
            out.textures_delta.clear();
        }
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events: vec![egui::Event::PointerButton {
                pos: centres[1],
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            theme_cards(ui, &names, &palettes, &mut pick, "Built-in");
        });
        out.textures_delta.clear();
        assert_eq!(pick.as_deref(), Some(names[0].as_str()));
    }

    #[test]
    fn draft_roundtrips_and_checks_the_port() {
        let s = settings();
        let mut d = Draft::of(&s);
        assert_eq!(d.to_settings(&s), Some(s.clone()));
        // review I1: "Save" never changes the URL; it changes only with a new token
        d.ha_url = "ws://elsewhere:8123/api/websocket".into();
        assert_eq!(d.to_settings(&s).unwrap().ha_url, s.ha_url);
        // P5.3.1: the mode and the theme picks reach the settings
        let mut t = Draft::of(&s);
        t.mode = ThemeMode::Light;
        t.theme_dark = Some("Night".into());
        let out = t.to_settings(&s).unwrap();
        assert_eq!(out.theme.as_deref(), Some("light"));
        assert_eq!(out.theme_dark.as_deref(), Some("Night"));
        assert_eq!(out.theme_light, None);
        // P10.5.3: the TTS engine reaches the settings
        t.tts_engine = Some("tts.piper".into());
        assert_eq!(
            t.to_settings(&s).unwrap().tts_engine.as_deref(),
            Some("tts.piper")
        );
        d.port = "x".into();
        assert_eq!(d.to_settings(&s), None);
        d.port = "0".into();
        assert_eq!(d.to_settings(&s), None);
    }

    /// Review M3: a new base (a theme pick from the rail, another admin's save) keeps a
    /// draft with edits; a clean draft follows the new base; the dirty check sees edits.
    #[test]
    fn sync_keeps_an_edited_draft() {
        let s = settings();
        let mut p = HubSettingsPanel::default();
        p.sync(Some(&s));
        assert!(!p.is_dirty());
        p.draft.as_mut().unwrap().open_min = 42.0;
        assert!(p.is_dirty());
        let mut other = s.clone();
        other.theme_dark = Some("Night".into());
        p.sync(Some(&other));
        assert_eq!(p.draft.as_ref().unwrap().open_min, 42.0, "edits survive");
        assert!(p.is_dirty());
        // the save goes out on the new base
        let out = p
            .draft
            .as_ref()
            .unwrap()
            .to_settings(p.base.as_ref().unwrap());
        assert_eq!(out.as_ref().unwrap().alerts.open_min, 42);
        // the hub echoes the save: clean again
        p.sync(out.as_ref());
        assert!(!p.is_dirty());
        // a clean draft follows a new base
        let mut third = out.unwrap();
        third.web = false;
        p.sync(Some(&third));
        assert!(!p.draft.as_ref().unwrap().web);
        // discard returns to the base
        p.draft.as_mut().unwrap().battery_pct = 50.0;
        p.discard();
        assert!(!p.is_dirty());
    }

    #[test]
    fn form_runs_headless() {
        let ctx = egui::Context::default();
        let i18n = I18n::new("de");
        let mut p = HubSettingsPanel::default();
        assert_eq!(p.open(), HubSettingsAction::Refresh);
        let s = settings();
        p.sync(Some(&s));
        let paper = ThemePalette {
            name: "Paper".into(),
            dark: false,
            ..Default::default()
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| {
                p.body_part(
                    ui,
                    &i18n,
                    std::slice::from_ref(&paper),
                    &[],
                    EntityLists::default(),
                    HubPart::All,
                );
            });
        });
        // no GPU here: the font atlas upload is dropped on purpose
        out.textures_delta.clear();
    }

    /// P10.5.1: a typed token is the access part's edit and saves as new credentials; the
    /// other fields are the hub part's and save as hub settings.
    #[test]
    fn parts_are_dirty_and_saved_separately() {
        let mut p = HubSettingsPanel::default();
        let mut s = settings();
        s.ha_url = Some("http://ha.local:8123".into());
        p.sync(Some(&s));
        p.draft.as_mut().unwrap().token = "abc".into();
        assert!(p.part_dirty(HubPart::Access));
        assert!(!p.part_dirty(HubPart::Hub));
        assert_eq!(p.save_action(HubPart::Hub), Ok(None));
        assert_eq!(
            p.save_action(HubPart::Access),
            Ok(Some(HubSettingsAction::SetCredentials {
                url: "http://ha.local:8123".into(),
                token: "abc".into(),
            }))
        );
        assert!(!p.part_dirty(HubPart::Access), "the token was handed on");
        p.draft.as_mut().unwrap().port = "0".into();
        assert!(p.part_dirty(HubPart::Hub));
        assert_eq!(p.save_action(HubPart::Hub), Err(InvalidDraft));
        p.draft.as_mut().unwrap().port = "7421".into();
        let Ok(Some(HubSettingsAction::Save(out))) = p.save_action(HubPart::Hub) else {
            panic!("a hub save");
        };
        assert_eq!(out.port, 7421);
        p.discard_part(HubPart::Hub);
        assert!(!p.is_dirty());
    }
}
