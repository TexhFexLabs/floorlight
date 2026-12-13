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

// The sun (P5.2.2): the light matrix, the direction toward the sun (the fixed key light
// without a sun) and x: 1 = a sun is known, y: 1 = day, z: one shadow texel in uv, w: 1 =
// 16-tap PCF (Ultra). The face light (L1, ADR 0052): hemisphere sky and ground colours and
// the sun's colour × strength, all following the sun's elevation (lighting.rs).
struct Light {
    view_proj: mat4x4<f32>,
    dir: vec4<f32>,
    params: vec4<f32>,
    sky: vec4<f32>,
    ground: vec4<f32>,
    sun: vec4<f32>,
};
@group(0) @binding(5) var shadow_tex: texture_depth_2d;
@group(0) @binding(6) var shadow_sampler: sampler_comparison;
@group(0) @binding(7) var<uniform> light: Light;

// Room-bound lamp light (L2, ADR 0052, lamps.rs): up to 32 lights sorted by room, and per
// room key (0 outside, 1..254 rooms, 255 never) `start | count << 8`, four keys per vec4.
struct Lamp {
    // position, range (m)
    pos_range: vec4<f32>,
    // cone axis or up; shape: 0 omni, 1 cone, 2 line, 3 up-weighted omni
    dir_shape: vec4<f32>,
    // colour × brightness × gain; the cone's inner cosine
    color_inner: vec4<f32>,
    // the line's end; the cone's outer cosine
    end_outer: vec4<f32>,
};
struct Lamps {
    header: vec4<u32>,
    rooms: array<vec4<u32>, 64>,
    lights: array<Lamp, 32>,
};
@group(0) @binding(8) var<uniform> lamps: Lamps;

