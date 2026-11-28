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
    unused: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<uniform> colors: Colors;

// Flat blueprint shading: a fixed key light plus ambient.
fn shade(color: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let key = normalize(vec3<f32>(0.4, 0.3, 0.86));
    return color * (0.55 + 0.45 * max(dot(normalize(n), key), 0.0));
}
