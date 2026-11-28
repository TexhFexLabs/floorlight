//! The house editor (P2.2): plan view, selection, undoable edits.

pub mod tools;

use floorlight_house::edit::{EditCommand, EditStack, Hit, UNDO_DEPTH, hit_test};
use floorlight_house::{FloorId, House};
use floorlight_render::{Aabb, PlanCamera};
use glam::{Vec2, Vec3};

/// Default grid spacing in metres.
pub const GRID_M: f32 = 0.10;
/// Selection tolerance in logical pixels.
pub const PICK_PX: f32 = 12.0;

/// What the editor viewport shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorView {
    /// Top-down plan of the active floor.
    Plan,
    /// The live 3D view of the edited house.
    Preview3d,
}

/// Editor state; the house itself belongs to the app.
#[derive(Debug)]
pub struct Editor {
    pub view: EditorView,
    pub grid_m: f32,
    /// Index of the floor being edited.
    pub floor: usize,
    pub selection: Option<Hit>,
    pub plan: PlanCamera,
    pub stack: EditStack,
    /// The last error, shown until the next successful edit.
    pub message: Option<String>,
    pub tool: tools::Tool,
    pub wall: tools::WallTool,
    /// The pointer position (logical px) for previews.
    pub hover: Option<Vec2>,
    /// `false` while Alt is held.
    pub snap_enabled: bool,
}

/// The x/y bounds of a floor's nodes and objects.
fn floor_bounds(house: &House, floor: usize) -> Option<Aabb> {
    let f = house.floors.get(floor)?;
    Aabb::of_points(
        f.nodes
            .values()
            .map(|&(x, y)| Vec3::new(x, y, 0.0))
            .chain(f.objects.iter().map(|o| Vec3::new(o.pos.0, o.pos.1, 0.0))),
    )
}

impl Editor {
    pub fn new(house: &House, viewport: Vec2) -> Self {
        let mut plan = PlanCamera::default();
        if let Some(b) = floor_bounds(house, 0) {
            plan.fit(b, viewport);
        }
        Self {
            view: EditorView::Plan,
            grid_m: GRID_M,
            floor: 0,
            selection: None,
            plan,
            stack: EditStack::new(UNDO_DEPTH),
            message: None,
            tool: tools::Tool::Select,
            wall: tools::WallTool::default(),
            hover: None,
            snap_enabled: true,
        }
    }

    /// Snapping options for the current zoom.
    pub fn snap_opts(&self) -> floorlight_house::snap::SnapOpts {
        floorlight_house::snap::SnapOpts {
            radius_m: PICK_PX * self.plan.m_per_px,
            grid_m: self.grid_m,
            enabled: self.snap_enabled,
        }
    }

