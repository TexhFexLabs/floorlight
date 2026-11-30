//! An overlay widget of your own (docs/dev/extending.md): a badge with an entity's state
//! above an anchor. Build: `cargo build -p floorlight-ui --example custom_overlay`.

use floorlight_core::Replica;
use floorlight_protocol::{EntityRef, SourceId};
use floorlight_ui::overlay::{Importance, OverlayCtx, OverlaySet, OverlayWidget};
use glam::Vec3;

struct StateBadge {
    anchor: Vec3,
    entity: [EntityRef; 1],
}

impl OverlayWidget for StateBadge {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        15
    }
    fn importance(&self, _: &Replica) -> Importance {
        Importance::Normal
    }
    /// Constant on screen; the layout needs it before painting.
    fn size_hint(&self) -> egui::Vec2 {
        egui::vec2(90.0, 24.0)
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let text = ctx.replica.view(&self.entity[0]).map_or("–", |s| &*s.state);
        floorlight_ui::style::card(ui, |ui| {
            ui.label(text);
        });
    }
    fn floor(&self) -> usize {
        0
    }
    /// The redraw policy redraws only when these change.
    fn entities(&self) -> &[EntityRef] {
        &self.entity
    }
}

fn main() {
    let house =
        floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
            .expect("the example house");
    let badge = StateBadge {
        anchor: Vec3::new(2.5, 2.0, 2.0),
        entity: [EntityRef::new(SourceId(0), "sun.sun")],
    };
    let set = OverlaySet::with_widgets(&house, vec![Box::new(badge)]);
    println!("{} overlay", set.len());
}
