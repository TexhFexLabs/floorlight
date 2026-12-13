struct VsIn {
    @builtin(vertex_index) corner: u32,
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) slot: u32,
    // a corner shared by two walls follows the higher of both (ADR 0063)
    @location(3) slot2: u32,
    @location(4) kind: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) dim: f32,
    // pixels from the line's centre, signed (the feather, ADR 0064)
    @location(1) across: f32,
    @location(2) @interpolate(flat) kind: u32,
};

// Edge kinds (house `outline::kind`).
const KIND_WALL: u32 = 0u;
const KIND_FLOOR: u32 = 1u;
const KIND_LAMP_SYMBOL: u32 = 3u;
const KIND_FOOTPRINT: u32 = 4u;
const KIND_DOOR_SWING: u32 = 6u;

// Half the core width in scene pixels (globals.viewport.z: the core width, set from the
// display scale, ADR 0064).
fn core_half() -> f32 {
    return max(globals.viewport.z, 1.0) * 0.5;
}

// The visible alpha of a kind (ADR 0064): merged outlines draw each line once, so the
// lines can be crisp without darker duplicates.
fn kind_alpha(kind: u32) -> f32 {
    switch kind {
        case KIND_FLOOR, KIND_DOOR_SWING: { return 0.6; }
        case KIND_LAMP_SYMBOL: { return 0.9; }
        case KIND_FOOTPRINT: { return 0.45; }
        // walls, roofs, lamp outlines
        default: { return 0.8; }
    }
}

// The x-ray alpha of a kind: wall outlines and lamp symbols show faintly through what
// hides them (globals.viewport.w: the pass strength, 0 = off), the rest not at all.
fn hidden_alpha(kind: u32) -> f32 {
    switch kind {
        case KIND_WALL: { return 0.12; }
        case KIND_LAMP_SYMBOL: { return 0.35; }
        default: { return 0.0; }
    }
}

const NEAR_W: f32 = 1e-3;

// Moves `p` towards `q` until it lies in front of the camera (w > NEAR_W).
fn clip_near(p: vec4<f32>, q: vec4<f32>) -> vec4<f32> {
    if (p.w >= NEAR_W) {
        return p;
    }
    let t = (NEAR_W - p.w) / (q.w - p.w);
    return mix(p, q, t);
}

// The edge halo (ADR 0077): a glowing theme widens the edge quads and adds a soft falloff
// around the core in the same draw, at every quality level (colors.params.y: its strength,
// 0 = off). Half width in pixels, per edge-width pixel.
const HALO_HALF: f32 = 4.0;
const HALO_GAIN: f32 = 0.6;

fn halo_half() -> f32 {
    return max(globals.viewport.z, 1.0) * HALO_HALF;
}

// How strongly a kind glows: walls and lamp symbols fully, the quieter lines less.
fn kind_halo(kind: u32) -> f32 {
    switch kind {
        case KIND_FLOOR, KIND_DOOR_SWING: { return 0.55; }
        case KIND_FOOTPRINT: { return 0.4; }
        case KIND_LAMP_SYMBOL: { return 1.0; }
        default: { return 1.0; }
    }
}

// Each segment becomes a screen-space quad (two triangles, six corners) of constant pixel
// width, expanded in the vertex shader.
@vertex
fn vs_main(v: VsIn) -> VsOut {
    // the core plus a one-pixel feather on each side, at every quality level; wider by the
    // halo for a glowing theme
    var half = core_half() + 1.0;
    if (colors.params.y > 0.0) {
        half = max(half, halo_half());
    }
    return expand(v, half);
}

// The x-ray pass draws the plain core only.
@vertex
fn vs_hidden(v: VsIn) -> VsOut {
    return expand(v, core_half() + 1.0);
}

// The edge glow (themes v3, ADR 0056): the same segments as wide soft quads, added on top.
// Half width in pixels, per edge-width pixel (so it follows the display scale).
const GLOW_HALF: f32 = 7.0;

