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
    pub device: floorlight_ui::app::settings::DeviceSettings,
    pub process: floorlight_ui::app::settings::ProcessInfo,
    /// How often settings were stored.
    pub stores: u32,
    pub picks: Vec<floorlight_ui::app::host::FilePurpose>,
    pub picked: Option<floorlight_ui::app::host::PickedFile>,
    pub saved_files: Vec<(String, Vec<u8>)>,
    /// How often the house import picker was asked for (P8.6.5).
    pub imports: u32,
    /// The last unsaved-changes state the shell reported (P10.5.1).
    pub unsaved: bool,
    /// The wall clock the host reports (Unix ms).
    pub unix: u64,
    /// How often the page was reloaded (a web host; `None`: a native host that cannot).
    pub page_reloads: Option<u32>,
    /// egui's zoom factor as egui-winit applies it (`None`: 1.0): the screen in points is
    /// the window divided by it (P10.6.2).
    pub zoom: Option<f32>,
}

impl Host for FakeHost {
    fn request_redraw(&mut self) {
        self.redraws += 1;
    }
    fn pick_import(&mut self) {
        self.imports += 1;
    }
    fn egui_input(&mut self) -> egui::RawInput {
        self.time += 1.0 / 60.0;
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(self.size.0, self.size.1) / self.zoom.unwrap_or(1.0),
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
        self.unix
    }
    fn reload_page(&mut self) -> bool {
        match &mut self.page_reloads {
            Some(n) => {
                *n += 1;
                true
            }
            None => false,
        }
    }
    fn prefs(&mut self) -> DevicePrefs {
        self.prefs.clone()
    }
    fn set_prefs(&mut self, prefs: &DevicePrefs) {
        self.prefs = prefs.clone();
    }
    fn process_info(&self) -> floorlight_ui::app::settings::ProcessInfo {
        self.process.clone()
    }
    fn device_settings(&mut self) -> floorlight_ui::app::settings::DeviceSettings {
        let mut d = self.device.clone();
        d.prefs = self.prefs.clone();
        d
    }
    fn set_device_settings(
        &mut self,
        s: &floorlight_ui::app::settings::DeviceSettings,
    ) -> Result<(), String> {
        self.stores += 1;
        self.device = s.clone();
        self.prefs = s.prefs.clone();
        Ok(())
    }
    fn pick_file(&mut self, purpose: floorlight_ui::app::host::FilePurpose) {
        self.picks.push(purpose);
    }
    fn take_file(&mut self) -> Option<floorlight_ui::app::host::PickedFile> {
        self.picked.take()
    }
    fn save_file(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        self.saved_files.push((name.to_owned(), bytes));
        Ok(())
    }
    fn set_unsaved(&mut self, dirty: bool) {
        self.unsaved = dirty;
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

/// A mouse drag through the shell's real routing (as `input::window_event` does): press
/// and release go through `pointer_to_egui`, moves through `cursor_moved`. A UI pass runs
/// after every step so egui sees the events too.
pub fn mouse_drag(
    shell: &mut Shell,
    host: &mut FakeHost,
    from: egui::Pos2,
    to: egui::Pos2,
    t0: u64,
) {
    use floorlight_ui::app::shell::PointerPhase;
    use floorlight_ui::{PointerButton, PointerEvent};
    let v = |p: egui::Pos2| glam::Vec2::new(p.x, p.y);
    let mut t = t0;
    shell.cursor_moved(v(from), t, host);
    host.events.push(egui::Event::PointerMoved(from));
    host.events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    if !shell.pointer_to_egui(PointerPhase::Press, v(from)) {
        shell.pointer(
            PointerEvent::Down {
                id: 0,
                pos: v(from),
                button: PointerButton::Primary,
            },
            t,
            host,
        );
    }
    shell.ui_pass_for_test(t, host);
    for i in 1..=10 {
        t += 16;
        let p = from + (to - from) * (i as f32 / 10.0);
        shell.cursor_moved(v(p), t, host);
        host.events.push(egui::Event::PointerMoved(p));
        shell.ui_pass_for_test(t, host);
    }
    t += 16;
    host.events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    if !shell.pointer_to_egui(PointerPhase::Release, v(to)) {
        shell.pointer(PointerEvent::Up { id: 0, pos: v(to) }, t, host);
    }
    shell.ui_pass_for_test(t, host);
}

/// A one-finger touch drag through the shell's routing (ids as `input.rs` offsets them).
pub fn touch_drag(
    shell: &mut Shell,
    host: &mut FakeHost,
    from: egui::Pos2,
    to: egui::Pos2,
    t0: u64,
) {
    use floorlight_ui::app::shell::PointerPhase;
    use floorlight_ui::{PointerButton, PointerEvent};
    let v = |p: egui::Pos2| glam::Vec2::new(p.x, p.y);
    let mut t = t0;
    let to_egui = shell.pointer_to_egui(PointerPhase::Press, v(from));
    host.events.push(egui::Event::PointerMoved(from));
    host.events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    if !to_egui {
        shell.pointer(
            PointerEvent::Down {
                id: 1,
                pos: v(from),
                button: PointerButton::Touch,
            },
            t,
            host,
        );
    }
    shell.ui_pass_for_test(t, host);
    for i in 1..=10 {
        t += 16;
        let p = from + (to - from) * (i as f32 / 10.0);
        host.events.push(egui::Event::PointerMoved(p));
        if !shell.pointer_to_egui(PointerPhase::Move, v(p)) {
            shell.pointer(PointerEvent::Move { id: 1, pos: v(p) }, t, host);
        }
        shell.ui_pass_for_test(t, host);
    }
    t += 16;
    host.events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    if !shell.pointer_to_egui(PointerPhase::Release, v(to)) {
        shell.pointer(PointerEvent::Up { id: 1, pos: v(to) }, t, host);
    }
    shell.ui_pass_for_test(t, host);
}

/// Where the text `label` was painted in `out` (its centre).
pub fn text_pos(out: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    fn walk(s: &egui::Shape, label: &str, found: &mut Option<egui::Pos2>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == label => {
                *found = Some(t.visual_bounding_rect().center());
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, label, found)),
            _ => {}
        }
    }
    let mut found = None;
    for c in &out.shapes {
        walk(&c.shape, label, &mut found);
    }
    found
}

/// Where the text `label` was painted inside `area` (its centre); the last match wins.
pub fn text_pos_in(out: &egui::FullOutput, label: &str, area: egui::Rect) -> Option<egui::Pos2> {
    fn walk(s: &egui::Shape, label: &str, area: egui::Rect, found: &mut Option<egui::Pos2>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == label => {
                let c = t.visual_bounding_rect().center();
                if area.contains(c) {
                    *found = Some(c);
                }
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, label, area, found)),
            _ => {}
        }
    }
    let mut found = None;
    for c in &out.shapes {
        walk(&c.shape, label, area, &mut found);
    }
    found
}

/// A tap the way a mouse does it: hover, press, release (one UI pass each).
pub fn tap(shell: &mut Shell, host: &mut FakeHost, pos: egui::Pos2, now_ms: u64) {
    host.events.push(egui::Event::PointerMoved(pos));
    shell.ui_pass_for_test(now_ms, host);
    click(shell, host, pos, now_ms + 16);
}
