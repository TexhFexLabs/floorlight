//! The object list (phase 6 plan, Task 5.F.5; P6.6.2 extends it): every placed object of
//! the house, searchable; a row focuses the object and opens its panel.

use std::borrow::Cow;

use floorlight_core::Replica;
use floorlight_house::{House, ObjectId};
use floorlight_protocol::{AttrValue, attr};

use crate::I18n;

/// What a click in the list asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListAction {
    Focus(ObjectId),
    /// The devices tab needs HA's entity list (P6.6.2).
    RequestEntities,
    /// Bind this entity to the object selected in the editor (P7.6.4).
    Assign(floorlight_protocol::EntityRef),
}

/// The entities the devices tab offers for assigning to an object of `kind`: exactly what
/// the editor's entity picker offers (same domain rules, same ranking; P7.6.4).
pub fn assign_candidates<'a>(
    list: &'a [floorlight_protocol::EntityInfo],
    kind: &floorlight_house::ObjectKind,
    filter: &str,
) -> Vec<&'a floorlight_protocol::EntityInfo> {
    use crate::editor::picker::{EntityPicker, Target, accepts};
    EntityPicker::filter(list, filter, &*accepts(&Target::Object(kind.clone())))
        .into_iter()
        .map(|i| &list[i])
        .collect()
}

/// The list's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ListTab {
    #[default]
    Objects,
    Devices,
}

/// One HA device (or a lone entity) of the devices tab.
#[derive(Clone, Debug)]
pub struct DeviceRow<'a> {
    pub title: String,
    pub entities: Vec<&'a floorlight_protocol::EntityInfo>,
    /// An object of the house binds one of its entities.
    pub placed: bool,
    /// That object.
    pub object: Option<String>,
}

/// The entities grouped by device (a lone entity is its own row), filtered
/// case-insensitively over device, entity names and ids; unplaced devices first, then by
/// title.
pub fn device_rows<'a>(
    list: &'a [floorlight_protocol::EntityInfo],
    house: &House,
    filter: &str,
) -> Vec<DeviceRow<'a>> {
    let needle = filter.trim().to_lowercase();
    let bound = |e: &floorlight_protocol::EntityInfo| {
        house
            .floors
            .iter()
            .flat_map(|f| &f.objects)
            .find(|o| o.entity.as_ref().is_some_and(|b| b.to_ref() == e.id))
            .map(|o| o.id.as_str().to_owned())
    };
    let mut rows: Vec<DeviceRow<'a>> = Vec::new();
    for e in list {
        let row = e.device_id.as_deref().and_then(|k| {
            rows.iter().position(|r| {
                r.entities
                    .first()
                    .is_some_and(|f| f.device_id.as_deref() == Some(k))
            })
        });
        let object = bound(e);
        match row {
            Some(i) => {
                let r = &mut rows[i];
                r.entities.push(e);
                if r.object.is_none() {
                    r.object = object;
                }
            }
            None => rows.push(DeviceRow {
                title: e.device.as_deref().unwrap_or(&e.name).to_owned(),
                entities: vec![e],
                placed: false,
                object,
            }),
        }
    }
    for r in &mut rows {
        r.placed = r.object.is_some();
    }
    if !needle.is_empty() {
        rows.retain(|r| {
            r.title.to_lowercase().contains(&needle)
                || r.entities.iter().any(|e| {
                    e.name.to_lowercase().contains(&needle)
                        || e.id.id.as_str().to_lowercase().contains(&needle)
                })
        });
    }
    rows.sort_by(|a, b| a.placed.cmp(&b.placed).then_with(|| a.title.cmp(&b.title)));
    rows
}

/// One row.
#[derive(Clone, Debug)]
pub struct ObjectRow<'a> {
    pub id: &'a ObjectId,
    /// The entity's friendly name, else its id, else the object id.
    pub name: Cow<'a, str>,
    pub floor: usize,
    pub room: Option<&'a str>,
    /// The entity's state text.
    pub state: Option<&'a str>,
}

