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
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<uniform> colors: Colors;
// per-slot state (cap_z, z_offset, dim, visible), 256 slots per row (P2.3.1)
@group(0) @binding(2) var slot_tex: texture_2d<f32>;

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
