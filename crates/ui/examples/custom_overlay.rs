//! A minimal [`OverlayWidget`]: a fixed note pinned above a point of the ground floor.
//! Widgets are placed by the overlay layout (distance fade, collisions by priority); the
//! widget only says where it is, how big it is and draws itself. See `docs/dev/extending.md`.

use floorlight_core::Replica;
use floorlight_house::{House, Units};
use floorlight_protocol::EntityRef;
use floorlight_ui::overlay::{Importance, OverlayCtx, OverlaySet, OverlayWidget};
use glam::Vec3;

struct Note {
    anchor: Vec3,
    text: &'static str,
}

impl OverlayWidget for Note {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }

    fn priority(&self) -> u8 {
        5 // below room labels and climate badges: notes give way in a collision
    }

    fn importance(&self, _replica: &Replica) -> Importance {
        Importance::Normal
    }

    fn size_hint(&self) -> egui::Vec2 {
        egui::vec2(120.0, 24.0)
    }

    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        ui.label(
            egui::RichText::new(self.text).color(egui::Color32::WHITE.gamma_multiply(ctx.alpha)),
        );
    }

    fn floor(&self) -> usize {
        0
    }

    fn entities(&self) -> &[EntityRef] {
        &[] // static text: live traffic never redraws it
    }
}

fn main() {
    let house = House {
        area_map: Vec::new(),
        energy: None,
        people: Vec::new(),
        schema: 1,
        name: "Demo".into(),
        north_deg: 0.0,
        units: Units::Metric,
        floors: Vec::new(),
        views: Vec::new(),
        triggers: Vec::new(),
    };
    let note = Note {
        anchor: Vec3::new(1.0, 1.0, 1.2),
        text: "Water main",
    };
    let set = OverlaySet::with_widgets(&house, vec![Box::new(note)]);
    assert_eq!(set.len(), 1);
    println!("{} overlay(s) in the set", set.len());
}
