//! Furniture presets (P2.2.6, ADR 0015): a few boxes each, in object unit space (x, y
//! −0.5…0.5, z 0…1, scaled by the object size).

/// One box of a preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresetBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// `Body`, `Emitter` (lit by the device: lock pins, thermostat faces) or `Moving`
    /// (blind slabs, fan blades; phase 7).
    pub role: crate::parts::PartRole,
}

/// A multi-box preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    /// Width, depth, height in metres.
    pub default_size: (f32, f32, f32),
    pub parts: &'static [PresetBox],
}

const fn b(min: [f32; 3], max: [f32; 3]) -> PresetBox {
    PresetBox {
        min,
        max,
        role: crate::parts::PartRole::Body,
    }
}

/// A part a cover or fan moves (P7.1.1, P7.1.2).
const fn m(min: [f32; 3], max: [f32; 3]) -> PresetBox {
    PresetBox {
        min,
        max,
        role: crate::parts::PartRole::Moving,
    }
}

/// A part the device lights (P7.1.2, P7.1.3).
const fn e(min: [f32; 3], max: [f32; 3]) -> PresetBox {
    PresetBox {
        min,
        max,
        role: crate::parts::PartRole::Emitter,
    }
}

/// Every preset, in library order.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "sofa",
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
        default_size: (1.6, 2.1, 0.9),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 0.55]),
            b([-0.5, 0.45, 0.55], [0.5, 0.5, 1.0]),
            b([-0.4, 0.28, 0.55], [0.4, 0.42, 0.7]),
        ],
    },
    Preset {
        id: "table",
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
        default_size: (2.4, 0.6, 0.9),
        parts: &[
            b([-0.5, -0.45, 0.0], [0.5, 0.5, 0.95]),
            b([-0.5, -0.5, 0.95], [0.5, 0.5, 1.0]),
        ],
    },
    Preset {
        id: "cabinet",
        default_size: (1.0, 0.5, 2.0),
        parts: &[
            b([-0.48, -0.45, 0.0], [0.48, 0.45, 0.04]),
            b([-0.5, -0.5, 0.04], [0.5, 0.5, 1.0]),
        ],
    },
    Preset {
        id: "tv",
        default_size: (1.2, 0.08, 0.75),
        parts: &[
            b([-0.5, -0.5, 0.12], [0.5, 0.5, 1.0]),
            b([-0.12, -0.5, 0.0], [0.12, 0.5, 0.12]),
        ],
    },
    Preset {
        id: "speaker",
        default_size: (0.22, 0.25, 0.9),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 0.95]),
            b([-0.35, -0.5, 0.95], [0.35, 0.35, 1.0]),
        ],
    },
    Preset {
        id: "soundbar",
        default_size: (1.0, 0.12, 0.08),
        parts: &[b([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0])],
    },
    Preset {
        id: "server",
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
        default_size: (1.2, 0.06, 1.4),
        parts: &[
            b([-0.5, -0.5, 0.94], [0.5, 0.5, 1.0]),
            m([-0.48, -0.3, 0.0], [0.48, 0.3, 0.94]),
        ],
    },
    Preset {
        id: "garage_door",
        default_size: (2.5, 0.08, 2.1),
        parts: &[
            b([-0.5, -0.5, 0.96], [0.5, 0.5, 1.0]),
            m([-0.5, -0.4, 0.0], [0.5, 0.4, 0.96]),
        ],
    },
    Preset {
        id: "fan",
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
        default_size: (0.08, 0.05, 0.16),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 0.7]),
            e([-0.25, -0.5, 0.72], [0.25, 0.5, 1.0]),
        ],
    },
    Preset {
        id: "thermostat",
        default_size: (0.12, 0.03, 0.12),
        parts: &[
            b([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0]),
            e([-0.4, -0.5, 0.2], [0.4, -0.3, 0.8]),
        ],
    },
];

/// The preset with this id.
/// Every kit shape a preset uses: the renderer builds its mesh atlas from this list at
/// startup (P8.10.1, D34). The object drafts (P8.10.2) and the catalogue (P8.10.4) add
/// theirs here.
pub fn kit_shapes() -> &'static [&'static crate::shapes::ShapeDef] {
    &[]
}

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}
