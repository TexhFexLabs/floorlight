//! Furniture presets (P2.2.6, ADR 0015): a few parts each, in object unit space (x, y
//! −0.5…0.5, z 0…1, scaled by the object size). Since P8.10.2 a part can use a shape of
//! the kit (rounded boxes, lathe solids, extrusions; ADR 0046) and be turned so a profile
//! faces the side or the front. The `draft_*` presets are the object drafts shown at
//! preview 5b; P8.10.4 turns them into the catalogue.

use glam::{Mat4, Vec3};

use crate::parts::{PartRole, Shape};
use crate::shapes::ShapeDef;

/// How a part's unit shape is turned before it is scaled into its box. Every turn maps
/// the unit cube onto itself, so the part still fills exactly `min…max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// As built: a lathe or cylinder stands on +Z, an extrusion rises along +Z.
    Up,
    /// The shape's +Z points along +X: an extruded outline is a side profile (y, z).
    AlongX,
    /// The shape's +Z points along −Y (the front): a cylinder is a round face toward the
    /// viewer, an extruded outline a front profile (x, z).
    AlongY,
}

impl Turn {
    fn matrix(self) -> Mat4 {
        match self {
            Turn::Up => Mat4::IDENTITY,
            Turn::AlongX => Mat4::from_cols(
                Vec3::Y.extend(0.0),
                Vec3::Z.extend(0.0),
                Vec3::X.extend(0.0),
                glam::Vec4::W,
            ),
            Turn::AlongY => Mat4::from_cols(
                Vec3::X.extend(0.0),
                Vec3::Z.extend(0.0),
                Vec3::NEG_Y.extend(0.0),
                glam::Vec4::W,
            ),
        }
    }
}

/// One part of a preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresetBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// `Body`, `Emitter` (lit by the device: lock pins, thermostat faces) or `Moving`
    /// (blind slabs, fan blades; phase 7).
    pub role: PartRole,
    /// The mesh (P8.10.2): the cube, the cylinder or a kit shape.
    pub shape: Shape,
    pub turn: Turn,
}

impl PresetBox {
    /// Unit shape → object unit space: turned, then scaled into `min…max`.
    pub fn local(&self) -> Mat4 {
        let (min, max) = (Vec3::from(self.min), Vec3::from(self.max));
        Mat4::from_scale_rotation_translation(max - min, glam::Quat::IDENTITY, (min + max) / 2.0)
            * self.turn.matrix()
    }
}

/// The library group of a preset (design §11.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Living,
    Sleeping,
    Kitchen,
    Bath,
    Work,
    Lamps,
    Audio,
    Sensors,
    /// The phase 7 device presets with moving or lit parts.
    Devices,
}

impl Group {
    /// The groups of the object catalogue, in library order.
    pub const CATALOGUE: &'static [Group] = &[
        Group::Living,
        Group::Sleeping,
        Group::Kitchen,
        Group::Bath,
        Group::Work,
        Group::Lamps,
        Group::Audio,
        Group::Sensors,
    ];

    /// A stable lower-case key (Fluent ids, snapshot names).
    pub fn key(self) -> &'static str {
        match self {
            Group::Living => "living",
            Group::Sleeping => "sleeping",
            Group::Kitchen => "kitchen",
            Group::Bath => "bath",
            Group::Work => "work",
            Group::Lamps => "lamps",
            Group::Audio => "audio",
            Group::Sensors => "sensors",
            Group::Devices => "devices",
        }
    }
}

/// A multi-part preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub group: Group,
    /// Width, depth, height in metres.
    pub default_size: (f32, f32, f32),
    pub parts: &'static [PresetBox],
}

const fn part(min: [f32; 3], max: [f32; 3], shape: Shape, role: PartRole) -> PresetBox {
    PresetBox {
        min,
        max,
        role,
        shape,
        turn: Turn::Up,
    }
}

const fn b(min: [f32; 3], max: [f32; 3]) -> PresetBox {
    part(min, max, Shape::Cube, PartRole::Body)
}

/// A part a cover or fan moves (P7.1.1, P7.1.2).
const fn m(min: [f32; 3], max: [f32; 3]) -> PresetBox {
    part(min, max, Shape::Cube, PartRole::Moving)
}

