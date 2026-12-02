struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    // width, height, edge width (px), 1 = smooth (AA) edges at Ultra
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
    // premixed vertical wall face colour: mix(background, wall, 0.18) (P8.2.3, D16)
    wall_side: vec4<f32>,
    // theme lamp glow colour (linear RGBA, P8.2.3)
    glow: vec4<f32>,
    // the floor slab of outdoor rooms (P9.2)
    outdoor_floor: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<uniform> colors: Colors;
// per-slot state (cap_z, z_offset, dim, visible), 256 slots per row (P2.3.1)
@group(0) @binding(2) var slot_tex: texture_2d<f32>;
// the heatmap's per-floor field: R value, G coverage (P4.1.4)
@group(0) @binding(3) var heat_tex: texture_2d_array<f32>;
@group(0) @binding(4) var heat_sampler: sampler;

// The sun (P5.2.2): the light matrix, the direction toward the sun and
// x: 1 = a sun is known, y: 1 = day, z: one shadow texel in uv, w: 1 = 16-tap PCF (Ultra).
struct Light {
    view_proj: mat4x4<f32>,
    dir: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(5) var shadow_tex: texture_depth_2d;
@group(0) @binding(6) var shadow_sampler: sampler_comparison;
@group(0) @binding(7) var<uniform> light: Light;

// A 16-tap Poisson disk in shadow texels, radius 2 (Ultra soft shadows, ADR 0045, D33).
const PCF16 = array<vec2<f32>, 16>(
    vec2<f32>(-1.88, -0.47), vec2<f32>(-1.30, 1.21), vec2<f32>(-0.53, -1.74),
    vec2<f32>(-0.36, 0.42), vec2<f32>(0.21, -0.71), vec2<f32>(0.49, 1.83),
    vec2<f32>(1.06, -1.52), vec2<f32>(1.25, 0.34), vec2<f32>(1.87, -0.31),
    vec2<f32>(-1.06, -0.98), vec2<f32>(-0.87, 0.04), vec2<f32>(0.05, 1.02),
    vec2<f32>(0.78, -0.12), vec2<f32>(1.41, 1.14), vec2<f32>(-1.69, 0.47),
    vec2<f32>(0.31, -1.95),
);

// 1 = lit by the sun, 0 = in shadow; 3×3 PCF, or 16 Poisson taps at Ultra.
fn sun_visibility(world: vec3<f32>) -> f32 {
    let p = light.view_proj * vec4<f32>(world, 1.0);
    let ndc = p.xyz / p.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z > 1.0) {
        return 1.0;
    }
    var sum = 0.0;
    if (light.params.w > 0.5) {
        for (var i = 0; i < 16; i++) {
            let o = PCF16[i] * light.params.z;
            sum += textureSampleCompareLevel(shadow_tex, shadow_sampler, uv + o, ndc.z);
        }
        return sum / 16.0;
    }
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let o = vec2<f32>(f32(dx), f32(dy)) * light.params.z;
            sum += textureSampleCompareLevel(shadow_tex, shadow_sampler, uv + o, ndc.z);
        }
    }
    return sum / 9.0;
}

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

// The heatmap's hatching (owner's choice A1 after preview of P8.9.5): diagonal hairlines
// in the ramp colour, about 1 px wide, 0.30 m apart when cold and 0.14 m when hot, at
// 14–22 % alpha. Quiet like a plan, and the density carries the value besides the colour.
const HATCH_SPACING_COLD: f32 = 0.30;
const HATCH_SPACING_HOT: f32 = 0.14;

// Mixes the heat hatching into a floor's colour. `px` is the world size of one pixel along
// the hatch direction (`fwidth`, taken in uniform control flow by the caller).
fn heat_tint(base: vec3<f32>, world: vec2<f32>, slot: u32, px: f32) -> vec3<f32> {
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
    let spacing = mix(HATCH_SPACING_COLD, HATCH_SPACING_HOT, t.r);
    let d = dot(world, vec2<f32>(0.70710678)) / spacing;
    // distance to the nearest line in metres, against a 1-px wide line
    let dist = abs(fract(d) - 0.5) * spacing;
    let w = max(px, 1e-4);
    let line = 1.0 - smoothstep(0.5 * w, 1.5 * w, (0.5 * spacing) - dist);
    let alpha = mix(0.14, 0.22, t.r) * line * t.g;
    return mix(base, heat_ramp(t.r), alpha);
}

fn slot_state(slot: u32) -> vec4<f32> {
    return textureLoad(slot_tex, vec2<i32>(i32(slot % 256u), i32(slot / 256u)), 0);
}

// Presses a point down to the slot's cap and lifts it by its offset.
fn slot_pos(p: vec3<f32>, st: vec4<f32>) -> vec3<f32> {
    return vec3<f32>(p.xy, min(p.z, st.x) + st.y);
}

// Blueprint shading at `world` (the uncut, unexploded position): without a sun a fixed
// key light plus ambient; by day the sun is the key light and casts shadows; at night a
// flat ambient.
fn shade(color: vec3<f32>, n: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    if (light.params.x < 0.5) {
        let key = normalize(vec3<f32>(0.4, 0.3, 0.86));
        return color * (0.55 + 0.45 * max(dot(normalize(n), key), 0.0));
    }
    if (light.params.y < 0.5) {
        return color * 0.45;
    }
    let lambert = max(dot(normalize(n), light.dir.xyz), 0.0);
    // owner decision 2026-11-29: a stronger sun patch than the old 0.55 + 0.45 · lambert
    return color * (0.4 + 0.8 * lambert * sun_visibility(world));
}

// Greys the colour out by `colors.params.x` (disconnected, P2.1.6).
fn finish(c: vec3<f32>) -> vec4<f32> {
    let grey = vec3<f32>(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)) * 0.6);
    return vec4<f32>(mix(c, grey, colors.params.x), 1.0);
}
