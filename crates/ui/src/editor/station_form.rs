//! "Bind station" (P4.3.1): a station object shows the values of one HA device (or, when
//! the registry is not allowed, of a manual entity list), chosen and ordered by the user.

use std::collections::HashMap;

use floorlight_house::edit::EditCommand;
use floorlight_house::{Entity, FloorId, ObjectId, StationBinding};
use floorlight_protocol::{EntityInfo, EntityRef, ListSource};

use super::picker::{
    HYDRONODE_PREFIX, StationChoice, StationGroup, WEATHER_ENTITY, station_choices,
    station_entities, station_values,
};
use crate::I18n;

/// The open station form.
#[derive(Clone, Debug)]
pub struct StationForm {
    pub floor: FloorId,
    pub object: ObjectId,
    pub device: Option<Box<str>>,
    /// Every entity of the device (or the manual list).
    pub entities: Vec<EntityRef>,
    /// The values shown, in order.
    pub shown: Vec<EntityRef>,
    /// Search for the station choices and the manual entity list (review N6).
    pub query: String,
    /// Cached station choices keyed by `(source, list_len, replica_count)` (review M1).
    choices_cache: Option<(ListSource, usize, usize, Vec<StationChoice>)>,
}

impl PartialEq for StationForm {
    fn eq(&self, other: &Self) -> bool {
        self.floor == other.floor
            && self.object == other.object
            && self.device == other.device
            && self.entities == other.entities
            && self.shown == other.shown
            && self.query == other.query
    }
}

fn refs(list: &[Entity]) -> Vec<EntityRef> {
    list.iter().map(Entity::to_ref).collect()
}

impl StationForm {
    pub fn new(floor: FloorId, object: ObjectId, current: Option<StationBinding>) -> Self {
        let b = current.unwrap_or_default();
        Self {
            floor,
            object,
            device: b.device.clone(),
            entities: refs(&b.entities),
            shown: refs(&b.shown),
            query: String::new(),
            choices_cache: None,
        }
    }

    /// Binds every entity of `device_id`; shown values not on the device are dropped.
    pub fn choose_device(&mut self, list: &[EntityInfo], device_id: &str) {
        self.device = Some(device_id.into());
        self.entities = station_entities(list, device_id);
        let entities = &self.entities;
        self.shown.retain(|e| entities.contains(e));
    }

    /// Binds a whole station at once (F5): a device with every one of its values shown
    /// ([`station_values`]), a deviceless HydroNode prefix ([`HYDRONODE_PREFIX`]), or a
    /// single `weather.*` entity (a choice id starting with [`WEATHER_ENTITY`]).
    pub fn choose<'a>(
        &mut self,
        list: &[EntityInfo],
        choice: &str,
        device_class: &dyn Fn(&EntityRef) -> Option<&'a str>,
    ) {
        if let Some(entity) = choice.strip_prefix(WEATHER_ENTITY) {
            let id = list
                .iter()
                .find(|e| e.id.id.as_str() == entity)
                .map(|e| e.id.clone());
            self.device = None;
            self.entities = id.into_iter().collect();
            self.shown = self.entities.clone();
            return;
        }
        if let Some(prefix) = choice.strip_prefix(HYDRONODE_PREFIX) {
            let mut of: Vec<&EntityInfo> = list
                .iter()
                .filter(|e| {
                    let s = e.id.id.as_str();
                    e.device_id.is_none()
                        && s.split_once('.').map_or(s, |(_, o)| o).starts_with(prefix)
                })
                .collect();
            of.sort_by(|a, b| a.name.cmp(&b.name));
            self.device = None;
            self.entities = of.into_iter().map(|e| e.id.clone()).collect();
            self.shown = station_values(list, &self.entities, device_class);
            return;
        }
        self.choose_device(list, choice);
        self.shown = station_values(list, &self.entities, device_class);
    }

    /// Shows `id` (appended) or stops showing it. In the manual list it is also added to or
    /// removed from the entities.
    pub fn toggle_shown(&mut self, id: &EntityRef) {
        if let Some(i) = self.shown.iter().position(|e| e == id) {
            self.shown.remove(i);
            if self.device.is_none() {
                self.entities.retain(|e| e != id);
            }
        } else {
            self.shown.push(id.clone());
            if !self.entities.contains(id) {
                self.entities.push(id.clone());
            }
        }
    }

    pub fn move_up(&mut self, i: usize) {
        if i > 0 && i < self.shown.len() {
            self.shown.swap(i - 1, i);
        }
    }

    /// The edit that stores the binding.
    pub fn command(&self) -> EditCommand {
        let ent = |l: &[EntityRef]| l.iter().map(Entity::from_ref).collect();
        EditCommand::SetStation {
            floor: self.floor.clone(),
            id: self.object.clone(),
            binding: Some(StationBinding {
                device: self.device.clone(),
                entities: ent(&self.entities),
                shown: ent(&self.shown),
                profile: None,
            }),
        }
    }
}