/// A part the device lights (P7.1.2, P7.1.3).
const fn e(min: [f32; 3], max: [f32; 3]) -> PresetBox {
    part(min, max, Shape::Cube, PartRole::Emitter)
}

/// A cylinder body.
const fn c(min: [f32; 3], max: [f32; 3]) -> PresetBox {
    part(min, max, Shape::Cylinder, PartRole::Body)
}

/// A lit cylinder.
const fn ce(min: [f32; 3], max: [f32; 3]) -> PresetBox {
    part(min, max, Shape::Cylinder, PartRole::Emitter)
}

/// A kit shape body.
const fn k(s: &'static ShapeDef, min: [f32; 3], max: [f32; 3]) -> PresetBox {
    part(min, max, Shape::Kit(s), PartRole::Body)
}

/// A lit kit shape.
const fn ke(s: &'static ShapeDef, min: [f32; 3], max: [f32; 3]) -> PresetBox {
    part(min, max, Shape::Kit(s), PartRole::Emitter)
}

/// `p`, turned.
const fn t(p: PresetBox, turn: Turn) -> PresetBox {
    PresetBox { turn, ..p }
}

// --- the kit shapes the drafts use ---

/// Cushions and pillows.
static SOFT: ShapeDef = ShapeDef::RoundedBox { r: 0.3, seg: 3 };
/// Upholstered bodies, mattresses, speaker cabinets.
static ROUNDED: ShapeDef = ShapeDef::RoundedBox { r: 0.12, seg: 2 };
/// Cabinets, fronts, table tops: a slightly broken edge.
static EDGE: ShapeDef = ShapeDef::RoundedBox { r: 0.04, seg: 1 };
static GLOBE: ShapeDef = ShapeDef::Lathe {
    profile: &[
        [0.0, -0.5],
        [0.25, -0.433],
        [0.433, -0.25],
        [0.5, 0.0],
        [0.433, 0.25],
        [0.25, 0.433],
        [0.0, 0.5],
    ],
    seg: 20,
};
static DOME: ShapeDef = ShapeDef::Lathe {
    profile: &[
        [0.5, -0.5],
        [0.483, -0.241],
        [0.433, 0.0],
        [0.354, 0.207],
        [0.25, 0.366],
        [0.129, 0.466],
        [0.0, 0.5],
    ],
    seg: 20,
};
static BELL: ShapeDef = ShapeDef::Lathe {
    profile: &[[0.5, -0.5], [0.44, -0.2], [0.24, 0.3], [0.08, 0.5]],
    seg: 24,
};
static BOWL: ShapeDef = ShapeDef::Lathe {
    profile: &[[0.32, -0.5], [0.4, -0.2], [0.5, 0.3], [0.5, 0.5]],
    seg: 20,
};
static PEDESTAL: ShapeDef = ShapeDef::Lathe {
    profile: &[[0.5, -0.5], [0.5, -0.44], [0.14, -0.36], [0.1, 0.5]],
    seg: 20,
};
static POT: ShapeDef = ShapeDef::Lathe {
    profile: &[[0.36, -0.5], [0.5, 0.5]],
    seg: 16,
};
static DISC: ShapeDef = ShapeDef::Lathe {
    profile: &[[0.5, -0.5], [0.5, 0.0], [0.32, 0.5]],
    seg: 20,
};
/// The five-arm base of an office chair.
static STAR: ShapeDef = ShapeDef::Extrude {
    outline: &[
        [0.0, 0.5],
        [-0.071, 0.097],
        [-0.476, 0.155],
        [-0.114, -0.037],
        [-0.294, -0.405],
        [0.0, -0.12],
        [0.294, -0.405],
        [0.114, -0.037],
        [0.476, 0.155],
        [0.071, 0.097],
    ],
};
/// An L sofa footprint with the chaise on the left (front = −y).
static L_LEFT: ShapeDef = ShapeDef::Extrude {
    outline: &[
        [-0.5, -0.5],
        [-0.22, -0.5],
        [-0.22, 0.1],
        [0.5, 0.1],
        [0.5, 0.5],
        [-0.5, 0.5],
    ],
};