    /// The id of the floor being edited.
    pub fn floor_id<'a>(&self, house: &'a House) -> Option<&'a FloorId> {
        house.floors.get(self.floor).map(|f| &f.id)
    }

    pub fn toggle_view(&mut self) {
        self.view = match self.view {
            EditorView::Plan => EditorView::Preview3d,
            EditorView::Preview3d => EditorView::Plan,
        };
    }

    /// Selects what is under `px` in the plan view (or clears the selection).
    pub fn select_at(&mut self, house: &House, px: Vec2, viewport: Vec2) {
        let Some(f) = house.floors.get(self.floor) else {
            self.selection = None;
            return;
        };
        let p = self.plan.screen_to_floor(px, viewport);
        self.selection = hit_test(f, p, PICK_PX * self.plan.m_per_px);
    }

    /// Applies an edit; on error the house is unchanged and `message` says why. Returns
    /// the floors to rebuild.
    pub fn apply(&mut self, house: &mut House, cmd: EditCommand) -> Option<Vec<FloorId>> {
        match self.stack.apply(house, cmd) {
            Ok(floors) => {
                self.message = None;
                Some(floors)
            }
            Err(e) => {
                self.message = Some(e.to_string());
                None
            }
        }
    }

    pub fn undo(&mut self, house: &mut House) -> Option<Vec<FloorId>> {
        self.message = None;
        self.stack.undo(house)
    }

    pub fn redo(&mut self, house: &mut House) -> Option<Vec<FloorId>> {
        self.message = None;
        self.stack.redo(house)
    }

    /// Draws the plan overlay: grid, nodes, the selection and the last error.
    pub fn draw_plan(&self, ui: &egui::Ui, house: &House, viewport: Vec2) {
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        let to_pos = |p: Vec2| {
            let s = self.plan.floor_to_screen(p, viewport);
            egui::pos2(s.x, s.y)
        };
        let px_per_cell = self.grid_m / self.plan.m_per_px;
        if px_per_cell >= 4.0 {
            let min = self
                .plan
                .screen_to_floor(Vec2::new(0.0, viewport.y), viewport);
            let max = self
                .plan
                .screen_to_floor(Vec2::new(viewport.x, 0.0), viewport);
            let thin = egui::Stroke::new(
                1.0,
                egui::Color32::from_rgba_unmultiplied(120, 160, 220, 25),
            );
            let thick = egui::Stroke::new(
                1.0,
                egui::Color32::from_rgba_unmultiplied(120, 160, 220, 60),
            );
            let lines = |lo: f32, hi: f32| {
                let first = (lo / self.grid_m).floor() as i64;
                let last = (hi / self.grid_m).ceil() as i64;
                first..=last
            };
            let per_m = (1.0 / self.grid_m).round().max(1.0) as i64;
            for i in lines(min.x, max.x) {
                let x = i as f32 * self.grid_m;
                let stroke = if i % per_m == 0 { thick } else { thin };
                painter.line_segment(
                    [to_pos(Vec2::new(x, min.y)), to_pos(Vec2::new(x, max.y))],
                    stroke,
                );
            }
            for i in lines(min.y, max.y) {
                let y = i as f32 * self.grid_m;
                let stroke = if i % per_m == 0 { thick } else { thin };
                painter.line_segment(
                    [to_pos(Vec2::new(min.x, y)), to_pos(Vec2::new(max.x, y))],
                    stroke,
                );
            }
        }
        let Some(f) = house.floors.get(self.floor) else {
            return;
        };
        let accent = egui::Color32::from_rgb(255, 196, 64);
        for (id, &p) in &f.nodes {
            let selected = self.selection == Some(Hit::Node(id.clone()));
            let r = if selected { 6.0 } else { 3.0 };
            let c = if selected {
                accent
            } else {
                egui::Color32::from_rgb(180, 210, 255)
            };
            painter.circle_filled(to_pos(Vec2::from(p)), r, c);
        }
        // the wall being drawn, the live segment and its length
        let draft = egui::Stroke::new(2.0, accent);
        for pair in self.wall.points.windows(2) {
            painter.line_segment([to_pos(pair[0].1), to_pos(pair[1].1)], draft);
        }
        if self.tool == tools::Tool::Wall
            && let Some(hover) = self.hover
        {
            let cursor = self.plan.screen_to_floor(hover, viewport);
            if let Some((a, b)) = self.wall.preview(f, cursor, self.snap_opts()) {
                painter.line_segment([to_pos(a), to_pos(b)], egui::Stroke::new(1.5, accent));
                let mid = to_pos((a + b) / 2.0);
                let label = if self.wall.typed.is_empty() {
                    format!("{:.2} m", a.distance(b))
                } else {
                    format!("{} m ⏎", self.wall.typed)
                };
                painter.text(
                    mid + egui::vec2(8.0, -8.0),
                    egui::Align2::LEFT_BOTTOM,
                    label,
                    egui::FontId::proportional(14.0),
                    egui::Color32::WHITE,
                );
            } else {
                let s = floorlight_house::snap::snap(f, cursor, None, self.snap_opts());
                painter.circle_stroke(to_pos(s.pos), 5.0, egui::Stroke::new(1.5, accent));
            }
        }
        match &self.selection {
            Some(Hit::Wall(w)) => {
                if let Some(w) = f.walls.iter().find(|x| &x.id == w)
                    && let (Some(&a), Some(&b)) = (f.nodes.get(&w.from), f.nodes.get(&w.to))
                {
                    painter.line_segment(
                        [to_pos(Vec2::from(a)), to_pos(Vec2::from(b))],
                        egui::Stroke::new(3.0, accent),
                    );
                }
            }
            Some(Hit::Object(o)) => {
                if let Some(o) = f.objects.iter().find(|x| &x.id == o) {
                    let rot = glam::Mat2::from_angle(o.yaw.to_radians());
                    let c = Vec2::new(o.pos.0, o.pos.1);
                    let h = Vec2::new(o.size.0, o.size.1) / 2.0;
                    let pts: Vec<egui::Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                        .iter()
                        .map(|&(sx, sy)| to_pos(c + rot * Vec2::new(h.x * sx, h.y * sy)))
                        .collect();
                    painter.add(egui::Shape::closed_line(
                        pts,
                        egui::Stroke::new(2.0, accent),
                    ));
                }
            }
            _ => {}
        }
    }
}
