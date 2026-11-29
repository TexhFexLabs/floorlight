//! Shared headless shell harness for the UI layout tests (phase 6 plan, Task 5.F.0).
#![allow(dead_code)]

use std::sync::Arc;

use floorlight_core::{IN_PROC_CAPACITY, ServerEnd, Waker, in_proc_pair};
use floorlight_house::House;
use floorlight_protocol::{
    AttrValue, ConnectionState, EntityRef, EntityState, ServerMsg, SourceId,
};
use floorlight_render::OrbitCamera;
use floorlight_ui::I18n;
use floorlight_ui::app::host::{DevicePrefs, Host};
use floorlight_ui::app::shell::{Scene, Shell, UiState};
use floorlight_ui::app::state::{AppState, house_bounds};

pub fn eref(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

pub fn state(s: &str, attrs: &[(&str, &str)]) -> EntityState {
    EntityState {
        state: s.into(),
        attributes: attrs
            .iter()
            .map(|(k, v)| ((*k).into(), AttrValue::Str((*v).into())))
            .collect(),
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

/// A host with no window: egui input is a plain screen rect plus queued events.
#[derive(Default)]
pub struct FakeHost {
    pub redraws: u32,
    pub size: (f32, f32),
    pub events: Vec<egui::Event>,
    pub prefs: DevicePrefs,
    pub time: f64,
}

impl Host for FakeHost {
    fn request_redraw(&mut self) {
        self.redraws += 1;
    }
    fn egui_input(&mut self) -> egui::RawInput {
        self.time += 1.0 / 60.0;
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(self.size.0, self.size.1),
            )),
            time: Some(self.time),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        }
    }
    fn egui_output(&mut self, _: egui::PlatformOutput) {}
    fn save_conflict(&mut self, _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn unix_ms(&self) -> u64 {
        0
    }
    fn prefs(&mut self) -> DevicePrefs {
        self.prefs
    }
    fn set_prefs(&mut self, prefs: &DevicePrefs) {
        self.prefs = *prefs;
    }
}

pub fn minimal_house() -> House {
    floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap()
}

/// A connected shell for `house` at `size` (logical px, scale 1) with `entities` applied.
pub fn shell_with(
    house: House,
    size: (u32, u32),
    entities: Vec<(EntityRef, EntityState)>,
    lang: &str,
) -> (Shell, ServerEnd, FakeHost) {
    let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), IN_PROC_CAPACITY);
    let geometry = floorlight_house::build_geometry(&house).unwrap();
    let app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    let mut shell = Shell::new(
        app,
        client,
        Scene {
            house,
            geometry,
            rev: 1,
        },
        UiState::new(I18n::new(lang)),
    );
    shell.set_window(size, 1.0);
    let mut host = FakeHost {
        size: (size.0 as f32, size.1 as f32),
        ..Default::default()
    };
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server.send(ServerMsg::Snapshot { entities }).unwrap();
    shell.wake(0, &mut host);
    (shell, server, host)
}

/// The rect of the egui area or window with `id` (an `egui::Id::new` source) after the last pass.
pub fn area_rect(shell: &Shell, id: &str) -> Option<egui::Rect> {
    shell
        .egui_ctx()
        .memory(|m| m.area_rect(egui::Id::unique(id)))
}

pub fn disjoint(a: egui::Rect, b: egui::Rect) -> bool {
    !a.intersects(b) || a.intersect(b).area() <= 0.0
}

/// `minimal.ron` with a second floor on top (a copy of the ground floor).
pub fn two_floor_house() -> House {
    let mut h = minimal_house();
    let mut upper = h.floors[0].clone();
    upper.id = floorlight_house::FloorId::from("og");
    upper.name = "Upper floor".into();
    upper.elevation = 2.6;
    upper.objects.clear();
    h.floors.push(upper);
    h
}

/// Two UI passes, so areas know their size from the first one.
pub fn settle(shell: &mut Shell, host: &mut FakeHost) {
    shell.ui_pass_for_test(16, host);
    shell.ui_pass_for_test(32, host);
}

/// Every text galley painted in `out`.
pub fn texts(out: &egui::FullOutput) -> Vec<String> {
    let mut v = Vec::new();
    for s in &out.shapes {
        collect(&s.shape, &mut v);
    }
    v
}

fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

/// `minimal.ron` with extra object lines added to the ground floor.
pub fn house_with_objects(extra: &str) -> House {
    let src = include_str!("../../../../examples/houses/minimal.ron").replace(
        "                Object(id: \"sofa\"",
        &format!("{extra}\n                Object(id: \"sofa\""),
    );
    floorlight_house::from_ron_str(&src).unwrap()
}

/// A primary click at `pos`: press in one UI pass, release in the next (as a real
/// mouse does).
pub fn click(shell: &mut Shell, host: &mut FakeHost, pos: egui::Pos2, now_ms: u64) {
    for pressed in [true, false] {
        host.events.push(egui::Event::PointerMoved(pos));
        host.events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        shell.ui_pass_for_test(now_ms, host);
    }
}

/// Every message the shell sent to the core so far.
pub fn drain(server: &ServerEnd) -> Vec<floorlight_protocol::ClientMsg> {
    std::iter::from_fn(|| server.try_recv()).collect()
}