/// The rows of `house` matching `filter` (case-insensitive over name, room, entity id and
/// object id), in floor and file order.
pub fn object_rows<'a>(house: &'a House, replica: &'a Replica, filter: &str) -> Vec<ObjectRow<'a>> {
    let needle = filter.trim().to_lowercase();
    let mut out = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        for o in &f.objects {
            let entity = o.entity.as_ref().map(|e| e.to_ref());
            let state = entity.as_ref().and_then(|e| replica.view(e));
            let name: Cow<'a, str> = match (
                state.and_then(|s| attr(&s.attributes, "friendly_name")),
                &o.entity,
            ) {
                (Some(AttrValue::Str(n)), _) => Cow::Owned(n.to_string()),
                (_, Some(e)) => Cow::Borrowed(&e.0),
                (_, None) => Cow::Borrowed(o.id.as_str()),
            };
            let room = floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1))
                .map(|r| r.name.as_str());
            if !needle.is_empty() {
                let hay = [
                    Some(name.as_ref()),
                    room,
                    o.entity.as_ref().map(|e| &*e.0),
                    Some(o.id.as_str()),
                ];
                if !hay
                    .iter()
                    .flatten()
                    .any(|h| h.to_lowercase().contains(&needle))
                {
                    continue;
                }
            }
            out.push(ObjectRow {
                id: &o.id,
                name,
                floor: fi,
                room,
                state: state.map(|s| s.state.as_ref()),
            });
        }
    }
    out
}

/// What the devices tab has to work with.
#[derive(Clone, Copy, Default)]
pub struct DeviceSource<'a> {
    /// HA's entity list, once it arrived.
    pub entities: Option<&'a [floorlight_protocol::EntityInfo]>,
    /// The hub refused the list (not an admin).
    pub refused: bool,
    /// The object selected in the full editor (name, kind): the tab assigns (P7.6.4).
    pub assign_to: Option<(&'a str, &'a floorlight_house::ObjectKind)>,
}

/// The left side panel with the object list.
#[derive(Default)]
pub struct ObjectList {
    pub open: bool,
    pub tab: ListTab,
    /// The devices tab asked for the entity list since it opened.
    requested: bool,
    filter: String,
    /// Row rects of the last frame (tests click them).
    rows: Vec<(ObjectId, egui::Rect)>,
}

impl ObjectList {
    /// The rect of the row of `id` in the last frame.
    pub fn row_rect(&self, id: &str) -> Option<egui::Rect> {
        self.rows
            .iter()
            .find(|(o, _)| o.as_str() == id)
            .map(|(_, r)| *r)
    }

