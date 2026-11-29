// Depth-only shadow pass (P5.2.2): walls, floors, the shadow-only ceiling slabs and the
// object blocks, seen from the sun. No slot state: the full, uncut house casts.

struct Light {
    view_proj: mat4x4<f32>,
    dir: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> light: Light;

@vertex
fn vs_mesh(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    return light.view_proj * vec4<f32>(pos, 1.0);
}

struct BlockIn {
    @location(0) pos: vec3<f32>,
    @location(2) m0: vec4<f32>,
    @location(3) m1: vec4<f32>,
    @location(4) m2: vec4<f32>,
    @location(5) m3: vec4<f32>,
};

@vertex
fn vs_block(v: BlockIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    return light.view_proj * (model * vec4<f32>(v.pos, 1.0));
}
