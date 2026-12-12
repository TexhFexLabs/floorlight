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
    /// Toggle this switchable entity (the list's inline switch, P8.6.4).
    Toggle(floorlight_protocol::EntityRef),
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
    /// Devices no object binds (P8.6.4).
    Unplaced,
}

/// Drops the devices with an entity on a floor or in a room this device hides (P10.6.3).
pub fn retain_shown(rows: &mut Vec<DeviceRow<'_>>, hidden: Option<&crate::hidden::Hidden>) {
    if let Some(h) = hidden.filter(|h| !h.is_empty()) {
        rows.retain(|r| !r.entities.iter().any(|e| h.entity(&e.id)));
    }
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
    /// The room is an outdoor area (P9.3): listed under "Outdoors".
    pub outdoor: bool,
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
            let at = floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1));
            let room = at.map(|r| r.name.as_str());
            let outdoor = at.is_some_and(|r| r.outdoor);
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
                outdoor,
                state: state.map(|s| s.state.as_ref()),
            });
        }
    }
    out
}

/// The rooms of one floor (in the order they first appear, outdoor areas last) and their
/// rows.
type FloorGroup<'r, 'a> = (usize, Vec<RoomGroup<'r, 'a>>);

/// One room's rows: (room name, outdoor, rows).
type RoomGroup<'r, 'a> = (Option<&'a str>, bool, Vec<&'r ObjectRow<'a>>);

/// Floors in order, and in each the rooms in the order they first appear; the outdoor
/// areas follow the rooms (P9.3).
fn group_rows<'r, 'a>(rows: &'r [ObjectRow<'a>]) -> Vec<FloorGroup<'r, 'a>> {
    let mut groups: Vec<FloorGroup<'r, 'a>> = Vec::new();
    for r in rows {
        if groups.last().is_none_or(|g| g.0 != r.floor) {
            groups.push((r.floor, Vec::new()));
        }
        let rooms = &mut groups.last_mut().expect("pushed").1;
        match rooms.iter_mut().find(|(room, _, _)| *room == r.room) {
            Some((_, _, list)) => list.push(r),
            None => rooms.push((r.room, r.outdoor, vec![r])),
        }
    }
    for (_, rooms) in &mut groups {
        // stable: the file order stays within each part
        rooms.sort_by_key(|(_, outdoor, _)| *outdoor);
    }
    groups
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
    /// Entities of floors and rooms this device hides are not listed (P10.6.3).
    pub hidden: Option<&'a crate::hidden::Hidden>,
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
    /// The inline switches of the last frame (tests click them).
    switches: Vec<(ObjectId, egui::Rect)>,
}

impl ObjectList {
    /// The rect of the inline switch of `id` in the last frame.
    pub fn switch_rect(&self, id: &str) -> Option<egui::Rect> {
        self.switches
            .iter()
            .find(|(o, _)| o.as_str() == id)
            .map(|(_, r)| *r)
    }

    /// The rect of the row of `id` in the last frame.
    pub fn row_rect(&self, id: &str) -> Option<egui::Rect> {
        self.rows
            .iter()
            .find(|(o, _)| o.as_str() == id)
            .map(|(_, r)| *r)
    }

