struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) material: u32,
    @location(3) slot: u32,
    @location(4) room: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) @interpolate(flat) material: u32,
    @location(2) @interpolate(flat) dim: f32,
    // the heatmap (P4.1.4): world x/y and the floor slot
    @location(3) world: vec2<f32>,
    @location(4) @interpolate(flat) slot: u32,
    // the uncut, unexploded position for the sun's shadow (P5.2.2)
    @location(5) wpos: vec3<f32>,
    // the room key it faces (L2)
    @location(6) @interpolate(flat) room: u32,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var out: VsOut;
    let st = slot_state(v.slot);
    out.clip = globals.view_proj * vec4<f32>(slot_pos(v.pos, st), 1.0);
    if (st.w < 0.5) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0); // hidden: outside the depth range
    }
    out.normal = v.normal;
    out.material = v.material;
    out.dim = st.z;
    out.world = v.pos.xy;
    out.slot = v.slot;
    out.wpos = v.pos;
    out.room = v.room;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // the heat hatching's pixel size, here in uniform control flow (derivatives)
    let hatch_px = fwidth(dot(in.world, vec2<f32>(0.70710678)));
    // D16 (P8.2.3): premixed side faces with bright top caps
    var base = select(colors.wall_side.rgb, colors.wall.rgb, abs(in.normal.z) > 0.5);
    var lamps = lamp_light(in.normal, in.wpos, in.room);
    // the neon plan look (ADR 0077): dark wall bodies with a rim, bright pools on floors
    var rim = vec3<f32>(0.0);
    let is_floor = in.material == 1u || in.material == 2u;
    if (is_floor) {
        lamps = lamps * (1.0 + NEON_POOL * neon_look());
    } else {
        base = neon_body(base, select(NEON_WALL_SIDE, NEON_WALL_TOP, abs(in.normal.z) > 0.5));
        rim = neon_rim(in.normal, in.wpos);
    }
    if (is_floor) {
        // 2: an outdoor room's slab (P9.2); the heatmap covers it like a room
        base = select(colors.floor.rgb, colors.outdoor_floor.rgb, in.material == 2u);
        // only the top faces of the floor slabs
        if (in.normal.z > 0.5) {
            base = heat_tint(base, in.world, in.slot, hatch_px);
        }
    }
    return finish(mix(colors.background.rgb, shade(base, in.normal, in.wpos, lamps) + rim, in.dim));
}
