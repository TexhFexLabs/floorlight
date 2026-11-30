//! Per-slot states in a small float texture (P2.3.1, ADR decision D5): every wall and every
//! floor mesh has a slot; vertex shaders read the slot's height cap, z offset, dim factor
//! and visibility, so cutaway and floor views never rebuild a mesh.

use floorlight_house::HouseGeometry;

/// Texels per row of the slot texture.
pub const SLOT_ROW: u32 = 256;

/// One slot's state: RGBA32F texel `(cap_z, z_offset, dim, visible)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SlotState {
    /// Absolute z above which geometry is pressed down (the cutaway plinth).
    pub cap_z: f32,
    /// Added to z (exploded view).
    pub z_offset: f32,
    /// 1 = normal colour, lower = mixed toward the background.
    pub dim: f32,
    /// 0 = hidden.
    pub visible: f32,
}

impl SlotState {
    pub const NORMAL: Self = Self {
        cap_z: 1.0e6,
        z_offset: 0.0,
        dim: 1.0,
        visible: 1.0,
    };
}

impl Default for SlotState {
    fn default() -> Self {
        Self::NORMAL
    }
}

/// Texture size (width, height) for `n` slots; at least one row.
pub fn texture_size(n: usize) -> (u32, u32) {
    let rows = (n as u32).div_ceil(SLOT_ROW).max(1);
    (SLOT_ROW, rows)
}

/// Which slot each wall and floor mesh uses: all walls in floor order, then one slot per
/// floor (floor and ceiling meshes), then one roof slot per floor (P7.6.1; the roof shows
/// and hides on its own but follows its floor's look).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlotLayout {
    /// First wall slot of each floor.
    wall_base: Vec<u32>,
    /// The slot of each floor's own meshes.
    floor_slots: Vec<u32>,
}

/// The layout for floors with these wall counts.
fn layout(walls: impl ExactSizeIterator<Item = usize>) -> SlotLayout {
    let floors = walls.len();
    let mut wall_base = Vec::with_capacity(floors);
    let mut n = 0u32;
    for w in walls {
        wall_base.push(n);
        n += w as u32;
    }
    let floor_slots = (0..floors as u32).map(|i| n + i).collect();
    SlotLayout {
        wall_base,
        floor_slots,
    }
}

impl SlotLayout {
    pub fn of(geo: &HouseGeometry) -> Self {
        layout(geo.floors.iter().map(|f| f.walls.walls.len()))
    }

    /// The same layout from the house (one slot per wall, then per floor, then per roof).
    pub fn of_house(house: &floorlight_house::House) -> Self {
        layout(house.floors.iter().map(|f| f.walls.len()))
    }

    pub fn wall_slot(&self, floor: usize, wall: u32) -> u32 {
        self.wall_base.get(floor).copied().unwrap_or(0) + wall
    }

    pub fn floor_slot(&self, floor: usize) -> u32 {
        self.floor_slots.get(floor).copied().unwrap_or(0)
    }

    /// The slot of a floor's roof (P7.6.1).
    pub fn roof_slot(&self, floor: usize) -> u32 {
        self.floor_slot(floor) + self.floor_slots.len() as u32
    }

    /// The slot of a mesh tag on a floor (`u32::MAX` = the floor's own meshes,
    /// [`floorlight_house::ROOF_TAG`] = its roof).
    pub fn slot_of_tag(&self, floor: usize, tag: u32) -> u32 {
        match tag {
            u32::MAX => self.floor_slot(floor),
            floorlight_house::ROOF_TAG => self.roof_slot(floor),
            _ => self.wall_slot(floor, tag),
        }
    }

    /// Number of slots.
    pub fn len(&self) -> usize {
        self.floor_slots
            .last()
            .map_or(0, |&s| s as usize + 1 + self.floor_slots.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn floors(&self) -> usize {
        self.floor_slots.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_texture_size() {
        assert_eq!(texture_size(600), (256, 3));
        assert_eq!(texture_size(1), (256, 1));
        assert_eq!(texture_size(0), (256, 1), "never an empty texture");
        assert_eq!(texture_size(256), (256, 1));
    }

    #[test]
    fn layout_puts_walls_first_then_floors_then_roofs() {
        let h = floorlight_house::from_ron_str(include_str!("../../../examples/houses/bench.ron"))
            .unwrap();
        let geo = floorlight_house::build_geometry(&h).unwrap();
        let l = SlotLayout::of(&geo);
        let walls: usize = geo.floors.iter().map(|f| f.walls.walls.len()).sum();
        assert_eq!(l.len(), walls + 2 * geo.floors.len());
        assert_eq!(l.wall_slot(0, 0), 0);
        assert_eq!(l.wall_slot(1, 0), geo.floors[0].walls.walls.len() as u32);
        assert_eq!(l.floor_slot(0), walls as u32);
        assert_eq!(l.floor_slot(1), walls as u32 + 1);
        // a floor tag maps to the floor slot
        assert_eq!(l.slot_of_tag(1, u32::MAX), l.floor_slot(1));
        assert_eq!(l.slot_of_tag(1, 3), l.wall_slot(1, 3));
        // roofs come after every floor slot
        let floors = geo.floors.len() as u32;
        assert_eq!(l.roof_slot(0), walls as u32 + floors);
        assert_eq!(l.roof_slot(1), walls as u32 + floors + 1);
        assert_eq!(l.slot_of_tag(1, floorlight_house::ROOF_TAG), l.roof_slot(1));
        assert_eq!(l.len() as u32, l.roof_slot(geo.floors.len() - 1) + 1);
        assert_eq!(SlotState::default(), SlotState::NORMAL);
        assert_eq!(SlotLayout::of_house(&h), l, "house and geometry agree");
    }
}
