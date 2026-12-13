//! A dropdown (design system v2 §4): a [`super::Select`] field that opens a popover menu of
//! [`super::MenuItem`]s under it. It replaces egui's `ComboBox` everywhere.

use egui::Ui;

use super::{MenuItem, Select};
use crate::ds::surfaces::{Popover, PopoverPlace};

/// A dropdown over `items` (value, label); `value` is the selection. Returns `true` when
/// the user picked another item.
pub struct Dropdown<'a, K: Clone + PartialEq> {
    id: egui::Id,
    value: &'a mut Option<K>,
    items: &'a [(K, String)],
    placeholder: &'a str,
    width: Option<f32>,
}

impl<'a, K: Clone + PartialEq> Dropdown<'a, K> {
    pub fn new(
        id: impl std::hash::Hash + std::fmt::Debug,
        value: &'a mut Option<K>,
        items: &'a [(K, String)],
    ) -> Self {
        Self {
            id: egui::Id::unique("ds-dropdown").with(id),
            value,
            items,
            placeholder: "–",
            width: None,
        }
    }

    /// The text shown while nothing is selected.
    pub fn placeholder(mut self, p: &'a str) -> Self {
        self.placeholder = p;
        self
    }

    /// The field's width (default: the available width).
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    pub fn show(self, ui: &mut Ui) -> bool {
        let mut open = ui.data(|d| d.get_temp::<bool>(self.id)).unwrap_or(false);
        let label = self
            .value
            .as_ref()
            .and_then(|v| self.items.iter().find(|(k, _)| k == v))
            .map_or(self.placeholder, |(_, l)| l.as_str());
        let w = self.width.unwrap_or_else(|| ui.available_width());
        let resp = ui
            .allocate_ui(egui::vec2(w, 0.0), |ui| {
                ui.set_width(w);
                Select::new(label).open(open).show(ui)
            })
            .inner;
        if resp.clicked() {
            open = !open;
        }
        let mut changed = false;
        let mut picked = None;
        Popover::new(self.id.with("menu"), resp.rect)
            .width(resp.rect.width().max(200.0))
            .place(PopoverPlace::Below)
            .show(ui.ctx(), &mut open, |ui| {
                for (k, l) in self.items {
                    let on = self.value.as_ref() == Some(k);
                    if MenuItem::new(l).selected(on).show(ui).clicked() {
                        picked = Some(k.clone());
                    }
                }
            });
        if let Some(k) = picked {
            changed = self.value.as_ref() != Some(&k);
            *self.value = Some(k);
            open = false;
        }
        ui.data_mut(|d| d.insert_temp(self.id, open));
        changed
    }
}