// The light of the lamps of `room` at `world` with normal `n`: inverse-square falloff,
// softened near the lamp, with a smooth cutoff at the range; a cone by its angles, a line
// from its nearest point. No shadows: the room key keeps light inside its room.
fn lamp_light(n: vec3<f32>, world: vec3<f32>, room: u32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    if (lamps.header.x == 0u || room > 254u) {
        return sum;
    }
    let e = lamps.rooms[room / 4u][room % 4u];
    let first = min(e & 0xffu, 32u);
    let last = min(first + ((e >> 8u) & 0xffu), 32u);
    let nn = normalize(n);
    for (var i = first; i < last; i++) {
        let l = lamps.lights[i];
        let shape = u32(l.dir_shape.w + 0.5);
        var p = l.pos_range.xyz;
        if (shape == 2u) {
            let ab = l.end_outer.xyz - p;
            let t = clamp(dot(world - p, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
            p = p + ab * t;
        }
        let d = p - world;
        let d2 = max(dot(d, d), 1e-6);
        let to_lamp = d * inverseSqrt(d2);
        let r = d2 / (l.pos_range.w * l.pos_range.w);
        let cutoff = clamp(1.0 - r * r, 0.0, 1.0);
        var k = cutoff * cutoff / max(d2, 0.35);
        let along = dot(-to_lamp, l.dir_shape.xyz);
        if (shape == 1u) {
            k = k * smoothstep(l.end_outer.w, l.color_inner.w, along);
        } else if (shape == 3u) {
            k = k * (0.6 + 0.4 * along);
        }
        sum += l.color_inner.rgb * (k * max(dot(nn, to_lamp), 0.0));
    }
    return sum;
}

// A 16-tap Poisson disk in shadow texels, radius 2 (Ultra soft shadows, ADR 0045, D33).
const PCF16 = array<vec2<f32>, 16>(
    vec2<f32>(-1.88, -0.47), vec2<f32>(-1.30, 1.21), vec2<f32>(-0.53, -1.74),
    vec2<f32>(-0.36, 0.42), vec2<f32>(0.21, -0.71), vec2<f32>(0.49, 1.83),
    vec2<f32>(1.06, -1.52), vec2<f32>(1.25, 0.34), vec2<f32>(1.87, -0.31),
    vec2<f32>(-1.06, -0.98), vec2<f32>(-0.87, 0.04), vec2<f32>(0.05, 1.02),
    vec2<f32>(0.78, -0.12), vec2<f32>(1.41, 1.14), vec2<f32>(-1.69, 0.47),
    vec2<f32>(0.31, -1.95),
);

// 1 = lit by the sun, 0 = in shadow; 3×3 PCF, 16 Poisson taps at Ultra, or 2×2 taps at
// half-texel offsets on the Mobile tier (light.params.w: 0, 1, 2; ADR 0065).
fn sun_visibility(world: vec3<f32>) -> f32 {
    let p = light.view_proj * vec4<f32>(world, 1.0);
    let ndc = p.xyz / p.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z > 1.0) {
        return 1.0;
    }
    var sum = 0.0;
    if (light.params.w > 1.5) {
        for (var i = 0; i < 4; i++) {
            let o = vec2<f32>(f32(i & 1) - 0.5, f32(i >> 1u) - 0.5) * light.params.z;
            sum += textureSampleCompareLevel(shadow_tex, shadow_sampler, uv + o, ndc.z);
        }
        return sum / 4.0;
    }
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

// Face lighting at `world` (the uncut, unexploded position; L1, ADR 0052): a hemisphere
// light (sky above, ground below) plus the sun's Lambert term, shadowed by day. Without a
// sun the fixed key light takes the sun's place, unshadowed; at night the sun term is zero
// and the hemisphere is a calm moonlight. `lamps` adds the room's lamp light (L2); it
// lights at least a mid-dark grey, so a lamp still shows on the near-black floors of the
// dark themes.
const LAMP_MIN_ALBEDO: f32 = 0.22;

fn shade(color: vec3<f32>, n: vec3<f32>, world: vec3<f32>, lamps: vec3<f32>) -> vec3<f32> {
    let nn = normalize(n);
    let hemi = mix(light.ground.rgb, light.sky.rgb, nn.z * 0.5 + 0.5);
    let lambert = max(dot(nn, light.dir.xyz), 0.0);
    var vis = 1.0;
    if (light.params.x > 0.5 && light.params.y > 0.5 && lambert > 0.0) {
        vis = sun_visibility(world);
    }
    let lamp_albedo = max(color, vec3<f32>(LAMP_MIN_ALBEDO));
    return color * (hemi + light.sun.rgb * (lambert * vis)) + lamp_albedo * lamps;
}

// The neon plan look (ADR 0077), scaled by the theme's glow (colors.edge.w, 0 = off) at
// every quality level: bodies fall toward the background so the glowing lines carry the
// shape, grazing faces catch a rim in the edge colour (glassy, without transparency), and
// the lamps' pools on the floor grow brighter.
// Body darkening at full look: wall sides, wall tops, parts. The look is full from a glow
// of 0.5 on (`neon_look`), so a subtle theme still gets clearly darker bodies.
const NEON_WALL_SIDE: f32 = 0.75;
const NEON_WALL_TOP: f32 = 0.3;
const NEON_PART_BODY: f32 = 0.45;
const NEON_RIM: f32 = 0.12;
const NEON_POOL: f32 = 0.5;

fn neon_look() -> f32 {
    return clamp(colors.edge.w * 2.0, 0.0, 1.0);
}

// `base` darkened toward the background by `body` at the full look.
fn neon_body(base: vec3<f32>, body: f32) -> vec3<f32> {
    return mix(base, colors.background.rgb, body * neon_look());
}

// The rim light of a face with normal `n` at `world`, in the edge colour: only faces seen
// nearly edge-on catch it.
fn neon_rim(n: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    if (colors.edge.w <= 0.0) {
        return vec3<f32>(0.0);
    }
    let v = normalize(globals.eye.xyz - world);
    let g = 1.0 - abs(dot(normalize(n), v));
    let g2 = g * g;
    return colors.edge.rgb * (NEON_RIM * colors.edge.w * g2 * g2 * g);
}

// Greys the colour out by `colors.params.x` (disconnected, P2.1.6).
fn finish(c: vec3<f32>) -> vec4<f32> {
    let grey = vec3<f32>(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)) * 0.6);
    return vec4<f32>(mix(c, grey, colors.params.x), 1.0);
}
