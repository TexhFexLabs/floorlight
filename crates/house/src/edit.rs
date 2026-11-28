//! Undoable edits of a house (P2.2.1): every edit is validated (references, numbers and
//! the geometry of the floors it touches) and rolled back on error; undo and redo restore
//! snapshots of the touched floors.

use std::fmt;

use crate::floors::build_floor_geometry;
use crate::model::{Floor, FloorId, House, HouseError, NodeId, WallId, validate};
use crate::walls::GeometryError;

/// How many edits undo remembers.
pub const UNDO_DEPTH: usize = 200;

/// One edit. Later tasks add variants (walls, rooms, openings, floors, objects).
#[derive(Clone, Debug, PartialEq)]
pub enum EditCommand {
    MoveNode {
        floor: FloorId,
        node: NodeId,
        to: (f32, f32),
    },
    /// `None` leaves a field as it is; `height: Some(None)` resets to the floor height.
    SetWall {
        floor: FloorId,
        wall: WallId,
        thickness: Option<f32>,
        height: Option<Option<f32>>,
    },
    /// Several edits as one undo step.
    Batch(Vec<EditCommand>),
}

/// Why an edit was not applied. The house is unchanged.
#[derive(Clone, Debug, PartialEq)]
pub enum EditError {
    /// The result fails validation.
    Invalid(HouseError),
    /// The result has no valid geometry (an opening no longer fits, a wall overlaps).
    Geometry(GeometryError),
    /// The edit references something that does not exist.
    NotFound(Box<str>),
    /// The edit is not allowed here (a message key, e.g. `touch-scope`).
    Refused(Box<str>),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => e.fmt(f),
            Self::Geometry(e) => e.fmt(f),
            Self::NotFound(what) => write!(f, "`{what}` does not exist"),
            Self::Refused(why) => write!(f, "not allowed: {why}"),
        }
    }
}

impl std::error::Error for EditError {}

fn not_found(what: &impl fmt::Display) -> EditError {
    EditError::NotFound(what.to_string().into())
}

fn floor_mut<'a>(house: &'a mut House, id: &FloorId) -> Result<&'a mut Floor, EditError> {
    house
        .floors
        .iter_mut()
        .find(|f| &f.id == id)
        .ok_or_else(|| not_found(id))
}

impl EditCommand {
    /// The floors this edit touches.
    pub fn floors(&self) -> Vec<FloorId> {
        let mut out = Vec::new();
        self.collect_floors(&mut out);
        out
    }

    fn collect_floors(&self, out: &mut Vec<FloorId>) {
        match self {
            Self::MoveNode { floor, .. } | Self::SetWall { floor, .. } => {
                if !out.contains(floor) {
                    out.push(floor.clone());
                }
            }
            Self::Batch(cmds) => cmds.iter().for_each(|c| c.collect_floors(out)),
        }
    }

    /// Applies the edit without validation (the stack validates and rolls back).
    fn apply_to(&self, house: &mut House) -> Result<(), EditError> {
        match self {
            Self::MoveNode { floor, node, to } => {
                let f = floor_mut(house, floor)?;
                *f.nodes.get_mut(node).ok_or_else(|| not_found(node))? = *to;
            }
            Self::SetWall {
                floor,
                wall,
                thickness,
                height,
            } => {
                let f = floor_mut(house, floor)?;
                let w = f
                    .walls
                    .iter_mut()
                    .find(|w| &w.id == wall)
                    .ok_or_else(|| not_found(wall))?;
                if let Some(t) = thickness {
                    w.thickness = *t;
                }
                if let Some(h) = height {
                    w.height = *h;
                }
            }
            Self::Batch(cmds) => {
                for c in cmds {
                    c.apply_to(house)?;
                }
            }
        }
        Ok(())
    }
}

/// The touched floors before and after an edit.
#[derive(Clone, Debug)]
struct Entry {
    before: Vec<Floor>,
    after: Vec<Floor>,
}

