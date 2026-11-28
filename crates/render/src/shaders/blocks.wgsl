struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) m0: vec4<f32>,
    @location(3) m1: vec4<f32>,
    @location(4) m2: vec4<f32>,
    @location(5) m3: vec4<f32>,
    @location(6) color: vec4<f32>,
    @location(7) emissive: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) emissive: vec4<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    let world = model * vec4<f32>(v.pos, 1.0);
    // Normal of a scaled, rotated box: M * (n / s²) is parallel to R * n.
    let s2 = vec3<f32>(dot(v.m0.xyz, v.m0.xyz), dot(v.m1.xyz, v.m1.xyz), dot(v.m2.xyz, v.m2.xyz));
    let m3 = mat3x3<f32>(v.m0.xyz, v.m1.xyz, v.m2.xyz);
    var out: VsOut;
    out.clip = globals.view_proj * world;
    out.normal = m3 * (v.normal / max(s2, vec3<f32>(1e-12)));
    out.color = v.color;
    out.emissive = v.emissive;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let lit = shade(in.color.rgb, in.normal) + in.emissive.rgb * in.emissive.a;
    return vec4<f32>(lit, 1.0);
}
