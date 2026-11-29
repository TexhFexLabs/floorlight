//! Admin setup panel for server dashboards (P4.4.3): opened from the editor bar (like
//! Devices), adds servers from HA registry devices with [`auto_tiles`], lets the admin
//! rename servers, edit thresholds, remove tiles or add generic sensors, and sends
//! `ClientMsg::SetDashboards`.

use std::collections::BTreeMap;

use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
use floorlight_protocol::{EntityInfo, EntityRef, ListSource};

use super::metrics::{auto_tiles, generic_candidates};
use super::tiles::metric_key;
use crate::I18n;

/// What the setup window asked the shell to do this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum DashboardSetupAction {
    /// Request the HA entity/device list.
    RefreshEntities,
    /// Save these dashboards on the core host.
    Save(Dashboards),
}

/// State of the admin dashboard setup window.
#[derive(Default)]
pub struct DashboardSetup {
    pub open: bool,
    draft: Dashboards,
    selected: usize,
    /// Selected device id in the "Add from device" dropdown.
    pick_device: Option<String>,
    /// Selected entity index in the "Add generic sensor" dropdown.
    pick_generic: Option<EntityRef>,
}

impl DashboardSetup {
    /// Opens the setup panel with a copy of `current` and asks for fresh entities.
    pub fn open(&mut self, current: Option<&Dashboards>) -> DashboardSetupAction {
        self.open = true;
        self.draft = current.cloned().unwrap_or_default();
        self.selected = 0;
        self.pick_device = None;
        self.pick_generic = None;
        DashboardSetupAction::RefreshEntities
    }

    /// Draws the setup window while open.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        entities: Option<(ListSource, &[EntityInfo])>,
    ) -> Option<DashboardSetupAction> {
        if !self.open {
            return None;
        }
        let mut action = None;
        let mut stay_open = self.open;
        let mut close = false;
        egui::Window::new(i18n.t("dash-setup-title"))
            .open(&mut stay_open)
            .resizable(true)
            .default_width(540.0)
            .show(ctx, |ui| {
                // Add server from HA device
                let all_entities = entities.map(|(_, l)| l).unwrap_or(&[]);
                let devices = group_devices(all_entities);
                if entities.is_some_and(|(s, _)| s == ListSource::States) {
                    ui.weak(i18n.t("list-no-devices"));
                }
                ui.horizontal(|ui| {
                    ui.label(i18n.t("dash-setup-add-device"));
                    let selected_label = self
                        .pick_device
                        .as_deref()
                        .and_then(|id| devices.get(id).map(|(n, _)| n.as_str()))
                        .unwrap_or("–");
                    egui::ComboBox::from_id_salt("dash-device-pick")
                        .selected_text(selected_label)
                        .show_ui(ui, |ui| {
                            for (dev_id, (name, _)) in &devices {
                                ui.selectable_value(
                                    &mut self.pick_device,
                                    Some(dev_id.clone()),
                                    name,
                                );
                            }
                        });
                    let can_add = self
                        .pick_device
                        .as_deref()
                        .is_some_and(|id| devices.contains_key(id));
                    if ui
                        .add_enabled(can_add, egui::Button::new(i18n.t("dash-setup-add")))
                        .clicked()
                        && let Some(dev_id) = self.pick_device.clone()
                        && let Some((name, ents)) = devices.get(&dev_id)
                    {
                        let tiles = auto_tiles(ents);
                        let unique_id = unique_server_id(&self.draft, &dev_id);
                        self.draft.servers.push(ServerDash {
                            id: unique_id.into(),
                            name: name.as_str().into(),
                            tiles,
                        });
                        self.selected = self.draft.servers.len() - 1;
                    }
                    if ui.button(i18n.t("dash-setup-refresh")).clicked() {
                        action = Some(DashboardSetupAction::RefreshEntities);
                    }
                });

                ui.separator();

                // Server tabs
                if self.draft.servers.is_empty() {
                    ui.weak(i18n.t("dash-setup-empty"));
                } else {
                    self.selected = self.selected.min(self.draft.servers.len() - 1);
                    ui.horizontal_wrapped(|ui| {
                        for (i, srv) in self.draft.servers.iter().enumerate() {
                            ui.selectable_value(&mut self.selected, i, &*srv.name);
                        }
                    });
                    ui.separator();

                    let mut remove_server = false;
                    if let Some(srv) = self.draft.servers.get_mut(self.selected) {
                        ui.horizontal(|ui| {
                            ui.label(i18n.t("dash-setup-server-name"));
                            let mut name = srv.name.to_string();
                            if ui.text_edit_singleline(&mut name).changed() {
                                srv.name = name.into();
                            }
                            if ui.button(i18n.t("dash-setup-remove-server")).clicked() {
                                remove_server = true;
                            }
                        });
                        ui.add_space(4.0);

                        // Tile list
                        let mut remove_tile: Option<usize> = None;
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for (ti, tile) in srv.tiles.iter_mut().enumerate() {
                                    ui.push_id(ti, |ui| {
                                        ui.horizontal(|ui| {
                                            let mut label =
                                                tile.label.as_deref().unwrap_or("").to_owned();
                                            let hint = i18n.t(metric_key(tile.metric));
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut label)
                                                        .desired_width(130.0)
                                                        .hint_text(hint.as_ref()),
                                                )
                                                .changed()
                                            {
                                                tile.label = (!label.trim().is_empty())
                                                    .then(|| label.into());
                                            }
                                            if tile.metric != Metric::Services
                                                && tile.metric != Metric::Uptime
                                            {
                                                threshold_input(
                                                    ui,
                                                    i18n.t("dash-setup-warn").as_ref(),
                                                    &mut tile.warn,
                                                );
                                                threshold_input(
                                                    ui,
                                                    i18n.t("dash-setup-crit").as_ref(),
                                                    &mut tile.crit,
                                                );
                                            }
                                            if let Some(first) = tile.entities.first() {
                                                let extra = tile.entities.len().saturating_sub(1);
                                                let txt = if extra > 0 {
                                                    format!("{} (+{extra})", first.id.as_str())
                                                } else {
                                                    first.id.as_str().to_owned()
                                                };
                                                ui.weak(txt);
                                            }
                                            if ui.small_button("×").clicked() {
                                                remove_tile = Some(ti);
                                            }
                                        });
                                    });
                                }
                            });
                        if let Some(ti) = remove_tile {
                            srv.tiles.remove(ti);
                        }

                        // Add a generic sensor tile
                        let used: Vec<EntityRef> = srv
                            .tiles
                            .iter()
                            .flat_map(|t| t.entities.iter().cloned())
                            .collect();
                        let candidates = generic_candidates(all_entities, &used);
                        if !candidates.is_empty() {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(i18n.t("dash-setup-add-generic"));
                                let chosen_text = self
                                    .pick_generic
                                    .as_ref()
                                    .map(|e| e.id.as_str())
                                    .unwrap_or("–");
                                egui::ComboBox::from_id_salt("dash-generic-pick")
                                    .selected_text(chosen_text)
                                    .show_ui(ui, |ui| {
                                        for c in &candidates {
                                            ui.selectable_value(
                                                &mut self.pick_generic,
                                                Some(c.id.clone()),
                                                format!("{} ({})", c.name, c.id.id.as_str()),
                                            );
                                        }
                                    });
                                if let Some(chosen) = &self.pick_generic
                                    && ui.button(i18n.t("dash-setup-add")).clicked()
                                {
                                    let label = candidates
                                        .iter()
                                        .find(|c| &c.id == chosen)
                                        .map(|c| c.name.clone());
                                    let mut t = Tile::new(Metric::Generic, vec![chosen.clone()]);
                                    t.label = label;
                                    srv.tiles.push(t);
                                    self.pick_generic = None;
                                }
                            });
                        }
                    }
                    if remove_server {
                        self.draft.servers.remove(self.selected);
                        self.selected = self.selected.saturating_sub(1);
                    }
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(i18n.t("hub-settings-save")).clicked() {
                        action = Some(DashboardSetupAction::Save(self.draft.clone()));
                        close = true;
                    }
                    if ui.button(i18n.t("editor-cancel")).clicked() {
                        close = true;
                    }
                });
            });
        self.open = stay_open && !close;
        action
    }
}

