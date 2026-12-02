// Screen-space ambient occlusion, the contact shadows of High and Ultra (ADR 0045, 0052):
// a half-resolution AO term from the scene's (multisampled) depth, a 4 × 4 bilateral blur,
// and a multiply onto the resolved scene colour. Self-contained: no common.wgsl.

struct Ssao {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    // world xyz of the eye, unused
    eye: vec4<f32>,
    // radius (m), range bias (m), strength, unused
    params: vec4<f32>,
    // depth width, height, AO width, height (px)
    size: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Ssao;
@group(0) @binding(1) var depth_tex: texture_depth_multisampled_2d;
// the blur's and the composite's input (the AO or the blurred AO)
@group(0) @binding(2) var src_tex: texture_2d<f32>;
@group(0) @binding(3) var src_sampler: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// One full-screen triangle.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: VsOut;
    out.clip = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn depth_at(px: vec2<i32>) -> f32 {
    let max_px = vec2<i32>(u.size.xy) - vec2<i32>(1);
    return textureLoad(depth_tex, clamp(px, vec2<i32>(0), max_px), 0);
}

// The world position of depth pixel `px`.
fn world_at(px: vec2<i32>) -> vec3<f32> {
    let uv = (vec2<f32>(px) + vec2<f32>(0.5)) / u.size.xy;
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth_at(px), 1.0);
    let w = u.inv_view_proj * ndc;
    return w.xyz / w.w;
}

// Eight directions in the upper hemisphere (tangent space, z = normal), denser near the
// centre.
const KERNEL = array<vec3<f32>, 8>(
    vec3<f32>(0.32, 0.10, 0.20), vec3<f32>(-0.25, 0.30, 0.28),
    vec3<f32>(0.05, -0.42, 0.35), vec3<f32>(-0.48, -0.20, 0.30),
    vec3<f32>(0.60, 0.35, 0.45), vec3<f32>(-0.20, 0.72, 0.40),
    vec3<f32>(0.15, -0.30, 0.85), vec3<f32>(-0.70, 0.10, 0.65),
);

// Interleaved gradient noise: a per-pixel rotation of the kernel, removed by the blur.
fn ign(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs_ao(in: VsOut) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.clip.xy * 2.0);
    if (depth_at(px) >= 1.0) {
        // the background: no AO, far away
        return vec4<f32>(1.0, 1e4, 0.0, 1.0);
    }
    let p = world_at(px);
    var n = normalize(cross(world_at(px + vec2<i32>(1, 0)) - p, world_at(px + vec2<i32>(0, 1)) - p));
    if (dot(n, u.eye.xyz - p) < 0.0) {
        n = -n;
    }
    let a = ign(in.clip.xy) * 6.2831853;
    let helper = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.x) > 0.9);
    let t0 = normalize(cross(helper, n));
    let b0 = cross(n, t0);
    let t = t0 * cos(a) + b0 * sin(a);
    let b = cross(n, t);
    let radius = u.params.x;
    var occ = 0.0;
    for (var i = 0; i < 8; i++) {
        let k = KERNEL[i];
        let s = p + (t * k.x + b * k.y + n * k.z) * radius;
        let c = u.view_proj * vec4<f32>(s, 1.0);
        if (c.w <= 0.0) {
            continue;
        }
        let ndc = c.xyz / c.w;
        let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
        if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
            continue;
        }
        let q = world_at(vec2<i32>(uv * u.size.xy));
        // the stored surface is nearer to the eye than the sample point: occluded
        let closer = distance(u.eye.xyz, q) < distance(u.eye.xyz, s) - u.params.y;
        // ignore surfaces far in front (a wall in front of the floor)
        let range = smoothstep(0.0, 1.0, radius / max(distance(p, q), 1e-3));
        occ += select(0.0, range, closer);
    }
    let ao = clamp(1.0 - u.params.z * occ / 8.0, 0.0, 1.0);
    return vec4<f32>(ao, distance(u.eye.xyz, p), 0.0, 1.0);
}

// A 4 × 4 bilateral blur over the AO texture: taps whose eye distance differs from the
// centre's by more than a few percent count less, so the AO stays on its own surface.
@fragment
fn fs_blur(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(src_tex));
    let c = vec2<i32>(in.clip.xy);
    let centre = textureLoad(src_tex, clamp(c, vec2<i32>(0), dims - vec2<i32>(1)), 0);
    let tol = 0.03 * centre.g + 0.02;
    var sum = 0.0;
    var wsum = 0.0;
    for (var y = -2; y < 2; y++) {
        for (var x = -2; x < 2; x++) {
            let q = clamp(c + vec2<i32>(x, y), vec2<i32>(0), dims - vec2<i32>(1));
            let s = textureLoad(src_tex, q, 0);
            let t = (s.g - centre.g) / tol;
            let w = 1.0 / (1.0 + t * t);
            sum += s.r * w;
            wsum += w;
        }
    }
    let ao = sum / max(wsum, 1e-4);
    return vec4<f32>(ao, centre.g, 0.0, 1.0);
}

// The blurred AO, bilinear upsampled; the pipeline multiplies it onto the scene colour.
@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let ao = textureSampleLevel(src_tex, src_sampler, in.uv, 0.0).r;
    return vec4<f32>(ao, ao, ao, 1.0);
}
