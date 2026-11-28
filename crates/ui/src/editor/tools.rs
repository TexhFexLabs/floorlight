//! Editor tools (P2.2.2+): the pure state of each tool; the shell feeds it pointer and key
//! input and applies the edit it produces.

use floorlight_house::edit::{EditCommand, INTERIOR_THICKNESS, WallPoint};
use floorlight_house::snap::{SnapKind, SnapOpts, SnapPrev, snap};
use floorlight_house::{Floor, FloorId};
use glam::Vec2;

/// The active tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Wall,
    Door,
    Window,
    /// Places the library object chosen in `Editor::object_kind`.
    Object,
}

/// Click-click wall drawing with snapping and typed lengths.
#[derive(Clone, Debug)]
pub struct WallTool {
    /// The chain so far: each point as the edit will see it, and where it is.
    pub points: Vec<(WallPoint, Vec2)>,
    /// Digits typed for an exact segment length (metres).
    pub typed: String,
    pub thickness: f32,
}

impl Default for WallTool {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            typed: String::new(),
            thickness: INTERIOR_THICKNESS,
        }
    }
}

impl WallTool {
    fn prev(&self) -> Option<SnapPrev> {
        let (_, from) = self.points.last()?;
        let dir = self
            .points
            .len()
            .checked_sub(2)
            .map(|i| (*from - self.points[i].1).normalize_or_zero());
        Some(SnapPrev { from: *from, dir })
    }

    /// The segment from the last point to the snapped cursor, while drawing.
    pub fn preview(&self, floor: &Floor, cursor: Vec2, opts: SnapOpts) -> Option<(Vec2, Vec2)> {
        let prev = self.prev()?;
        Some((prev.from, snap(floor, cursor, Some(prev), opts).pos))
    }

    /// Adds the snapped cursor as the next point.
    pub fn click(&mut self, floor: &Floor, cursor: Vec2, opts: SnapOpts) {
        let s = snap(floor, cursor, self.prev(), opts);
        let point = match s.kind {
            SnapKind::Endpoint(n) => WallPoint::Node(n),
            SnapKind::OnWall(w, t) => WallPoint::OnWall(w, t),
            _ => WallPoint::New(s.pos.x, s.pos.y),
        };
        self.points.push((point, s.pos));
        self.typed.clear();
    }

    /// A typed character for the exact length: digits and one decimal point.
    pub fn type_char(&mut self, c: char) {
        let c = if c == ',' { '.' } else { c };
        if c.is_ascii_digit() || (c == '.' && !self.typed.contains('.')) {
            self.typed.push(c);
        }
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    /// Enter: the next point at the typed length, in the direction of the (snapped)
    /// cursor.
    pub fn enter(&mut self, floor: &Floor, cursor: Vec2, opts: SnapOpts) {
        let len: Option<f32> = self.typed.parse().ok().filter(|l: &f32| *l > 0.0);
        let (Some(len), Some(prev)) = (len, self.prev()) else {
            self.typed.clear();
            return;
        };
        let dir = (snap(floor, cursor, Some(prev), opts).pos - prev.from).normalize_or_zero();
        if dir == Vec2::ZERO {
            return;
        }
        let p = prev.from + dir * len;
        self.points.push((WallPoint::New(p.x, p.y), p));
        self.typed.clear();
    }

    /// Ends the chain (Esc or double click): the edit for ≥ 2 points, and a reset.
    pub fn finish(&mut self, floor: &FloorId) -> Option<EditCommand> {
        let points: Vec<WallPoint> = self.points.drain(..).map(|(p, _)| p).collect();
        self.typed.clear();
        (points.len() >= 2).then(|| EditCommand::AddWallChain {
            floor: floor.clone(),
            points,
            thickness: self.thickness,
        })
    }
}
