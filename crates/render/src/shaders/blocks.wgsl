struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) m0: vec4<f32>,
    @location(3) m1: vec4<f32>,
    @location(4) m2: vec4<f32>,
    @location(5) m3: vec4<f32>,
    @location(6) color: vec4<f32>,
    @location(7) emissive: vec4<f32>,
    // x: slot (floor, or wall for leaves); y: 1 = apply the slot's height cap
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
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    // the object's floor: z offset (exploded view), dim, visibility (P2.3.2)
    let st = slot_state(v.slot.x);
    var world = model * vec4<f32>(v.pos, 1.0);
    let wpos = world.xyz;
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
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let lit = shade(in.color.rgb, in.normal, in.wpos, lamp_light(in.normal, in.wpos, in.room)) + in.emissive.rgb * in.emissive.a;
    return finish(lit);
}