/// Every preset, in library order.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "sofa",
        group: Group::Living,
        default_size: (2.2, 0.9, 0.8),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 0.5]),
            b([-0.5, 0.25, 0.5], [0.5, 0.5, 1.0]),
            b([-0.5, -0.5, 0.5], [-0.42, 0.25, 0.75]),
            b([0.42, -0.5, 0.5], [0.5, 0.25, 0.75]),
        ],
    },
    Preset {
        id: "bed",
        group: Group::Sleeping,
        default_size: (1.6, 2.1, 0.9),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 0.55]),
            b([-0.5, 0.45, 0.55], [0.5, 0.5, 1.0]),
            b([-0.4, 0.28, 0.55], [0.4, 0.42, 0.7]),
        ],
    },
    Preset {
        id: "table",
        group: Group::Kitchen,
        default_size: (1.6, 0.9, 0.75),
        parts: &[
            b([-0.5, -0.5, 0.94], [0.5, 0.5, 1.0]),
            b([-0.48, -0.48, 0.0], [-0.42, -0.4, 0.94]),
            b([0.42, -0.48, 0.0], [0.48, -0.4, 0.94]),
            b([-0.48, 0.4, 0.0], [-0.42, 0.48, 0.94]),
            b([0.42, 0.4, 0.0], [0.48, 0.48, 0.94]),
        ],
    },
    Preset {
        id: "kitchen",
        group: Group::Kitchen,
        default_size: (2.4, 0.6, 0.9),
        parts: &[
            b([-0.5, -0.45, 0.0], [0.5, 0.5, 0.95]),
            b([-0.5, -0.5, 0.95], [0.5, 0.5, 1.0]),
        ],
    },
    Preset {
        id: "cabinet",
        group: Group::Sleeping,
        default_size: (1.0, 0.5, 2.0),
        parts: &[
            b([-0.48, -0.45, 0.0], [0.48, 0.45, 0.04]),
            b([-0.5, -0.5, 0.04], [0.5, 0.5, 1.0]),
        ],
    },
    Preset {
        id: "tv",
        group: Group::Living,
        default_size: (1.2, 0.08, 0.75),
        parts: &[
            b([-0.5, -0.5, 0.12], [0.5, 0.5, 1.0]),
            b([-0.12, -0.5, 0.0], [0.12, 0.5, 0.12]),
        ],
    },
    Preset {
        id: "speaker",
        group: Group::Audio,
        default_size: (0.22, 0.25, 0.9),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 0.95]),
            b([-0.35, -0.5, 0.95], [0.35, 0.35, 1.0]),
        ],
    },
    Preset {
        id: "soundbar",
        group: Group::Audio,
        default_size: (1.0, 0.12, 0.08),
        parts: &[b([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0])],
    },
    Preset {
        id: "server",
        group: Group::Work,
        default_size: (0.6, 1.0, 2.0),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0]),
            b([-0.45, -0.5, 0.2], [0.45, -0.48, 0.21]),
            b([-0.45, -0.5, 0.4], [0.45, -0.48, 0.41]),
            b([-0.45, -0.5, 0.6], [0.45, -0.48, 0.61]),
            b([-0.45, -0.5, 0.8], [0.45, -0.48, 0.81]),
        ],
    },
    // phase 7 device presets
    Preset {
        id: "blind",
        group: Group::Devices,
        default_size: (1.2, 0.06, 1.4),
        parts: &[
            b([-0.5, -0.5, 0.94], [0.5, 0.5, 1.0]),
            m([-0.48, -0.3, 0.0], [0.48, 0.3, 0.94]),
        ],
    },
    Preset {
        id: "garage_door",
        group: Group::Devices,
        default_size: (2.5, 0.08, 2.1),
        parts: &[
            b([-0.5, -0.5, 0.96], [0.5, 0.5, 1.0]),
            m([-0.5, -0.4, 0.0], [0.5, 0.4, 0.96]),
        ],
    },
    Preset {
        id: "fan",
        group: Group::Devices,
        default_size: (1.0, 1.0, 0.4),
        parts: &[
            b([-0.03, -0.03, 0.4], [0.03, 0.03, 1.0]),
            b([-0.1, -0.1, 0.2], [0.1, 0.1, 0.4]),
            m([-0.5, -0.06, 0.25], [0.5, 0.06, 0.3]),
            m([-0.06, -0.5, 0.25], [0.06, 0.5, 0.3]),
        ],
    },
    Preset {
        id: "lock",
        group: Group::Devices,
        default_size: (0.08, 0.05, 0.16),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 0.7]),
            e([-0.25, -0.5, 0.72], [0.25, 0.5, 1.0]),
        ],
    },
    Preset {
        id: "thermostat",
        group: Group::Devices,
        default_size: (0.12, 0.03, 0.12),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0]),
            e([-0.4, -0.5, 0.2], [0.4, -0.3, 0.8]),
        ],
    },
    // --- object drafts (P8.10.2, preview 5b) ---
    // Living
    Preset {
        id: "draft_sofa_3",
        group: Group::Living,
        default_size: (2.3, 0.95, 0.82),
        parts: &[
            k(&ROUNDED, [-0.5, -0.45, 0.06], [0.5, 0.5, 0.45]),
            b([-0.47, -0.42, 0.0], [-0.44, -0.36, 0.06]),
            b([0.44, -0.42, 0.0], [0.47, -0.36, 0.06]),
            b([-0.47, 0.42, 0.0], [-0.44, 0.48, 0.06]),
            b([0.44, 0.42, 0.0], [0.47, 0.48, 0.06]),
            k(&ROUNDED, [-0.5, 0.26, 0.45], [0.5, 0.5, 1.0]),
            k(&ROUNDED, [-0.5, -0.45, 0.45], [-0.42, 0.26, 0.75]),
            k(&ROUNDED, [0.42, -0.45, 0.45], [0.5, 0.26, 0.75]),
            k(&SOFT, [-0.42, -0.43, 0.45], [-0.142, 0.26, 0.6]),
            k(&SOFT, [-0.138, -0.43, 0.45], [0.138, 0.26, 0.6]),
            k(&SOFT, [0.142, -0.43, 0.45], [0.42, 0.26, 0.6]),
            k(&SOFT, [-0.42, 0.12, 0.56], [-0.142, 0.3, 0.92]),
            k(&SOFT, [-0.138, 0.12, 0.56], [0.138, 0.3, 0.92]),
            k(&SOFT, [0.142, 0.12, 0.56], [0.42, 0.3, 0.92]),
        ],
    },
    Preset {
        id: "draft_sofa_l_left",
        group: Group::Living,
        default_size: (2.6, 1.7, 0.82),
        parts: &[
            k(&L_LEFT, [-0.5, -0.5, 0.05], [0.5, 0.5, 0.45]),
            b([-0.48, -0.48, 0.0], [-0.46, -0.45, 0.05]),
            b([-0.26, -0.48, 0.0], [-0.24, -0.45, 0.05]),
            b([-0.48, 0.45, 0.0], [-0.46, 0.48, 0.05]),
            b([0.46, 0.45, 0.0], [0.48, 0.48, 0.05]),
            k(&ROUNDED, [-0.5, 0.36, 0.45], [0.5, 0.5, 1.0]),
            k(&ROUNDED, [0.44, 0.1, 0.45], [0.5, 0.36, 0.75]),
            k(&SOFT, [-0.49, -0.49, 0.45], [-0.23, 0.35, 0.6]),
            k(&SOFT, [-0.21, 0.11, 0.45], [0.43, 0.35, 0.6]),
            k(&SOFT, [-0.48, 0.26, 0.56], [-0.01, 0.38, 0.92]),
            k(&SOFT, [0.01, 0.26, 0.56], [0.43, 0.38, 0.92]),
        ],
    },
    Preset {
        id: "draft_armchair",
        group: Group::Living,
        default_size: (0.85, 0.85, 0.8),
        parts: &[
            k(&ROUNDED, [-0.5, -0.45, 0.1], [0.5, 0.5, 0.45]),
            c([-0.42, -0.4, 0.0], [-0.36, -0.34, 0.1]),
            c([0.36, -0.4, 0.0], [0.42, -0.34, 0.1]),
            c([-0.42, 0.38, 0.0], [-0.36, 0.44, 0.1]),
            c([0.36, 0.38, 0.0], [0.42, 0.44, 0.1]),
            k(&ROUNDED, [-0.5, 0.3, 0.45], [0.5, 0.5, 1.0]),
            k(&ROUNDED, [-0.5, -0.45, 0.45], [-0.36, 0.3, 0.72]),
            k(&ROUNDED, [0.36, -0.45, 0.45], [0.5, 0.3, 0.72]),
            k(&SOFT, [-0.35, -0.43, 0.45], [0.35, 0.29, 0.62]),
        ],
    },
    Preset {
        id: "draft_coffee_table",
        group: Group::Living,
        default_size: (1.1, 0.6, 0.4),
        parts: &[
            k(&EDGE, [-0.5, -0.5, 0.88], [0.5, 0.5, 1.0]),
            k(&EDGE, [-0.46, -0.44, 0.2], [0.46, 0.44, 0.27]),
            c([-0.47, -0.45, 0.0], [-0.42, -0.37, 0.88]),
            c([0.42, -0.45, 0.0], [0.47, -0.37, 0.88]),
            c([-0.47, 0.37, 0.0], [-0.42, 0.45, 0.88]),
            c([0.42, 0.37, 0.0], [0.47, 0.45, 0.88]),
        ],
    },
    Preset {
        id: "draft_plant",
        group: Group::Living,
        default_size: (0.45, 0.45, 1.1),
        parts: &[
            k(&POT, [-0.3, -0.3, 0.0], [0.3, 0.3, 0.32]),
            k(&GLOBE, [-0.5, -0.5, 0.3], [0.5, 0.5, 0.85]),
            k(&GLOBE, [-0.32, -0.3, 0.7], [0.3, 0.32, 1.0]),
        ],
    },
    // Sleeping
    Preset {
        id: "draft_bed_double",
        group: Group::Sleeping,
        default_size: (1.8, 2.1, 1.0),
        parts: &[
            k(&EDGE, [-0.5, -0.5, 0.08], [0.5, 0.47, 0.3]),
            b([-0.47, -0.48, 0.0], [-0.44, -0.45, 0.08]),
            b([0.44, -0.48, 0.0], [0.47, -0.45, 0.08]),
            b([-0.47, 0.42, 0.0], [-0.44, 0.45, 0.08]),
            b([0.44, 0.42, 0.0], [0.47, 0.45, 0.08]),
            k(&ROUNDED, [-0.48, -0.49, 0.3], [0.48, 0.45, 0.5]),
            k(&ROUNDED, [-0.5, 0.46, 0.08], [0.5, 0.5, 1.0]),
            k(&SOFT, [-0.44, 0.27, 0.5], [-0.03, 0.43, 0.6]),
            k(&SOFT, [0.03, 0.27, 0.5], [0.44, 0.43, 0.6]),
            k(&ROUNDED, [-0.485, -0.495, 0.48], [0.485, 0.22, 0.56]),
        ],
    },
    Preset {
        id: "draft_nightstand",
        group: Group::Sleeping,
        default_size: (0.5, 0.4, 0.5),
        parts: &[
            k(&EDGE, [-0.5, -0.47, 0.12], [0.5, 0.5, 1.0]),
            k(&EDGE, [-0.46, -0.5, 0.56], [0.46, -0.47, 0.94]),
            k(&EDGE, [-0.46, -0.5, 0.16], [0.46, -0.47, 0.52]),
            c([-0.45, -0.42, 0.0], [-0.37, -0.32, 0.12]),
            c([0.37, -0.42, 0.0], [0.45, -0.32, 0.12]),
            c([-0.45, 0.32, 0.0], [-0.37, 0.42, 0.12]),
            c([0.37, 0.32, 0.0], [0.45, 0.42, 0.12]),
        ],
    },
    Preset {
        id: "draft_wardrobe",
        group: Group::Sleeping,
        default_size: (1.6, 0.6, 2.2),
        parts: &[
            k(&EDGE, [-0.5, -0.47, 0.02], [0.5, 0.5, 1.0]),
            b([-0.48, -0.45, 0.0], [0.48, 0.48, 0.02]),
            k(&EDGE, [-0.495, -0.49, 0.03], [-0.005, -0.47, 0.99]),
            k(&EDGE, [0.005, -0.49, 0.03], [0.495, -0.47, 0.99]),
            b([-0.025, -0.5, 0.45], [-0.015, -0.49, 0.6]),
            b([0.015, -0.5, 0.45], [0.025, -0.49, 0.6]),
        ],
    },
    // Kitchen
    Preset {
        id: "draft_kitchen_run",
        group: Group::Kitchen,
        default_size: (2.4, 0.62, 0.92),
        parts: &[
            k(&EDGE, [-0.5, -0.42, 0.11], [0.5, 0.5, 0.95]),
            b([-0.5, -0.36, 0.0], [0.5, 0.5, 0.11]),
            k(&EDGE, [-0.5, -0.5, 0.95], [0.5, 0.5, 1.0]),
            k(&EDGE, [-0.495, -0.44, 0.12], [-0.255, -0.42, 0.93]),
            k(&EDGE, [-0.25, -0.44, 0.12], [-0.005, -0.42, 0.93]),
            k(&EDGE, [0.005, -0.44, 0.12], [0.25, -0.42, 0.93]),
            k(&EDGE, [0.255, -0.44, 0.12], [0.495, -0.42, 0.93]),
        ],
    },
    Preset {
        id: "draft_fridge",
        group: Group::Kitchen,
        default_size: (0.6, 0.65, 1.85),
        parts: &[
            k(&EDGE, [-0.5, -0.45, 0.0], [0.5, 0.5, 1.0]),
            k(&EDGE, [-0.49, -0.48, 0.01], [0.49, -0.45, 0.6]),
            k(&EDGE, [-0.49, -0.48, 0.61], [0.49, -0.45, 0.99]),
            b([0.38, -0.5, 0.45], [0.42, -0.48, 0.58]),
            b([0.38, -0.5, 0.63], [0.42, -0.48, 0.8]),
        ],
    },
    Preset {
        id: "draft_dining_table_round",
        group: Group::Kitchen,
        default_size: (1.2, 1.2, 0.75),
        parts: &[
            c([-0.5, -0.5, 0.95], [0.5, 0.5, 1.0]),
            k(&PEDESTAL, [-0.3, -0.3, 0.0], [0.3, 0.3, 0.95]),
        ],
    },
    Preset {
        id: "draft_chair",
        group: Group::Kitchen,
        default_size: (0.45, 0.52, 0.88),
        parts: &[
            k(&ROUNDED, [-0.5, -0.5, 0.5], [0.5, 0.42, 0.57]),
            c([-0.46, -0.46, 0.0], [-0.38, -0.38, 0.5]),
            c([0.38, -0.46, 0.0], [0.46, -0.38, 0.5]),
            c([-0.46, 0.38, 0.0], [-0.38, 0.46, 1.0]),
            c([0.38, 0.38, 0.0], [0.46, 0.46, 1.0]),
            k(&ROUNDED, [-0.44, 0.38, 0.7], [0.44, 0.5, 0.98]),
        ],
    },
    // Bath
    Preset {
        id: "draft_bathtub",
        group: Group::Bath,
        default_size: (1.7, 0.75, 0.58),
        parts: &[
            k(&ROUNDED, [-0.5, -0.5, 0.0], [0.5, -0.38, 1.0]),
            k(&ROUNDED, [-0.5, 0.38, 0.0], [0.5, 0.5, 1.0]),
            k(&ROUNDED, [-0.5, -0.45, 0.0], [-0.42, 0.45, 1.0]),
            k(&ROUNDED, [0.42, -0.45, 0.0], [0.5, 0.45, 1.0]),
            k(&ROUNDED, [-0.43, -0.39, 0.0], [0.43, 0.39, 0.35]),
        ],
    },
    Preset {
        id: "draft_toilet",
        group: Group::Bath,
        default_size: (0.38, 0.6, 0.8),
        parts: &[
            k(&ROUNDED, [-0.5, 0.3, 0.45], [0.5, 0.5, 1.0]),
            k(&BOWL, [-0.48, -0.5, 0.0], [0.48, 0.3, 0.5]),
            k(&SOFT, [-0.47, -0.48, 0.5], [0.47, 0.3, 0.54]),
        ],
    },
    Preset {
        id: "draft_washbasin",
        group: Group::Bath,
        default_size: (0.6, 0.45, 0.85),
        parts: &[
            k(&EDGE, [-0.47, -0.42, 0.25], [0.47, 0.5, 0.86]),
            k(&EDGE, [-0.45, -0.45, 0.27], [0.45, -0.42, 0.84]),
            k(&ROUNDED, [-0.5, -0.5, 0.86], [0.5, 0.5, 0.96]),
            c([-0.035, 0.3, 0.96], [0.035, 0.4, 1.0]),
        ],
    },
    // Work
    Preset {
        id: "draft_desk",
        group: Group::Work,
        default_size: (1.4, 0.7, 0.75),
        parts: &[
            k(&EDGE, [-0.5, -0.5, 0.95], [0.5, 0.5, 1.0]),
            b([-0.48, -0.46, 0.0], [-0.45, -0.4, 0.95]),
            b([0.45, -0.46, 0.0], [0.48, -0.4, 0.95]),
            b([-0.48, 0.4, 0.0], [-0.45, 0.46, 0.95]),
            b([0.45, 0.4, 0.0], [0.48, 0.46, 0.95]),
            k(&EDGE, [0.2, -0.4, 0.55], [0.44, 0.45, 0.95]),
        ],
    },
    Preset {
        id: "draft_office_chair",
        group: Group::Work,
        default_size: (0.65, 0.65, 1.1),
        parts: &[
            k(&STAR, [-0.5, -0.5, 0.0], [0.5, 0.5, 0.05]),
            c([-0.05, -0.05, 0.05], [0.05, 0.05, 0.42]),
            k(&SOFT, [-0.38, -0.4, 0.4], [0.38, 0.3, 0.5]),
            b([-0.04, 0.3, 0.42], [0.04, 0.36, 0.56]),
            k(&SOFT, [-0.35, 0.28, 0.52], [0.35, 0.4, 1.0]),
            k(&ROUNDED, [-0.43, -0.2, 0.5], [-0.38, 0.15, 0.64]),
            k(&ROUNDED, [0.38, -0.2, 0.5], [0.43, 0.15, 0.64]),
        ],
    },
    Preset {
        id: "draft_shelf",
        group: Group::Work,
        default_size: (0.8, 0.35, 1.9),
        parts: &[
            k(&EDGE, [-0.5, -0.5, 0.0], [-0.46, 0.5, 1.0]),
            k(&EDGE, [0.46, -0.5, 0.0], [0.5, 0.5, 1.0]),
            b([-0.46, 0.47, 0.0], [0.46, 0.5, 1.0]),
            k(&EDGE, [-0.46, -0.5, 0.0], [0.46, 0.47, 0.03]),
            k(&EDGE, [-0.46, -0.5, 0.24], [0.46, 0.47, 0.27]),
            k(&EDGE, [-0.46, -0.5, 0.48], [0.46, 0.47, 0.51]),
            k(&EDGE, [-0.46, -0.5, 0.72], [0.46, 0.47, 0.75]),
            k(&EDGE, [-0.46, -0.5, 0.97], [0.46, 0.47, 1.0]),
        ],
    },
    // Lamps
    Preset {
        id: "draft_pendant",
        group: Group::Lamps,
        default_size: (0.4, 0.4, 0.9),
        parts: &[
            c([-0.2, -0.2, 0.97], [0.2, 0.2, 1.0]),
            c([-0.012, -0.012, 0.6], [0.012, 0.012, 0.97]),
            k(&BELL, [-0.5, -0.5, 0.12], [0.5, 0.5, 0.6]),
            ce([-0.42, -0.42, 0.1], [0.42, 0.42, 0.12]),
        ],
    },
    Preset {
        id: "draft_ceiling_panel",
        group: Group::Lamps,
        default_size: (0.6, 0.6, 0.05),
        parts: &[
            k(&EDGE, [-0.5, -0.5, 0.4], [0.5, 0.5, 1.0]),
            e([-0.47, -0.47, 0.0], [0.47, 0.47, 0.4]),
        ],
    },
    Preset {
        id: "draft_floor_lamp_slim",
        group: Group::Lamps,
        default_size: (0.28, 0.28, 1.5),
        parts: &[
            c([-0.5, -0.5, 0.0], [0.5, 0.5, 0.03]),
            c([-0.06, -0.06, 0.03], [0.06, 0.06, 0.12]),
            ce([-0.12, -0.12, 0.12], [0.12, 0.12, 0.98]),
            c([-0.14, -0.14, 0.98], [0.14, 0.14, 1.0]),
        ],
    },
    Preset {
        id: "draft_table_globe",
        group: Group::Lamps,
        default_size: (0.25, 0.25, 0.35),
        parts: &[
            c([-0.35, -0.35, 0.0], [0.35, 0.35, 0.08]),
            c([-0.08, -0.08, 0.08], [0.08, 0.08, 0.2]),
            ke(&GLOBE, [-0.5, -0.5, 0.2], [0.5, 0.5, 1.0]),
        ],
    },
    // Audio
    Preset {
        id: "draft_speaker_tall",
        group: Group::Audio,
        default_size: (0.2, 0.28, 1.0),
        parts: &[
            k(&ROUNDED, [-0.5, -0.45, 0.04], [0.5, 0.5, 1.0]),
            b([-0.45, -0.4, 0.0], [0.45, 0.45, 0.04]),
            t(c([-0.3, -0.5, 0.78], [0.3, -0.45, 0.9]), Turn::AlongY),
            t(c([-0.4, -0.5, 0.55], [0.4, -0.45, 0.71]), Turn::AlongY),
            t(c([-0.4, -0.5, 0.35], [0.4, -0.45, 0.51]), Turn::AlongY),
        ],
    },
    Preset {
        id: "draft_speaker_compact",
        group: Group::Audio,
        default_size: (0.12, 0.12, 0.16),
        parts: &[
            k(&ROUNDED, [-0.5, -0.5, 0.0], [0.5, 0.5, 0.97]),
            c([-0.25, -0.25, 0.97], [0.25, 0.25, 1.0]),
        ],
    },
    Preset {
        id: "draft_soundbar",
        group: Group::Audio,
        default_size: (1.0, 0.1, 0.07),
        parts: &[k(&ROUNDED, [-0.5, -0.5, 0.0], [0.5, 0.5, 1.0])],
    },
    Preset {
        id: "draft_subwoofer",
        group: Group::Audio,
        default_size: (0.35, 0.35, 0.38),
        parts: &[
            k(&ROUNDED, [-0.5, -0.45, 0.0], [0.5, 0.5, 1.0]),
            t(c([-0.38, -0.5, 0.12], [0.38, -0.45, 0.88]), Turn::AlongY),
        ],
    },
    // Sensors
    Preset {
        id: "draft_sensor_temp",
        group: Group::Sensors,
        default_size: (0.06, 0.025, 0.06),
        parts: &[
            k(&ROUNDED, [-0.5, -0.3, 0.0], [0.5, 0.5, 1.0]),
            e([-0.36, -0.5, 0.3], [0.36, -0.3, 0.85]),
        ],
    },
    Preset {
        id: "draft_sensor_motion",
        group: Group::Sensors,
        default_size: (0.08, 0.08, 0.05),
        parts: &[
            c([-0.5, -0.5, 0.0], [0.5, 0.5, 0.3]),
            k(&DOME, [-0.42, -0.42, 0.3], [0.42, 0.42, 1.0]),
        ],
    },
    Preset {
        id: "draft_thermostat",
        group: Group::Sensors,
        default_size: (0.08, 0.04, 0.08),
        parts: &[
            k(&EDGE, [-0.5, 0.1, 0.0], [0.5, 0.5, 1.0]),
            t(c([-0.42, -0.45, 0.08], [0.42, 0.1, 0.92]), Turn::AlongY),
            t(ce([-0.22, -0.5, 0.28], [0.22, -0.45, 0.72]), Turn::AlongY),
        ],
    },
    Preset {
        id: "draft_smoke",
        group: Group::Sensors,
        default_size: (0.12, 0.12, 0.05),
        parts: &[k(&DISC, [-0.5, -0.5, 0.0], [0.5, 0.5, 1.0])],
    },
];

/// The object drafts (P8.10.2): the `draft_*` presets, in library order.
pub fn drafts() -> impl Iterator<Item = &'static Preset> {
    PRESETS.iter().filter(|p| p.id.starts_with("draft_"))
}

/// Every kit shape a preset uses, once each, in first-use order: the renderer builds its
/// mesh atlas from this list at startup (P8.10.1, D34).
pub fn kit_shapes() -> Vec<&'static ShapeDef> {
    let mut out: Vec<&'static ShapeDef> = Vec::new();
    for b in PRESETS.iter().flat_map(|p| p.parts) {
        if let Shape::Kit(def) = b.shape
            && !out.contains(&def)
        {
            out.push(def);
        }
    }
    out
}

/// The preset with this id.
pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}
