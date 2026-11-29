//! Floor-plan symbols for doors and windows. The plan view looks straight down on walls
//! at full height, so the lintel above every opening hides it; the overlay draws these
//! symbols instead (a gap in the wall, the door leaf with its swing arc, the window's
//! glazing lines).

use floorlight_house::{Floor, OpeningKind, opening_pivots};
use glam::Vec2;

/// One opening in floor coordinates (metres).
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningSymbol {
    pub kind: OpeningKind,
    /// The hinge end of the opening on the wall's centre line.
    pub start: Vec2,
    /// The free end of the opening on the wall's centre line.
    pub end: Vec2,
    /// Wall thickness, for the gap.
    pub thickness: f32,
    /// Same as `start` (doors turn around it).
    pub hinge: Vec2,
    /// Unit direction the leaf opens to (perpendicular to the wall).
    pub open_dir: Vec2,
}

/// Appends a symbol for every opening of `floor`; nothing if the walls are invalid (the
/// editor shows that error elsewhere).
pub fn opening_symbols(floor: &Floor, out: &mut Vec<OpeningSymbol>) {
    let Ok(pivots) = opening_pivots(floor) else {
        return;
    };
    for p in pivots {
        let thickness = floor
            .walls
            .iter()
            .find(|w| w.openings.iter().any(|o| o.id == p.id))
            .map_or(0.0, |w| w.thickness);
        let hinge = p.hinge_pos.truncate();
        let side = match p.swing {
            floorlight_house::Swing::Inward => p.inward.truncate(),
            floorlight_house::Swing::Outward => -p.inward.truncate(),
        };
        out.push(OpeningSymbol {
            kind: p.kind,
            start: hinge,
            end: hinge + p.closed_dir.truncate() * p.width,
            thickness,
            hinge,
            open_dir: side.normalize_or_zero(),
        });
    }
}
