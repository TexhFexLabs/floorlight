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

    /// Draws the setup dialog while open (design system v2: a modal with a footer).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        entities: Option<(ListSource, &[EntityInfo])>,
    ) -> Option<DashboardSetupAction> {
        use crate::ds::widgets::{
            Button, ButtonKind, ButtonSize, Dropdown, IconButton, Segmented, TextField,
        };
        if !self.open {
            return None;
        }
        let t = crate::ds::tokens(ctx);
        let mut action = None;
        let mut stay_open = true;
        let (mut save, mut cancel) = (false, false);
        let all_entities = entities.map(|(_, l)| l).unwrap_or(&[]);
        let devices = group_devices(all_entities);
        let device_items: Vec<(String, String)> = devices
            .iter()
            .map(|(id, (name, _))| (id.clone(), name.clone()))
            .collect();
        let title = i18n.t("dash-setup-title");
        crate::ds::surfaces::Dialog::new("dash-setup", &title)
            .width(640.0)
            .open(&mut stay_open)
            .show_with_footer(
                ctx,
                |ui| {
                    // add a server from an HA device
                    if entities.is_some_and(|(s, _)| s == ListSource::States) {
                        crate::ds::text::wrapped_small(ui, i18n.t("list-no-devices"), &t);
                    }
                    ui.label(crate::ds::text::small(i18n.t("dash-setup-add-device"), &t));
                    ui.horizontal(|ui| {
                        let btn_w = 2.0 * 96.0 + t.space[1];
                        let w = (ui.available_width() - btn_w - t.space[2]).max(140.0);
                        Dropdown::new("dash-device-pick", &mut self.pick_device, &device_items)
                            .width(w)
                            .show(ui);
                        let can_add = self
                            .pick_device
                            .as_deref()
                            .is_some_and(|id| devices.contains_key(id));
                        let add = ui
                            .add_enabled_ui(can_add, |ui| {
                                Button::new(&i18n.t("dash-setup-add"))
                                    .kind(ButtonKind::Primary)
                                    .show(ui)
                                    .clicked()
                            })
                            .inner;
                        if add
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
                        if Button::new(&i18n.t("dash-setup-refresh"))
                            .icon(crate::ds::icon::Icon::RotateCcw)
                            .show(ui)
                            .clicked()
                        {
                            action = Some(DashboardSetupAction::RefreshEntities);
                        }
                    });
                    crate::ds::surfaces::Section::separator(ui);
                    if self.draft.servers.is_empty() {
                        crate::ds::text::wrapped_small(ui, i18n.t("dash-setup-empty"), &t);
                        return;
                    }
                    self.selected = self.selected.min(self.draft.servers.len() - 1);
                    // one segment per server
                    let names: Vec<String> = self
                        .draft
                        .servers
                        .iter()
                        .map(|s| s.name.to_string())
                        .collect();
                    let opts: Vec<(usize, &str)> = names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| (i, n.as_str()))
                        .collect();
                    egui::ScrollArea::horizontal()
                        .id_salt("dash-setup-servers")
                        .show(ui, |ui| {
                            Segmented::new("dash-setup-server", &mut self.selected, &opts).show(ui);
                        });
                    let mut remove_server = false;
                    if let Some(srv) = self.draft.servers.get_mut(self.selected) {
                        crate::ds::layout::row(ui, &i18n.t("dash-setup-server-name"), None, |ui| {
                            let mut name = srv.name.to_string();
                            if TextField::new(&mut name).show(ui).changed() {
                                srv.name = name.into();
                            }
                        });
                        // the tiles: label, thresholds, entity, remove
                        let mut remove_tile: Option<usize> = None;
                        for (ti, tile) in srv.tiles.iter_mut().enumerate() {
                            ui.push_id(ti, |ui| {
                                crate::ds::surfaces::Section::separator(ui);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = t.space[2];
                                    let mut label = tile.label.as_deref().unwrap_or("").to_owned();
                                    let hint = i18n.t(metric_key(tile.metric));
                                    if TextField::new(&mut label)
                                        .placeholder(hint.as_ref())
                                        .width(160.0)
                                        .show(ui)
                                        .changed()
                                    {
                                        tile.label =
                                            (!label.trim().is_empty()).then(|| label.into());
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
                                        ui.label(crate::ds::text::mono(txt, &t).color(t.dim));
                                    }
                                    if IconButton::new(crate::ds::icon::Icon::X)
                                        .tooltip(i18n.t("editor-delete").as_ref())
                                        .show(ui)
                                        .clicked()
                                    {
                                        remove_tile = Some(ti);
                                    }
                                });
                            });
                        }
                        if let Some(ti) = remove_tile {
                            srv.tiles.remove(ti);
                        }
                        // add a generic sensor tile
                        let used: Vec<EntityRef> = srv
                            .tiles
                            .iter()
                            .flat_map(|t| t.entities.iter().cloned())
                            .collect();
                        let candidates = generic_candidates(all_entities, &used);
                        if !candidates.is_empty() {
                            crate::ds::surfaces::Section::separator(ui);
                            ui.label(crate::ds::text::small(i18n.t("dash-setup-add-generic"), &t));
                            let items: Vec<(EntityRef, String)> = candidates
                                .iter()
                                .map(|c| {
                                    (c.id.clone(), format!("{} ({})", c.name, c.id.id.as_str()))
                                })
                                .collect();
                            ui.horizontal(|ui| {
                                let w = (ui.available_width() - 96.0 - t.space[2]).max(140.0);
                                Dropdown::new("dash-generic-pick", &mut self.pick_generic, &items)
                                    .width(w)
                                    .show(ui);
                                if self.pick_generic.is_some()
                                    && Button::new(&i18n.t("dash-setup-add")).show(ui).clicked()
                                    && let Some(chosen) = self.pick_generic.take()
                                {
                                    let label = candidates
                                        .iter()
                                        .find(|c| c.id == chosen)
                                        .map(|c| c.name.clone());
                                    let mut tile = Tile::new(Metric::Generic, vec![chosen]);
                                    tile.label = label;
                                    srv.tiles.push(tile);
                                }
                            });
                        }
                        crate::ds::surfaces::Section::separator(ui);
                        remove_server = Button::new(&i18n.t("dash-setup-remove-server"))
                            .kind(ButtonKind::Danger)
                            .size(ButtonSize::S)
                            .show(ui)
                            .clicked();
                    }
                    if remove_server {
                        self.draft.servers.remove(self.selected);
                        self.selected = self.selected.saturating_sub(1);
                    }
                },
                |f| {
                    save = Button::new(&i18n.t("hub-settings-save"))
                        .kind(ButtonKind::Primary)
                        .show(f)
                        .clicked();
                    cancel = Button::new(&i18n.t("editor-cancel")).show(f).clicked();
                },
            );
        if save {
            action = Some(DashboardSetupAction::Save(self.draft.clone()));
        }
        self.open = stay_open && !save && !cancel;
        action
    }
}

fn threshold_input(ui: &mut egui::Ui, label: &str, value: &mut Option<f32>) {
    let mut on = value.is_some();
    if crate::ds::widgets::Checkbox::new(&mut on, label)
        .show(ui)
        .changed()
    {
        *value = on.then_some(0.0);
    }
    if let Some(v) = value {
        crate::ds::widgets::NumberField::new(v)
            .speed(0.5)
            .decimals(1)
            .width(84.0)
            .show(ui);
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