    /// Draws the list as a full page body (P8.3.1; restyled in P8.6.4).
    pub fn show_page(
        &mut self,
        root: &mut egui::Ui,
        i18n: &I18n,
        house: &House,
        replica: &Replica,
        devices: DeviceSource<'_>,
    ) -> Option<ListAction> {
        let tk = crate::ds::tokens(root.ctx());
        let mut action = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tk.bg).inner_margin(egui::Margin {
                left: 20,
                right: 20,
                top: 16,
                bottom: 16,
            }))
            .show(root, |ui| {
                ui.scope_builder(
                    egui::UiBuilder::new().scope_id(egui::Id::unique("list-page-body")),
                    |ui| {
                        action = self.show_contents(ui, i18n, house, replica, devices, false);
                    },
                );
            });
        action
    }

    /// Draws the list into a left `egui::Panel` of `root` (call with the other panels).
    pub fn show(
        &mut self,
        root: &mut egui::Ui,
        i18n: &I18n,
        house: &House,
        replica: &Replica,
        devices: DeviceSource<'_>,
    ) -> Option<ListAction> {
        if !self.open {
            self.rows.clear();
            return None;
        }
        let mut action = None;
        let width = (root.max_rect().width() * 0.3).clamp(220.0, 320.0);
        egui::Panel::left("object-list")
            .resizable(false)
            .exact_size(width)
            .show(root, |ui| {
                action = self.show_contents(ui, i18n, house, replica, devices, true);
            });
        action
    }

    fn show_contents(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        house: &House,
        replica: &Replica,
        devices: DeviceSource<'_>,
        show_close: bool,
    ) -> Option<ListAction> {
        let DeviceSource {
            entities,
            refused,
            assign_to,
        } = devices;
        let mut action = None;
        ui.horizontal(|ui| {
            ui.heading(i18n.t("list-objects"));
            if show_close {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::ds::icon::button(ui, crate::ds::icon::Icon::X, egui::vec2(40.0, 40.0))
                        .on_hover_text(i18n.t("panel-close"))
                        .clicked()
                    {
                        self.open = false;
                    }
                });
            }
        });
        ui.horizontal(|ui| {
            for (t, key) in [
                (ListTab::Objects, "list-objects"),
                (ListTab::Devices, "list-devices"),
            ] {
                if ui.selectable_label(self.tab == t, i18n.t(key)).clicked() {
                    self.tab = t;
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text(i18n.t("list-filter")));
        ui.separator();
        if self.tab == ListTab::Devices {
            self.rows.clear();
            if !self.requested {
                self.requested = true;
                action = Some(ListAction::RequestEntities);
            }
            let Some(list) = entities else {
                ui.weak(i18n.t(if refused {
                    "list-admin-only"
                } else {
                    "list-loading"
                }));
                return action;
            };
            if let Some((object, kind)) = assign_to {
                let mut args = crate::FluentArgs::new();
                args.set("object", object.to_owned());
                ui.label(i18n.t_args("list-assign-hint", Some(&args)));
                let cands = assign_candidates(list, kind, &self.filter);
                if cands.is_empty() {
                    ui.weak(i18n.t("list-no-match"));
                    return action;
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for e in cands {
                        let resp = ui.add_sized(
                            [ui.available_width(), 44.0],
                            egui::Button::new(format!("{}\n{}", e.name, e.id.id.as_str()))
                                .frame(false),
                        );
                        if resp.clicked() {
                            action = Some(ListAction::Assign(e.id.clone()));
                        }
                    }
                });
                return action;
            }
            let rows = device_rows(list, house, &self.filter);
            if rows.is_empty() {
                ui.weak(i18n.t("list-no-match"));
                return action;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for r in &rows {
                    let mark = if r.placed { "•" } else { "·" };
                    let names: Vec<&str> = r.entities.iter().map(|e| &*e.name).collect();
                    let resp = ui.add_sized(
                        [ui.available_width(), 44.0],
                        egui::Button::new(format!("{mark} {}\n{}", r.title, names.join(", ")))
                            .frame(false),
                    );
                    let resp = if r.placed {
                        resp
                    } else {
                        resp.on_hover_text(i18n.t("list-device-unplaced"))
                    };
                    if resp.clicked()
                        && let Some(o) = &r.object
                    {
                        action = Some(ListAction::Focus(o.as_str().into()));
                    }
                }
            });
            return action;
        }
        self.requested = false;
        let rows = object_rows(house, replica, &self.filter);
        self.rows.clear();
        if rows.is_empty() {
            ui.weak(i18n.t(if self.filter.trim().is_empty() {
                "list-empty"
            } else {
                "list-no-match"
            }));
            return action;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for r in &rows {
                let floor = house.floors.get(r.floor).map_or("", |f| f.name.as_str());
                let sub = match r.room {
                    Some(room) => format!("{floor} · {room}"),
                    None => floor.to_owned(),
                };
                let resp = ui.add_sized(
                    [ui.available_width(), 44.0],
                    egui::Button::new(format!(
                        "{}\n{}{}",
                        r.name,
                        sub,
                        r.state.map(|s| format!(" · {s}")).unwrap_or_default()
                    ))
                    .frame(false),
                );
                self.rows.push((r.id.clone(), resp.rect));
                if resp.clicked() {
                    action = Some(ListAction::Focus(r.id.clone()));
                }
            }
        });
        action
    }
}
