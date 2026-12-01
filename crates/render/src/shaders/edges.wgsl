struct VsIn {
    @builtin(vertex_index) corner: u32,
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) slot: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) dim: f32,
    // metres along the segment from `a` (the dashed room outline, D31)
    @location(1) along: f32,
    // pixels from the line's centre, signed (the AA edges of Ultra, ADR 0045)
    @location(2) across: f32,
};

// Ultra's smooth edges: the core is this many times the edge width, plus a 1 px feather on
// each side (globals.viewport.w = 1).
const AA_WIDTH: f32 = 1.25;

fn aa_on() -> bool {
    return globals.viewport.w > 0.5;
}

// Half the core width in pixels.
fn core_half() -> f32 {
    return globals.viewport.z * AA_WIDTH * 0.5;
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

// Each segment becomes a screen-space quad (two triangles, six corners) of constant pixel
// width, expanded in the vertex shader.
@vertex
fn vs_main(v: VsIn) -> VsOut {
    var out: VsOut;
    let st = slot_state(v.slot);
    out.dim = st.z;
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
    let half = select(globals.viewport.z * 0.5, core_half() + 1.0, aa_on());
    let n = normalize(vec2<f32>(-dir.y, dir.x)) * half;
    // corners: 0 a-, 1 b-, 2 b+, 3 a-, 4 b+, 5 a+
    let at_b = v.corner == 1u || v.corner == 2u || v.corner == 4u;
    let side = select(-1.0, 1.0, v.corner == 2u || v.corner == 4u || v.corner == 5u);
    var c = select(ca, cb, at_b);
    out.along = select(0.0, distance(v.a, v.b), at_b);
    out.across = side * half;
    let offset = n * side / size * 2.0 * c.w;
    c = vec4<f32>(c.xy + offset, c.z, c.w);
    // pull lines slightly towards the camera so they win against the faces they lie on
    c.z = c.z - 2e-4 * c.w;
    out.clip = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // D16 (P8.2.3), preview 2: fine edges at 0.5 alpha (faded on dimmed floors)
    let c = finish(colors.edge.rgb);
    return vec4<f32>(c.rgb, 0.5 * in.dim * coverage(in.across));
}

// 1 across the core, falling to 0 over the feather; always 1 without AA.
fn coverage(across: f32) -> f32 {
    if (!aa_on()) {
        return 1.0;
    }
    return clamp(core_half() + 0.5 - abs(across), 0.0, 1.0);
}

// The heatmap's dashed room outline (D31, P8.9.5): 0.18 m on, 0.12 m off, stronger than
// the feature edges so it reads over the halftone dots.
const DASH_ON: f32 = 0.18;
const DASH_PERIOD: f32 = 0.30;

@fragment
fn fs_dashed(in: VsOut) -> @location(0) vec4<f32> {
    if (in.along % DASH_PERIOD > DASH_ON) {
        discard;
    }
    let c = finish(colors.edge.rgb);
    return vec4<f32>(c.rgb, 0.8 * in.dim * coverage(in.across));
}