@vertex
fn vs_glow(v: VsIn) -> VsOut {
    return expand(v, globals.viewport.z * GLOW_HALF);
}

@fragment
fn fs_glow(in: VsOut) -> @location(0) vec4<f32> {
    // colors.edge.w: the theme's glow strength (0 skips the draw on the CPU side)
    let d = abs(in.across) / (globals.viewport.z * GLOW_HALF);
    let a = colors.edge.w * in.dim * 0.55 * exp(-d * d * 4.0);
    let c = finish(colors.edge.rgb);
    // additive: premultiplied colour, destination alpha kept
    return vec4<f32>(c.rgb * a, 0.0);
}

// The quad of segment `v`, `half` pixels to each side of the line.
fn expand(v: VsIn, half: f32) -> VsOut {
    var out: VsOut;
    let s1 = slot_state(v.slot);
    let s2 = slot_state(v.slot2);
    // the higher cap, the brighter dim, visible while either is (a shared corner)
    let st = vec4<f32>(max(s1.x, s2.x), s1.y, max(s1.z, s2.z), max(s1.w, s2.w));
    out.dim = st.z;
    out.kind = v.kind;
    let ca0 = globals.view_proj * vec4<f32>(slot_pos(v.a, st), 1.0);
    let cb0 = globals.view_proj * vec4<f32>(slot_pos(v.b, st), 1.0);
    if ((ca0.w < NEAR_W && cb0.w < NEAR_W) || st.w < 0.5) {
        // behind the camera or hidden: discarded by clipping
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let ca = clip_near(ca0, cb0);
    let cb = clip_near(cb0, ca0);
    let size = globals.viewport.xy;
    let sa = ca.xy / ca.w * size * 0.5;
    let sb = cb.xy / cb.w * size * 0.5;
    var dir = sb - sa;
    if (dot(dir, dir) < 1e-12) {
        dir = vec2<f32>(1.0, 0.0);
    }
    let along = normalize(dir);
    let n = vec2<f32>(-along.y, along.x) * half;
    // corners: 0 a-, 1 b-, 2 b+, 3 a-, 4 b+, 5 a+
    let at_b = v.corner == 1u || v.corner == 2u || v.corner == 4u;
    let side = select(-1.0, 1.0, v.corner == 2u || v.corner == 4u || v.corner == 5u);
    var c = select(ca, cb, at_b);
    out.across = side * half;
    // square caps of half the core width: lines meeting at a corner close it (ADR 0064)
    let cap = along * core_half() * select(-1.0, 1.0, at_b);
    let offset = (n * side + cap) / size * 2.0 * c.w;
    c = vec4<f32>(c.xy + offset, c.z, c.w);
    // pull lines slightly towards the camera so they win against the faces they lie on
    c.z = c.z - 2e-4 * c.w;
    out.clip = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // the theme's edge colour at the kind's alpha (faded on dimmed floors, ADR 0064)
    let c = finish(colors.edge.rgb).rgb;
    let a = kind_alpha(in.kind) * in.dim * coverage(in.across);
    var halo = 0.0;
    if (colors.params.y > 0.0) {
        let d = abs(in.across) / halo_half();
        halo = colors.params.y * HALO_GAIN * kind_halo(in.kind) * in.dim * exp(-d * d * 6.0);
    }
    // premultiplied (ADR 0077): the core over the scene, the halo added around it
    return vec4<f32>(c * (a + halo * (1.0 - a)), a);
}

// The x-ray pass (ADR 0064): depth Greater, so only the hidden parts of the lines.
@fragment
fn fs_hidden(in: VsOut) -> @location(0) vec4<f32> {
    let a = hidden_alpha(in.kind) * globals.viewport.w;
    if (a <= 0.0) {
        discard;
    }
    let c = finish(colors.edge.rgb);
    return vec4<f32>(c.rgb, a * in.dim * coverage(in.across));
}

// 1 across the core, falling to 0 over the one-pixel feather.
fn coverage(across: f32) -> f32 {
    return clamp(core_half() + 0.5 - abs(across), 0.0, 1.0);
}
