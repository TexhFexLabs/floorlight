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

/// The left side panel with the object list.
#[derive(Default)]
pub struct ObjectList {
    pub open: bool,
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

    /// Draws the list into a left `egui::Panel` of `root` (call with the other panels).
    pub fn show(
        &mut self,
        root: &mut egui::Ui,
        i18n: &I18n,
        house: &House,
        replica: &Replica,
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
                ui.horizontal(|ui| {
                    ui.heading(i18n.t("list-objects"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new("✕").min_size(egui::vec2(40.0, 40.0)))
                            .on_hover_text(i18n.t("panel-close"))
                            .clicked()
                        {
                            self.open = false;
                        }
                    });
                });
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter).hint_text(i18n.t("list-filter")),
                );
                ui.separator();
                let rows = object_rows(house, replica, &self.filter);
                self.rows.clear();
                if rows.is_empty() {
                    ui.weak(i18n.t(if self.filter.trim().is_empty() {
                        "list-empty"
                    } else {
                        "list-no-match"
                    }));
                    return;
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
            });
        action
    }
}