    /// Draws the list as a full page (P8.3.1; the design's layout in P8.6.4): a title with
    /// the tabs and the search, then the objects grouped by floor and room (rows with the
    /// state, an inline switch and "Show in 3D"), the devices, or the unplaced devices.
    pub fn show_page(
        &mut self,
        root: &mut egui::Ui,
        i18n: &I18n,
        house: &House,
        replica: &Replica,
        devices: DeviceSource<'_>,
    ) -> Option<ListAction> {
        let t = crate::ds::tokens(root.ctx());
        let mut action = None;
        let phone = crate::ds::layout::Breakpoint::of(root.ctx().content_rect().size())
            == crate::ds::layout::Breakpoint::Phone;
        let my = if phone { t.space[3] } else { t.space[4] };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(t.bg).inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: my as i8,
                bottom: t.space[3] as i8,
            }))
            .show(root, |ui| {
                ui.scope_builder(
                    egui::UiBuilder::new().scope_id(egui::Id::unique("list-page-body")),
                    |ui| {
                        // a centred column, at most the page width (design system v2)
                        crate::ds::layout::page_column(ui, t.width.page, |ui| {
                            action = self.page_body(ui, i18n, house, replica, devices);
                        });
                    },
                );
            });
        action
    }

    fn page_body(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        house: &House,
        replica: &Replica,
        devices: DeviceSource<'_>,
    ) -> Option<ListAction> {
        use crate::ds::text;
        let t = crate::ds::tokens(ui.ctx());
        let mut action = None;
        let rows_all = object_rows(house, replica, "");
        let mut args = crate::FluentArgs::new();
        args.set("n", rows_all.len() as i64);
        ui.label(text::eyebrow(
            i18n.t_args("list-eyebrow", Some(&args)).as_ref(),
            &t,
        ));
        ui.add_space(t.space[0]);
        ui.label(text::display(i18n.t("list-title").into_owned(), &t, false));
        ui.add_space(t.space[3]);
        let l_obj = i18n.t("list-objects");
        let l_dev = i18n.t("list-devices");
        let l_unp = i18n.t("list-unplaced");
        let opts = [
            (ListTab::Objects, l_obj.as_ref()),
            (ListTab::Devices, l_dev.as_ref()),
            (ListTab::Unplaced, l_unp.as_ref()),
        ];
        let filter_hint = i18n.t("list-filter");
        if ui.available_width() < 640.0 {
            // phone: the tabs, then the search field under them (P8.8.1)
            crate::ds::widgets::Segmented::new("list-tabs", &mut self.tab, &opts).show(ui);
            ui.add_space(t.space[2]);
            crate::ds::widgets::TextField::new(&mut self.filter)
                .placeholder(&filter_hint)
                .show(ui);
        } else {
            ui.horizontal(|ui| {
                crate::ds::widgets::Segmented::new("list-tabs", &mut self.tab, &opts).show(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    crate::ds::widgets::TextField::new(&mut self.filter)
                        .placeholder(&filter_hint)
                        .width(260.0)
                        .show(ui);
                    crate::ds::icon::show(ui, crate::ds::icon::Icon::Search, 16.0, t.dim);
                });
            });
        }
        ui.add_space(t.space[4]);
        self.rows.clear();
        self.switches.clear();
        if self.tab != ListTab::Objects {
            if !self.requested {
                self.requested = true;
                action = Some(ListAction::RequestEntities);
            }
            let Some(list) = devices.entities else {
                ui.label(
                    text::small(
                        i18n.t(if devices.refused {
                            "list-admin-only"
                        } else {
                            "list-loading"
                        })
                        .as_ref(),
                        &t,
                    )
                    .color(t.dim),
                );
                return action;
            };
            let mut rows = device_rows(list, house, &self.filter);
            retain_shown(&mut rows, devices.hidden);
            if self.tab == ListTab::Unplaced {
                rows.retain(|r| !r.placed);
            }
            if rows.is_empty() {
                crate::ds::surfaces::EmptyState::new(
                    crate::ds::icon::Icon::List,
                    i18n.t("list-no-match").as_ref(),
                    "",
                )
                .show(ui);
                return action;
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    crate::ds::surfaces::Card::new().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (i, r) in rows.iter().enumerate() {
                            if i > 0 {
                                crate::ds::surfaces::Section::separator(ui);
                            }
                            // Expressive: rows enter one after another (P8.8.3)
                            let enter = crate::ds::motion::stagger(
                                ui.ctx(),
                                egui::Id::unique(("list-entity-row", i)),
                                i,
                            );
                            ui.horizontal(|ui| {
                                ui.multiply_opacity(enter);
                                ui.set_min_height(t.touch(40.0));
                                crate::ds::surfaces::StatusDot::new(if r.placed {
                                    t.ok
                                } else {
                                    t.faint
                                })
                                .size(6.0)
                                .show(ui);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(text::body(&r.title, &t));
                                    let names: Vec<&str> =
                                        r.entities.iter().map(|e| &*e.name).collect();
                                    ui.add(
                                        egui::Label::new(
                                            text::small(names.join(", "), &t).color(t.dim),
                                        )
                                        .truncate(),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if let Some(o) = &r.object {
                                            if crate::ds::widgets::Button::new(
                                                &i18n.t("list-show-3d"),
                                            )
                                            .kind(crate::ds::widgets::ButtonKind::Ghost)
                                            .size(crate::ds::widgets::ButtonSize::S)
                                            .icon(crate::ds::icon::Icon::Box)
                                            .show(ui)
                                            .clicked()
                                            {
                                                action = Some(ListAction::Focus(o.as_str().into()));
                                            }
                                        } else {
                                            crate::ds::surfaces::Pill::new(
                                                &i18n.t("list-device-unplaced-pill"),
                                                t.dim,
                                            )
                                            .show(ui);
                                        }
                                    },
                                );
                            });
                        }
                    });
                });
            return action;
        }
        self.requested = false;
        let rows = object_rows(house, replica, &self.filter);
        if rows.is_empty() {
            crate::ds::surfaces::EmptyState::new(
                crate::ds::icon::Icon::List,
                i18n.t(if self.filter.trim().is_empty() {
                    "list-empty"
                } else {
                    "list-no-match"
                })
                .as_ref(),
                "",
            )
            .show(ui);
            return action;
        }
        let groups = group_rows(&rows);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // the running row number for the staggered entry (P8.8.3)
                let mut nr = 0;
                for (fi, rooms) in &groups {
                    let n: usize = rooms.iter().map(|(_, _, l)| l.len()).sum();
                    let name = house.floors.get(*fi).map_or("", |f| f.name.as_str());
                    ui.add_space(t.space[2]);
                    ui.label(text::eyebrow(&format!("{name} · {n}"), &t));
                    ui.add_space(t.space[1]);
                    let mut heading = false;
                    for (room, outdoor, list) in rooms {
                        // the outdoor areas under their own heading (P9.3, ADR 0051)
                        if *outdoor && !heading {
                            heading = true;
                            ui.label(text::eyebrow(&i18n.t("list-outdoors"), &t));
                            ui.add_space(t.space[1]);
                        }
                        let room_name =
                            room.map_or_else(|| i18n.t("list-no-room").into_owned(), str::to_owned);
                        ui.label(
                            text::small(format!("{room_name} · {}", list.len()), &t).color(t.dim),
                        );
                        ui.add_space(t.space[0] * 0.5);
                        crate::ds::surfaces::Card::new().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            // rows sit flush, divided by hairlines (design system v2 table)
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (k, row) in list.iter().enumerate() {
                                if k > 0 {
                                    crate::ds::surfaces::Section::separator(ui);
                                }
                                let enter = crate::ds::motion::stagger(
                                    ui.ctx(),
                                    egui::Id::unique(("list-object-row", nr)),
                                    nr,
                                );
                                nr += 1;
                                let a = ui
                                    .scope(|ui| {
                                        ui.multiply_opacity(enter);
                                        self.object_row(ui, row, house, replica, i18n)
                                    })
                                    .inner;
                                if let Some(a) = a {
                                    action = Some(a);
                                }
                            }
                        });
                        ui.add_space(t.space[3]);
                    }
                }
            });
        action
    }

    /// One object row: icon, name and sub line, state, inline switch, "Show in 3D".
    fn object_row(
        &mut self,
        ui: &mut egui::Ui,
        r: &ObjectRow<'_>,
        house: &House,
        replica: &Replica,
        i18n: &I18n,
    ) -> Option<ListAction> {
        use crate::ds::text;
        let t = crate::ds::tokens(ui.ctx());
        let mut action = None;
        let object = house
            .floors
            .get(r.floor)
            .and_then(|f| f.objects.iter().find(|o| &o.id == r.id));
        let entity = object.and_then(|o| o.entity.as_ref()).map(|e| e.to_ref());
        let state = entity.as_ref().and_then(|e| replica.view(e));
        let w = ui.available_width();
        // phone (P8.8.1): a two-line card, the state under the name, no Show-in-3D button
        // (a tap on the card shows the object in 3D)
        let narrow = w < 520.0;
        // the phone card is as tall as its lines: name, entity id, state
        let lines = 1 + usize::from(entity.is_some()) + usize::from(state.is_some());
        let h = if narrow {
            t.touch(44.0).max(14.0 + lines as f32 * 18.0)
        } else if entity.is_some() {
            t.touch(48.0)
        } else {
            t.touch(40.0)
        };
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
        self.rows.push((r.id.clone(), rect));
        if resp.hovered() {
            ui.painter().rect_filled(
                rect.expand2(egui::vec2(6.0, 2.0)),
                t.radius.button,
                crate::ds::color::alpha(t.text, 0.03),
            );
        }
        if resp.clicked() {
            action = Some(ListAction::Focus(r.id.clone()));
        }
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut child;
        let icon = match object.map(|o| &o.kind) {
            Some(floorlight_house::ObjectKind::Lamp(_)) => crate::ds::icon::Icon::Lamp,
            Some(floorlight_house::ObjectKind::Server) => crate::ds::icon::Icon::Server,
            _ => match entity.as_ref().map(|e| e.domain()) {
                Some("light") => crate::ds::icon::Icon::Lightbulb,
                Some("media_player") => crate::ds::icon::Icon::Tv,
                Some("sensor") => crate::ds::icon::Icon::Activity,
                Some("fan") => crate::ds::icon::Icon::Fan,
                Some("lock") => crate::ds::icon::Icon::Lock,
                Some("climate") => crate::ds::icon::Icon::Thermometer,
                Some("cover") => crate::ds::icon::Icon::Blinds,
                Some("switch" | "input_boolean") => crate::ds::icon::Icon::Power,
                _ => crate::ds::icon::Icon::Box,
            },
        };
        crate::ds::icon::show(ui, icon, 16.0, t.dim);
        ui.add_space(t.space[0] * 1.5);
        let word = state.map(|s| state_word(s, i18n, &t));
        // the text block, centred in the row (a vertical layout starts at the top)
        let text_h = t.size.body * 1.35
            + if entity.is_some() {
                t.size.small * 1.3 + 1.0
            } else {
                0.0
            }
            + if narrow && word.is_some() { 20.0 } else { 0.0 };
        let pad = ((h - text_h) / 2.0).max(0.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add_space(pad);
            ui.label(text::body(display_name(r.name.as_ref()), &t));
            if let Some(e) = &entity {
                ui.label(
                    text::mono(e.id.as_str(), &t)
                        .color(t.faint)
                        .size(t.size.small - 1.0),
                );
            }
            if narrow && let Some((word, color)) = &word {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    crate::ds::surfaces::StatusDot::new(*color)
                        .size(6.0)
                        .show(ui);
                    ui.label(text::mono(word.as_str(), &t).color(if *color == t.dim {
                        t.text
                    } else {
                        *color
                    }));
                });
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !narrow
                && crate::ds::widgets::Button::new(&i18n.t("list-show-3d"))
                    .kind(crate::ds::widgets::ButtonKind::Ghost)
                    .size(crate::ds::widgets::ButtonSize::S)
                    .icon(crate::ds::icon::Icon::Box)
                    .show(ui)
                    .clicked()
            {
                action = Some(ListAction::Focus(r.id.clone()));
            }
            if let Some(e) = entity
                .as_ref()
                .filter(|e| crate::search::switchable(e))
                .filter(|_| state.is_some_and(|s| matches!(&*s.state, "on" | "off")))
            {
                let mut on = state.is_some_and(|s| &*s.state == "on");
                let r2 = crate::ds::widgets::Switch::new(&mut on).show(ui);
                self.switches.push((r.id.clone(), r2.rect));
                if r2.changed() {
                    action = Some(ListAction::Toggle(e.clone()));
                }
            }
            if !narrow && let Some((word, color)) = word {
                ui.add_space(t.space[2]);
                ui.label(text::mono(word, &t).color(if color == t.dim { t.text } else { color }));
                crate::ds::surfaces::StatusDot::new(color)
                    .size(6.0)
                    .show(ui);
            }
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
            hidden,
        } = devices;
        let mut action = None;
        let t = crate::ds::tokens(ui.ctx());
        ui.horizontal(|ui| {
            ui.label(crate::ds::text::title(i18n.t("list-objects"), &t));
            if show_close {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::ds::widgets::IconButton::new(crate::ds::icon::Icon::X)
                        .tooltip(i18n.t("panel-close").as_ref())
                        .show(ui)
                        .clicked()
                    {
                        self.open = false;
                    }
                });
            }
        });
        let l_obj = i18n.t("list-objects");
        let l_dev = i18n.t("list-devices");
        let opts = [
            (ListTab::Objects, l_obj.as_ref()),
            (ListTab::Devices, l_dev.as_ref()),
        ];
        crate::ds::widgets::Segmented::new("list-side-tabs", &mut self.tab, &opts).show(ui);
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
                        let resp = crate::ds::nav::palette::result_row_two_line(
                            ui,
                            None,
                            &e.name,
                            e.id.id.as_str(),
                            false,
                            &t,
                        );
                        if resp.clicked() {
                            action = Some(ListAction::Assign(e.id.clone()));
                        }
                    }
                });
                return action;
            }
            let mut rows = device_rows(list, house, &self.filter);
            retain_shown(&mut rows, hidden);
            if rows.is_empty() {
                ui.weak(i18n.t("list-no-match"));
                return action;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for r in &rows {
                    let names: Vec<&str> = r.entities.iter().map(|e| &*e.name).collect();
                    let icon = if r.placed {
                        crate::ds::icon::Icon::Box
                    } else {
                        crate::ds::icon::Icon::SquareDashed
                    };
                    let resp = crate::ds::nav::palette::result_row_two_line(
                        ui,
                        Some(icon),
                        &r.title,
                        &names.join(", "),
                        false,
                        &t,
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
                let state = r
                    .state
                    .map(|s| {
                        // numbers through the shared formatter (F6)
                        match s.trim().parse::<f64>() {
                            Ok(v) if v.is_finite() => format!(
                                " · {}",
                                crate::overlay::format::number(v, 2, true, i18n.lang())
                            ),
                            _ => format!(" · {s}"),
                        }
                    })
                    .unwrap_or_default();
                let resp = crate::ds::nav::palette::result_row_two_line(
                    ui,
                    None,
                    &display_name(r.name.as_ref()),
                    &format!("{sub}{state}"),
                    false,
                    &t,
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

/// The state word of a list row and its colour (the dot's and, unless dim, the text's).
fn state_word(
    s: &floorlight_protocol::EntityState,
    i18n: &I18n,
    t: &crate::ds::Tokens,
) -> (String, egui::Color32) {
    match &*s.state {
        "unavailable" | "unknown" => (i18n.t("panel-state-unavailable").into_owned(), t.alert),
        "on" | "playing" | "open" => (i18n.state_word(&s.state).into_owned(), t.ok),
        _ if crate::overlay::format::numeric(s).is_some() => {
            let mut v = String::new();
            crate::overlay::format::format_value(
                &mut v,
                s,
                crate::overlay::format::kind_of(s),
                i18n.lang(),
            );
            (v, t.dim)
        }
        other => (i18n.state_word(other).into_owned(), t.dim),
    }
}

/// A readable name for an object that only has its id (`couch_table` → `Couch table`):
/// underscores become spaces and the first letter is upper case; real names stay.
pub fn display_name(name: &str) -> std::borrow::Cow<'_, str> {
    let looks_like_id = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && name.chars().next().is_some_and(char::is_lowercase);
    if !looks_like_id {
        return std::borrow::Cow::Borrowed(name);
    }
    let spaced = name.replace(['_', '-'], " ");
    let mut c = spaced.chars();
    match c.next() {
        Some(f) => std::borrow::Cow::Owned(f.to_uppercase().chain(c).collect()),
        None => std::borrow::Cow::Borrowed(name),
    }
}

#[cfg(test)]
mod display_name_tests {
    use super::display_name;

    #[test]
    fn ids_read_as_names_and_names_stay() {
        assert_eq!(display_name("couch_table"), "Couch table");
        assert_eq!(display_name("sofa"), "Sofa");
        assert_eq!(display_name("Wohnzimmer Sonos"), "Wohnzimmer Sonos");
        assert_eq!(display_name("tv_board2"), "Tv board2");
        assert_eq!(display_name(""), "");
    }
}
