//! Geometry per floor, rebuilt only for floors an edit touched (P2.2.1).

use crate::floors::{HouseGeometry, build_floor_geometry};
use crate::model::{FloorId, House};
use crate::openings::OpeningPivot;
use crate::walls::GeometryError;

/// Caches the geometry of every floor of a house.
#[derive(Debug, Default)]
pub struct GeometryCache {
    /// The floor ids the cache was built for, in house order.
    ids: Vec<FloorId>,
    pivots: Vec<Vec<OpeningPivot>>,
    dirty: Vec<bool>,
    geo: Option<HouseGeometry>,
    rebuilt: usize,
}

impl GeometryCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks one floor for a rebuild.
    pub fn invalidate(&mut self, floor: &FloorId) {
        if let Some(i) = self.ids.iter().position(|f| f == floor) {
            self.dirty[i] = true;
        }
    }

    pub fn invalidate_all(&mut self) {
        self.geo = None;
    }

    /// The geometry of `house`, rebuilding the invalidated floors (or everything when the
    /// floor list changed).
    pub fn get(&mut self, house: &House) -> Result<&HouseGeometry, GeometryError> {
        let same_floors = self.geo.is_some()
            && self.ids.len() == house.floors.len()
            && self.ids.iter().zip(&house.floors).all(|(a, f)| *a == f.id);
        self.rebuilt = 0;
        if !same_floors {
            let mut floors = Vec::with_capacity(house.floors.len());
            let mut pivots = Vec::with_capacity(house.floors.len());
            for f in &house.floors {
                let (g, p) = build_floor_geometry(f)?;
                floors.push(g);
                pivots.push(p);
            }
            self.rebuilt = floors.len();
            self.ids = house.floors.iter().map(|f| f.id.clone()).collect();
            self.dirty = vec![false; floors.len()];
            self.pivots = pivots;
            self.geo = Some(HouseGeometry {
                floors,
                pivots: Vec::new(),
            });
        } else {
            let geo = self.geo.as_mut().expect("checked above");
            for (i, f) in house.floors.iter().enumerate() {
                if self.dirty[i] {
                    let (g, p) = build_floor_geometry(f)?;
                    geo.floors[i] = g;
                    self.pivots[i] = p;
                    self.dirty[i] = false;
                    self.rebuilt += 1;
                }
            }
        }
        let geo = self.geo.as_mut().expect("built above");
        geo.pivots = self.pivots.iter().flatten().cloned().collect();
        Ok(geo)
    }

    /// Floors rebuilt by the last [`Self::get`].
    pub fn rebuilt_last(&self) -> usize {
        self.rebuilt
    }
}
