// Dual-Kawase backdrop blur (P8.2.2, ADR 0042): full-screen triangle with a 5-tap
// downsample and an 8-tap tent upsample. Output alpha is always 1.0 so egui panels
// sampling it stay opaque underneath their glass tint.

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
// xy: 1 / src_size (texel size), z: filter offset, w: unused
@group(0) @binding(2) var<uniform> params: vec4<f32>;

struct BlurOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> BlurOut {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: BlurOut;
    out.clip = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(p.x, 1.0 - p.y);
    return out;
}

@fragment
fn fs_down(in: BlurOut) -> @location(0) vec4<f32> {
    let o = params.xy * params.z;
    var sum = textureSampleLevel(src, src_sampler, in.uv, 0.0) * 4.0;
    sum += textureSampleLevel(src, src_sampler, in.uv - o, 0.0);
    sum += textureSampleLevel(src, src_sampler, in.uv + o, 0.0);
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(o.x, -o.y), 0.0);
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(-o.x, o.y), 0.0);
    return vec4<f32>((sum / 8.0).rgb, 1.0);
}

@fragment
fn fs_up(in: BlurOut) -> @location(0) vec4<f32> {
    let h = params.xy * params.z;
    var sum = textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(-h.x * 2.0, 0.0), 0.0);
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(-h.x, h.y), 0.0) * 2.0;
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(0.0, h.y * 2.0), 0.0);
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(h.x, h.y), 0.0) * 2.0;
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(h.x * 2.0, 0.0), 0.0);
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(h.x, -h.y), 0.0) * 2.0;
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(0.0, -h.y * 2.0), 0.0);
    sum += textureSampleLevel(src, src_sampler, in.uv + vec2<f32>(-h.x, -h.y), 0.0) * 2.0;
    return vec4<f32>((sum / 12.0).rgb, 1.0);
}
