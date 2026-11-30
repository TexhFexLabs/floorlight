//! The roof row of the editor's floors window (P7.6.1).

mod common;

use common::text_pos;
use floorlight_house::edit::EditCommand;
use floorlight_house::{FloorId, Roof, RoofKind, from_ron_str};
use floorlight_ui::I18n;
use floorlight_ui::editor::Editor;
use glam::Vec2;

fn two_floors() -> floorlight_house::House {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut upper = h.floors[0].clone();
    upper.id = "og".into();
    upper.name = "Upper".into();
    upper.elevation = 2.6;
    upper.objects.clear();
    for w in &mut upper.walls {
        w.openings.clear();
    }
    h.floors.push(upper);
    h
}

fn pass(
    ctx: &egui::Context,
    editor: &mut Editor,
    i18n: &I18n,
    house: &floorlight_house::House,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| editor.show_floors(ui.ctx(), i18n, house));
    out.textures_delta.clear();
    out
}

fn click(at: egui::Pos2) -> Vec<egui::Event> {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    vec![egui::Event::PointerMoved(at), button(true), button(false)]
}

#[test]
fn top_floor_gets_a_roof_row_and_gable_sets_a_roof() {
    let house = two_floors();
    assert_eq!(floorlight_ui::editor::top_floor(&house), Some(1));
    let i18n = I18n::new("en");
    let ctx = egui::Context::default();
    let mut editor = Editor::new(&house, Vec2::new(1280.0, 800.0));
    editor.floors_open = true;
    pass(&ctx, &mut editor, &i18n, &house, vec![]);
    let out = pass(&ctx, &mut editor, &i18n, &house, vec![]);
    assert!(
        text_pos(&out, "Roof over “Upper”").is_some(),
        "the roof row names the top floor"
    );
    let gable = text_pos(&out, "Gable").expect("a gable button");
    pass(&ctx, &mut editor, &i18n, &house, click(gable));
    let set: Vec<_> = editor
        .pending
        .iter()
        .filter_map(|c| match c {
            EditCommand::SetRoof { floor, roof } => Some((floor.clone(), *roof)),
            _ => None,
        })
        .collect();
    assert_eq!(set.len(), 1, "{:?}", editor.pending);
    assert_eq!(set[0].0, FloorId::from("og"));
    assert!(matches!(
        set[0].1,
        Some(Roof {
            kind: RoofKind::Gable { .. },
            ..
        })
    ));
    assert!(set[0].1.unwrap().is_valid());
}

#[test]
fn switching_the_roof_kind_keeps_the_overhang() {
    use floorlight_ui::editor::{RoofChoice, roof_of_choice};
    let gable = Some(Roof {
        kind: RoofKind::Gable {
            ridge_deg: 90.0,
            pitch_deg: 40.0,
        },
        overhang: 0.8,
    });
    let flat = roof_of_choice(gable, RoofChoice::Flat).unwrap();
    assert!(matches!(flat.kind, RoofKind::Flat { .. }));
    assert_eq!(flat.overhang, 0.8);
    assert!(flat.is_valid());
    assert_eq!(roof_of_choice(gable, RoofChoice::None), None);
    assert_eq!(roof_of_choice(gable, RoofChoice::Gable), gable, "unchanged");
    let fresh = roof_of_choice(None, RoofChoice::Gable).unwrap();
    assert!(fresh.is_valid());
    assert_eq!(RoofChoice::of(gable), RoofChoice::Gable);
    assert_eq!(RoofChoice::of(None), RoofChoice::None);
}
