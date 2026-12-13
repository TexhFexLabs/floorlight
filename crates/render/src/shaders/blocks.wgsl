struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) m0: vec4<f32>,
    @location(3) m1: vec4<f32>,
    @location(4) m2: vec4<f32>,
    @location(5) m3: vec4<f32>,
    @location(6) color: vec4<f32>,
    @location(7) emissive: vec4<f32>,
    // x: slot (floor, or wall for leaves); y: 1 = apply the slot's height cap; z: room;
    // w: bit 0 = keep a minimum screen size, the object's half width (mm) above it
    @location(8) slot: vec4<u32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) emissive: vec4<f32>,
    // the uncut, unexploded position for the sun's shadow (P5.2.2)
    @location(3) wpos: vec3<f32>,
    // the room key whose lamps light it (L2)
    @location(4) @interpolate(flat) room: u32,
    // the floor's dim factor (the neon rim fades with it, ADR 0077)
    @location(5) @interpolate(flat) dim: f32,
};

// A spot is drawn at least this many CSS pixels across (scene `SPOT_MIN_CSS_PX`, ADR 0064).
const SPOT_MIN_CSS_PX: f32 = 10.0;

// Screen pixels of the vector `d` at world point `p`.
fn screen_px(p: vec3<f32>, d: vec3<f32>) -> f32 {
    let a = globals.view_proj * vec4<f32>(p, 1.0);
    let b = globals.view_proj * vec4<f32>(p + d, 1.0);
    if (a.w < 1e-3 || b.w < 1e-3) {
        return 1e9;
    }
    return length((b.xy / b.w - a.xy / a.w) * globals.viewport.xy * 0.5);
}

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    // the object's floor: z offset (exploded view), dim, visibility (P2.3.2)
    let st = slot_state(v.slot.x);
    var world = model * vec4<f32>(v.pos, 1.0);
    let wpos = world.xyz;
    // a spot grows about its own axis until it is SPOT_MIN_CSS_PX across (ADR 0064)
    if ((v.slot.w & 1u) != 0u) {
        let half_w = f32(v.slot.w >> 1u) * 0.001;
        let axis = v.m3.xyz;
        let px = max(screen_px(axis, vec3<f32>(half_w, 0.0, 0.0)),
                     screen_px(axis, vec3<f32>(0.0, half_w, 0.0)));
        let want = SPOT_MIN_CSS_PX * 0.5 * max(globals.viewport.z, 1.0);
        let grow = max(1.0, want / max(px, 1e-3));
        world = vec4<f32>(axis.xy + (world.xy - axis.xy) * grow, world.z, world.w);
    }
    // door leaves and window sashes (slot.y = 1) are pressed down with their wall
    if (v.slot.y == 1u) {
        world.z = min(world.z, st.x);
    }
    world.z = world.z + st.y;
    // Normal of a scaled, rotated box: M * (n / s²) is parallel to R * n.
    let s2 = vec3<f32>(dot(v.m0.xyz, v.m0.xyz), dot(v.m1.xyz, v.m1.xyz), dot(v.m2.xyz, v.m2.xyz));
    let m3 = mat3x3<f32>(v.m0.xyz, v.m1.xyz, v.m2.xyz);
    var out: VsOut;
    out.clip = globals.view_proj * world;
    if (st.w < 0.5) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    out.normal = m3 * (v.normal / max(s2, vec3<f32>(1e-12)));
    out.color = vec4<f32>(mix(colors.background.rgb, v.color.rgb, st.z), v.color.a);
    out.emissive = vec4<f32>(v.emissive.rgb, v.emissive.a * st.z);
    out.wpos = wpos;
    out.room = v.slot.z;
    out.dim = st.z;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // the neon plan look (ADR 0077): darker part bodies with a rim; the emitters keep theirs
    let base = neon_body(in.color.rgb, NEON_PART_BODY);
    let lit = shade(base, in.normal, in.wpos, lamp_light(in.normal, in.wpos, in.room)) + neon_rim(in.normal, in.wpos) * in.dim + in.emissive.rgb * in.emissive.a;
    return finish(lit);
}