impl super::Editor {
    /// Opens the form for a station object.
    pub fn open_station_form(
        &mut self,
        floor: FloorId,
        object: ObjectId,
        current: Option<StationBinding>,
    ) {
        self.station_form = Some(StationForm::new(floor, object, current));
    }

    /// Draws the station form; OK queues the edit.
    pub fn show_station_form(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        list: Option<(ListSource, &[EntityInfo])>,
        replica: Option<&floorlight_core::Replica>,
    ) {
        let Some(form) = &mut self.station_form else {
            return;
        };
        // an entity's device class borrowed from the replica (zero alloc, review M1)
        let device_class = |e: &EntityRef| -> Option<&str> {
            replica.and_then(|r| super::picker::device_class(r, e))
        };
        let replica_count = replica.map_or(0, |r| r.entities().count());
        let (mut ok, mut cancel) = (false, false);
        let mut toggle = None;
        let mut up = None;
        let mut device = None;
        let title = i18n.t("station-title");
        crate::ds::surfaces::Dialog::new("station-form", &title)
            .no_scroll()
            .width(560.0)
            .show(ctx, |ui| {
                use crate::ds::widgets::{ButtonKind, Checkbox, IconButton, TextField};
                let t = crate::ds::tokens(ui.ctx());
                match list {
                    None => {
                        ui.label(crate::ds::text::small(i18n.t("picker-loading"), &t));
                    }
                    Some((source, items)) => {
                        // cache station choices across frames while inputs are unchanged (M1)
                        let fresh = form.choices_cache.as_ref().is_some_and(|(s, n, r, _)| {
                            *s == source && *n == items.len() && *r == replica_count
                        });
                        if !fresh {
                            let built = station_choices(items, &device_class);
                            form.choices_cache = Some((source, items.len(), replica_count, built));
                        }
                        let choices = &form.choices_cache.as_ref().expect("cached").3;
                        if source == ListSource::Registry && !choices.is_empty() {
                            // F5: pick a whole station; HydroNode and weather stations first
                            ui.label(
                                crate::ds::text::body(i18n.t("station-device"), &t).color(t.dim),
                            );
                            let search = i18n.t("station-search");
                            TextField::new(&mut form.query)
                                .id(egui::Id::unique("station-query"))
                                .placeholder(&search)
                                .show(ui);
                            let q = form.query.trim().to_lowercase();
                            let chosen_id: Option<String> =
                                match (&form.device, form.entities.first()) {
                                    (Some(d), _) => Some(d.to_string()),
                                    (None, Some(e)) if e.domain() == "weather" => {
                                        Some(format!("{WEATHER_ENTITY}{}", e.id.as_str()))
                                    }
                                    (None, Some(_)) => form.entities.iter().find_map(|e| {
                                        let s = e.id.as_str();
                                        let obj = s.split_once('.').map_or(s, |(_, o)| o);
                                        let p = obj.strip_suffix("incidents_open")?;
                                        Some(format!("{HYDRONODE_PREFIX}{p}"))
                                    }),
                                    _ => None,
                                };
                            egui::ScrollArea::vertical()
                                .id_salt("station-choices")
                                .max_height(260.0)
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    let mut last = None;
                                    for c in choices.iter().filter(|c| {
                                        q.is_empty()
                                            || c.name.to_lowercase().contains(&q)
                                            || c.platform.as_deref().is_some_and(|p| {
                                                p.to_lowercase().contains(&q)
                                                    || super::picker::integration_label(p)
                                                        .to_lowercase()
                                                        .contains(&q)
                                            })
                                    }) {
                                        if last != Some(c.group) {
                                            last = Some(c.group);
                                            let key = match c.group {
                                                StationGroup::HydroNode => {
                                                    "station-group-hydronode"
                                                }
                                                StationGroup::Weather => "station-group-weather",
                                                StationGroup::Other => "station-group-other",
                                            };
                                            ui.add_space(t.space[1]);
                                            ui.label(crate::ds::text::eyebrow(&i18n.t(key), &t));
                                        }
                                        let mut args = crate::FluentArgs::new();
                                        args.set("n", c.count as i64);
                                        let mut sub = i18n
                                            .t_args("station-entities", Some(&args))
                                            .into_owned();
                                        if let Some(p) = &c.platform {
                                            sub.push_str(" · ");
                                            sub.push_str(&super::picker::integration_label(p));
                                        }
                                        let icon = match c.group {
                                            StationGroup::HydroNode => {
                                                crate::ds::icon::Icon::Droplets
                                            }
                                            StationGroup::Weather => crate::ds::icon::Icon::Sun,
                                            StationGroup::Other => crate::ds::icon::Icon::Activity,
                                        };
                                        let selected = chosen_id.as_deref() == Some(&*c.id);
                                        if crate::ds::nav::palette::result_row_two_line(
                                            ui,
                                            Some(icon),
                                            &c.name,
                                            &sub,
                                            selected,
                                            &t,
                                        )
                                        .clicked()
                                            && !selected
                                        {
                                            // ignore re-clicking the active choice (review N5)
                                            device = Some(c.id.clone());
                                        }
                                    }
                                });
                            crate::ds::surfaces::Section::separator(ui);
                            ui.label(crate::ds::text::eyebrow(&i18n.t("station-values"), &t));
                            let names: HashMap<&EntityRef, &str> =
                                items.iter().map(|i| (&i.id, &*i.name)).collect();
                            egui::ScrollArea::vertical()
                                .id_salt("station-values")
                                .max_height(200.0)
                                .show(ui, |ui| {
                                    for e in &form.entities {
                                        let name =
                                            names.get(e).copied().unwrap_or_else(|| e.id.as_str());
                                        let mut on = form.shown.contains(e);
                                        if Checkbox::new(&mut on, name).show(ui).changed() {
                                            toggle = Some(e.clone());
                                        }
                                    }
                                });
                        } else {
                            // no registry: pick the entities by hand
                            ui.label(crate::ds::text::small(i18n.t("station-manual"), &t));
                            TextField::new(&mut form.query).show(ui);
                            let q = form.query.to_lowercase();
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    for i in items.iter().filter(|i| {
                                        matches!(
                                            i.id.domain(),
                                            "sensor" | "binary_sensor" | "weather"
                                        ) && (q.is_empty()
                                            || i.id.id.as_str().contains(&q)
                                            || i.name.to_lowercase().contains(&q))
                                    }) {
                                        let mut on = form.shown.contains(&i.id);
                                        if Checkbox::new(&mut on, &i.name).show(ui).changed() {
                                            toggle = Some(i.id.clone());
                                        }
                                    }
                                });
                        }
                    }
                }
                crate::ds::surfaces::Section::separator(ui);
                ui.label(crate::ds::text::eyebrow(&i18n.t("station-order"), &t));
                let up_tip = i18n.t("station-up");
                for (i, e) in form.shown.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let r = ui.add_enabled_ui(i > 0, |ui| {
                            IconButton::new(crate::ds::icon::Icon::ArrowUp)
                                .tooltip(&up_tip)
                                .show(ui)
                        });
                        if r.inner.clicked() {
                            up = Some(i);
                        }
                        ui.label(
                            egui::RichText::new(e.id.as_str())
                                .font(crate::ds::text::font(
                                    crate::ds::text::Weight::Mono,
                                    t.size.small,
                                ))
                                .color(t.text),
                        );
                    });
                }
                ui.add_space(t.space[1]);
                ui.horizontal(|ui| {
                    ok = super::form::action(ui, &i18n.t("editor-ok"), ButtonKind::Primary);
                    cancel = super::form::action(ui, &i18n.t("editor-cancel"), ButtonKind::Ghost);
                });
            });
        if let (Some(d), Some((_, items))) = (device, list) {
            form.choose(items, &d, &device_class);
        }
        if let Some(e) = toggle {
            form.toggle_shown(&e);
        }
        if let Some(i) = up {
            form.move_up(i);
        }
        if ok {
            let cmd = form.command();
            self.pending.push(cmd);
            self.station_form = None;
        } else if cancel {
            self.station_form = None;
        }
    }
}