fn snapshot(house: &House, ids: &[FloorId]) -> Result<Vec<Floor>, EditError> {
    ids.iter()
        .map(|id| {
            house
                .floors
                .iter()
                .find(|f| &f.id == id)
                .cloned()
                .ok_or_else(|| not_found(id))
        })
        .collect()
}

fn restore(house: &mut House, floors: &[Floor]) {
    for snap in floors {
        if let Some(f) = house.floors.iter_mut().find(|f| f.id == snap.id) {
            *f = snap.clone();
        }
    }
}

fn ids(floors: &[Floor]) -> Vec<FloorId> {
    floors.iter().map(|f| f.id.clone()).collect()
}

/// The undo/redo stack.
#[derive(Clone, Debug)]
pub struct EditStack {
    depth: usize,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

impl EditStack {
    pub fn new(depth: usize) -> Self {
        Self {
            depth,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Applies `cmd`, validates the result and records it. On error the house is
    /// unchanged. Returns the floors whose geometry must be rebuilt.
    pub fn apply(
        &mut self,
        house: &mut House,
        cmd: EditCommand,
    ) -> Result<Vec<FloorId>, EditError> {
        let touched = cmd.floors();
        let before = snapshot(house, &touched)?;
        let checked = cmd.apply_to(house).and_then(|()| check(house, &touched));
        if let Err(e) = checked {
            restore(house, &before);
            return Err(e);
        }
        let after = snapshot(house, &touched)?;
        self.undo.push(Entry { before, after });
        if self.undo.len() > self.depth {
            self.undo.remove(0);
        }
        self.redo.clear();
        Ok(touched)
    }

    /// Undoes the last edit; returns the floors it touched.
    pub fn undo(&mut self, house: &mut House) -> Option<Vec<FloorId>> {
        let e = self.undo.pop()?;
        restore(house, &e.before);
        let touched = ids(&e.before);
        self.redo.push(e);
        Some(touched)
    }

    /// Redoes the last undone edit; returns the floors it touched.
    pub fn redo(&mut self, house: &mut House) -> Option<Vec<FloorId>> {
        let e = self.redo.pop()?;
        restore(house, &e.after);
        let touched = ids(&e.after);
        self.undo.push(e);
        Some(touched)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// References and numbers of the whole house, geometry of the touched floors.
fn check(house: &House, touched: &[FloorId]) -> Result<(), EditError> {
    validate(house).map_err(EditError::Invalid)?;
    for f in house.floors.iter().filter(|f| touched.contains(&f.id)) {
        build_floor_geometry(f).map_err(EditError::Geometry)?;
    }
    Ok(())
}

/// What is under a point of the plan view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Node(crate::model::NodeId),
    Object(crate::model::ObjectId),
    Wall(WallId),
}

/// The thing at `p` (floor coordinates) within `tol_m`: a node first, then an object (its
/// rotated footprint), then a wall (its centre line ± half the thickness).
pub fn hit_test(floor: &Floor, p: glam::Vec2, tol_m: f32) -> Option<Hit> {
    use glam::Vec2;
    let node = floor
        .nodes
        .iter()
        .map(|(id, &q)| (id, Vec2::from(q).distance(p)))
        .filter(|(_, d)| *d <= tol_m)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((id, _)) = node {
        return Some(Hit::Node(id.clone()));
    }
    for o in floor.objects.iter().rev() {
        let local = glam::Mat2::from_angle(-o.yaw.to_radians()) * (p - Vec2::new(o.pos.0, o.pos.1));
        if local.x.abs() <= o.size.0 / 2.0 && local.y.abs() <= o.size.1 / 2.0 {
            return Some(Hit::Object(o.id.clone()));
        }
    }
    floor
        .walls
        .iter()
        .filter_map(|w| {
            let a = Vec2::from(*floor.nodes.get(&w.from)?);
            let b = Vec2::from(*floor.nodes.get(&w.to)?);
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let d = (a + ab * t).distance(p);
            (d <= w.thickness / 2.0 + tol_m).then_some((w, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(w, _)| Hit::Wall(w.id.clone()))
}
