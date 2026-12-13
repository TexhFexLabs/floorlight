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
    /// Draws an outdoor area corner by corner (P9.4, ADR 0051).
    Area,
    /// Draws a hole in the floor slab (a stairwell) corner by corner (1.3).
    Void,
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

/// Click-click outdoor area drawing (P9.4, ADR 0051): corners snap like the wall tool's
/// points; a click on the first corner or Enter closes the area (3 corners or more), Esc
/// cancels. No walls are drawn.
#[derive(Clone, Debug, Default)]
pub struct AreaTool {
    /// The corners so far.
    pub points: Vec<Vec2>,
}

impl AreaTool {
    fn prev(&self) -> Option<SnapPrev> {
        let from = *self.points.last()?;
        let dir = self
            .points
            .len()
            .checked_sub(2)
            .map(|i| (from - self.points[i]).normalize_or_zero());
        Some(SnapPrev { from, dir })
    }

    /// The edge from the last corner to the snapped cursor, while drawing.
    pub fn preview(&self, floor: &Floor, cursor: Vec2, opts: SnapOpts) -> Option<(Vec2, Vec2)> {
        let prev = self.prev()?;
        Some((prev.from, snap(floor, cursor, Some(prev), opts).pos))
    }

    /// Adds the snapped cursor as the next corner. A click on the first corner (within
    /// the snap radius) with 3 corners or more closes the area and returns its corners; a
    /// click on any other existing corner adds nothing (review M3).
    pub fn click(
        &mut self,
        floor: &Floor,
        cursor: Vec2,
        opts: SnapOpts,
    ) -> Option<Vec<(f32, f32)>> {
        if self.points.len() >= 3 && self.points[0].distance(cursor) <= opts.radius_m {
            return self.close();
        }
        let p = snap(floor, cursor, self.prev(), opts).pos;
        let taken = |q: &Vec2| q.distance(p) <= opts.radius_m.max(1e-4);
        if !self.points.iter().any(taken) {
            self.points.push(p);
        }
        None
    }

    /// Enter: the corners of the closed area (3 or more); fewer keep drawing. The corners
    /// stay until the area is added (a cancelled name prompt can close it again, review
    /// N5).
    pub fn close(&mut self) -> Option<Vec<(f32, f32)>> {
        (self.points.len() >= 3).then(|| self.points.iter().map(|p| (p.x, p.y)).collect())
    }

    /// Esc: drops the corners.
    pub fn cancel(&mut self) {
        self.points.clear();
    }
}