fn threshold_input(ui: &mut egui::Ui, label: &str, value: &mut Option<f32>) {
    let mut on = value.is_some();
    if ui.checkbox(&mut on, label).changed() {
        *value = on.then_some(0.0);
    }
    if let Some(v) = value {
        ui.add(egui::DragValue::new(v).speed(0.5).max_decimals(1));
    }
}

/// The entities by HA device. Without a device registry (the state-list fallback, the web
/// demo) entities are grouped by the first word of their object id
/// (`sensor.zima_processor_use` → `zima`), so the device combo is never empty (P5.F.5).
pub fn group_devices(entities: &[EntityInfo]) -> BTreeMap<String, (String, Vec<EntityInfo>)> {
    let mut map: BTreeMap<String, (String, Vec<EntityInfo>)> = BTreeMap::new();
    if entities.iter().all(|e| e.device_id.is_none()) {
        for e in entities {
            let object = e.id.id.as_str().split_once('.').map_or("", |(_, o)| o);
            let prefix = object.split('_').next().unwrap_or(object);
            if prefix.is_empty() {
                continue;
            }
            map.entry(format!("prefix:{prefix}"))
                .or_insert_with(|| (prefix.to_owned(), Vec::new()))
                .1
                .push(e.clone());
        }
        return map;
    }
    for e in entities {
        let Some(dev_id) = &e.device_id else {
            continue;
        };
        let entry = map.entry(dev_id.to_string()).or_insert_with(|| {
            let name = e
                .device
                .as_deref()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(dev_id)
                .to_owned();
            (name, Vec::new())
        });
        entry.1.push(e.clone());
    }
    map
}

fn unique_server_id(dash: &Dashboards, base: &str) -> String {
    if dash.server(base).is_none() {
        return base.to_owned();
    }
    for n in 2..1000 {
        let cand = format!("{base}-{n}");
        if dash.server(&cand).is_none() {
            return cand;
        }
    }
    base.to_owned()
}
