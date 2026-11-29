struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    // width, height, edge width (px), unused
    viewport: vec4<f32>,
};

struct Colors {
    wall: vec4<f32>,
    floor: vec4<f32>,
    edge: vec4<f32>,
    // x: desaturation (0 normal … 1 grey, while disconnected), yzw unused
    params: vec4<f32>,
    // what dimmed geometry fades toward
    background: vec4<f32>,
    // the heatmap: origin x, y and 1 / extent x, y; zero = off
    heat: vec4<f32>,
    // the floor slot of each heat layer
    heat_slots: array<vec4<u32>, 2>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<uniform> colors: Colors;
// per-slot state (cap_z, z_offset, dim, visible), 256 slots per row (P2.3.1)
@group(0) @binding(2) var slot_tex: texture_2d<f32>;
// the heatmap's per-floor field: R value, G coverage (P4.1.4)
@group(0) @binding(3) var heat_tex: texture_2d_array<f32>;
@group(0) @binding(4) var heat_sampler: sampler;

// blue → cyan → green → yellow → red
fn heat_ramp(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.0) * 4.0;
    let stops = array<vec3<f32>, 5>(
        vec3<f32>(0.15, 0.30, 0.95),
        vec3<f32>(0.10, 0.80, 0.90),
        vec3<f32>(0.20, 0.80, 0.30),
        vec3<f32>(0.95, 0.85, 0.20),
        vec3<f32>(0.95, 0.25, 0.15),
    );
    let i = min(u32(floor(x)), 3u);
    return mix(stops[i], stops[i + 1u], x - f32(i));
}

// Mixes the heat colour into a floor's colour by its coverage.
fn heat_tint(base: vec3<f32>, world: vec2<f32>, slot: u32) -> vec3<f32> {
    if (colors.heat.z == 0.0) {
        return base;
    }
    var layer = -1;
    for (var i = 0; i < 8; i++) {
        if (colors.heat_slots[i / 4][i % 4] == slot) {
            layer = i;
        }
    }
    if (layer < 0) {
        return base;
    }
    let uv = (world - colors.heat.xy) * colors.heat.zw;
    let t = textureSampleLevel(heat_tex, heat_sampler, uv, layer, 0.0);
    return mix(base, heat_ramp(t.r), 0.55 * t.g);
}

fn slot_state(slot: u32) -> vec4<f32> {
    return textureLoad(slot_tex, vec2<i32>(i32(slot % 256u), i32(slot / 256u)), 0);
}

// Presses a point down to the slot's cap and lifts it by its offset.
fn slot_pos(p: vec3<f32>, st: vec4<f32>) -> vec3<f32> {
    return vec3<f32>(p.xy, min(p.z, st.x) + st.y);
}

// Flat blueprint shading: a fixed key light plus ambient.
fn shade(color: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let key = normalize(vec3<f32>(0.4, 0.3, 0.86));
    return color * (0.55 + 0.45 * max(dot(normalize(n), key), 0.0));
}

// Greys the colour out by `colors.params.x` (disconnected, P2.1.6).
fn finish(c: vec3<f32>) -> vec4<f32> {
    let grey = vec3<f32>(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)) * 0.6);
    return vec4<f32>(mix(c, grey, colors.params.x), 1.0);
}
