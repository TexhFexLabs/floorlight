struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) material: u32,
    @location(3) slot: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) @interpolate(flat) material: u32,
    @location(2) @interpolate(flat) dim: f32,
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
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var base = colors.wall.rgb;
    if (in.material == 1u) {
        base = colors.floor.rgb;
    }
    return finish(mix(colors.background.rgb, shade(base, in.normal), in.dim));
}
