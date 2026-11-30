//! The trigger bar's entities (P7.1.4): add from the house's scenes, scripts and
//! buttons, remove with ×. One undo step per change.

use floorlight_house::edit::EditCommand;
use floorlight_house::{Entity, House};
use floorlight_protocol::EntityInfo;

use super::Editor;
use crate::I18n;
use crate::devices::TRIGGER_DOMAINS;

/// The entities `list` offers for the bar: trigger domains, not yet in `current`, by name.
pub fn trigger_candidates<'a>(list: &'a [EntityInfo], current: &[Entity]) -> Vec<&'a EntityInfo> {
    let mut v: Vec<&EntityInfo> = list
        .iter()
        .filter(|e| TRIGGER_DOMAINS.contains(&e.id.domain()))
        .filter(|e| !current.iter().any(|c| c.to_ref() == e.id))
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

impl Editor {
    pub fn show_triggers(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        house: &House,
        list: Option<&[EntityInfo]>,
    ) {
        if !self.triggers_open {
            return;
        }
        let mut open = true;
        let mut next: Option<Vec<Entity>> = None;
        egui::Window::new(i18n.t("triggers-title"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(i18n.t("triggers-hint"));
                for (i, t) in house.triggers.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let name = list
                            .and_then(|l| l.iter().find(|e| e.id == t.to_ref()))
                            .map_or(t.0.as_ref(), |e| e.name.as_ref());
                        ui.label(name);
                        if ui.small_button("×").clicked() {
                            let mut v = house.triggers.clone();
                            v.remove(i);
                            next = Some(v);
                        }
                    });
                }
                if let Some(list) = list {
                    let candidates = trigger_candidates(list, &house.triggers);
                    egui::ComboBox::from_id_salt("trigger-add")
                        .selected_text(i18n.t("triggers-add"))
                        .show_ui(ui, |ui| {
                            for e in candidates {
                                if ui.selectable_label(false, e.name.as_ref()).clicked() {
                                    let mut v = house.triggers.clone();
                                    v.push(Entity(e.id.id.0.clone()));
                                    next = Some(v);
                                }
                            }
                        });
                }
            });
        if !open {
            self.triggers_open = false;
        }
        if let Some(triggers) = next {
            self.pending.push(EditCommand::SetTriggers { triggers });
        }
    }
}
