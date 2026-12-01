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
        let title = i18n.t("triggers-title");
        crate::ds::surfaces::Dialog::new("triggers", &title)
            .width(320.0)
            .floating(egui::Align2::LEFT_BOTTOM, egui::vec2(140.0, -48.0))
            .open(&mut open)
            .show(ctx, |ui| {
                let t = crate::ds::tokens(ui.ctx());
                ui.label(crate::ds::text::small(i18n.t("triggers-hint"), &t));
                let remove = i18n.t("editor-clear");
                for (i, tr) in house.triggers.iter().enumerate() {
                    let name = list
                        .and_then(|l| l.iter().find(|e| e.id == tr.to_ref()))
                        .map_or(tr.0.as_ref(), |e| e.name.as_ref());
                    super::form::row(ui, &t, name, |ui| {
                        if crate::ds::widgets::IconButton::new(crate::ds::icon::Icon::X)
                            .tooltip(&remove)
                            .show(ui)
                            .clicked()
                        {
                            let mut v = house.triggers.clone();
                            v.remove(i);
                            next = Some(v);
                        }
                    });
                }
                if let Some(list) = list {
                    let candidates = trigger_candidates(list, &house.triggers);
                    let names: Vec<String> =
                        candidates.iter().map(|e| e.name.to_string()).collect();
                    let open_id = egui::Id::unique("trigger-add-open");
                    let mut open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
                    if let Some(i) = crate::panels::settings::select_menu(
                        ui,
                        "trigger-add",
                        &i18n.t("triggers-add"),
                        &names,
                        &mut open,
                    ) {
                        let mut v = house.triggers.clone();
                        v.push(Entity::from_ref(&candidates[i].id));
                        next = Some(v);
                    }
                    ui.data_mut(|d| d.insert_temp(open_id, open));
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
