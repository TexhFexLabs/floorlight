// Lamp glow (P5.1.1): additive, depth tested, no depth write. One instanced draw of a unit
// quad (billboard, floor decal and LED line switch in the vertex shader) and one of a cone.

struct GlowIn {
    // a.xyz: billboard centre, decal centre, cone apex or line start; a.w: radius
    @location(1) a: vec4<f32>,
    // cone base centre or line end; decal: clip rectangle (min x, min y, max x, max y)
    @location(2) b: vec4<f32>,
    // premultiplied glow colour; a = 0: off
    @location(3) color: vec4<f32>,
    // kind (0 billboard, 1 decal, 2 line, 3 cone), slot-texture slot
    @location(4) info: vec4<u32>,
};

struct GlowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) @interpolate(flat) kind: u32,
};

const CONE_ALPHA: f32 = 0.25;

fn hidden() -> GlowOut {
    var out: GlowOut;
    // outside the depth range: clipped
    out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    out.uv = vec2<f32>(0.0);
    out.color = vec3<f32>(0.0);
    out.kind = 0u;
    return out;
}

const GLOW_GAIN: f32 = 0.6;

// The glow colour after theme glow tinting (P8.2.3), the floor's dim factor and the
// disconnect greying. Neutral / warm-white lamps use the theme's `glow` colour;
// saturated RGB lamps keep their real hue.
fn glow_strength(g: GlowIn, st: vec4<f32>) -> vec3<f32> {
    let k = max(g.color.a * GLOW_GAIN, 1e-4);
    let rgb = g.color.rgb / k;
    let cmax = max(max(rgb.r, rgb.g), rgb.b);
    let cmin = min(min(rgb.r, rgb.g), rgb.b);
    let sat = select(0.0, (cmax - cmin) / cmax, cmax > 1e-4);
    let w = smoothstep(0.85, 0.55, sat);
    let tinted = mix(g.color.rgb, colors.glow.rgb * g.color.a * GLOW_GAIN, w);
    return tinted * st.z * (1.0 - colors.params.x);
}

@vertex
fn vs_quad(@builtin(vertex_index) corner: u32, g: GlowIn) -> GlowOut {
    let st = slot_state(g.info.y);
    if (g.color.a <= 0.0 || st.w < 0.5) {
        return hidden();
    }
    // corners: 0 (−,−) 1 (+,−) 2 (+,+) 3 (−,−) 4 (+,+) 5 (−,+)
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    var uv = corners[corner];
    let kind = g.info.x;
    let r = g.a.w;
    let a = slot_pos(g.a.xyz, st);
    var world: vec3<f32>;
    if (kind == 1u) {
        // decal: a disc in the floor plane, clipped to its room's bounds (b)
        let xy = clamp(a.xy + uv * r, g.b.xy, g.b.zw);
        uv = (xy - a.xy) / r;
        world = vec3<f32>(xy, a.z);
    } else if (kind == 2u) {
        // line: a band along the segment, widened toward the camera
        let b = slot_pos(g.b.xyz, st);
        let view = globals.eye.xyz - (a + b) * 0.5;
        var side = cross(b - a, view);
        if (dot(side, side) < 1e-10) {
            side = vec3<f32>(0.0, 0.0, 1.0);
        }
        world = mix(a, b, uv.x * 0.5 + 0.5) + normalize(side) * r * uv.y;
    } else {
        // billboard: camera facing through the emitter centre; the lamp head hides the
        // middle and keeps its own colour, the halo shows around it
        let to_eye = globals.eye.xyz - a;
        let fwd = to_eye / max(length(to_eye), 1e-4);
        var right = cross(vec3<f32>(0.0, 0.0, 1.0), fwd);
        if (dot(right, right) < 1e-8) {
            right = vec3<f32>(1.0, 0.0, 0.0);
        }
        right = normalize(right);
        let up = cross(fwd, right);
        world = a + (right * uv.x + up * uv.y) * r;
    }
    var out: GlowOut;
    out.clip = globals.view_proj * vec4<f32>(world, 1.0);
    out.uv = uv;
    out.color = glow_strength(g, st);
    out.kind = kind;
    return out;
}

@fragment
fn fs_quad(in: GlowOut) -> @location(0) vec4<f32> {
    var r2 = dot(in.uv, in.uv);
    if (in.kind == 2u) {
        r2 = in.uv.y * in.uv.y;
    }
    let f = max(1.0 - r2, 0.0);
    // (1 − r²)²; alpha 0 keeps the target's alpha
    return vec4<f32>(in.color * f * f, 0.0);
}

@vertex
fn vs_cone(@location(0) p: vec3<f32>, g: GlowIn) -> GlowOut {
    let st = slot_state(g.info.y);
    if (g.color.a <= 0.0 || st.w < 0.5) {
        return hidden();
    }
    let a = slot_pos(g.a.xyz, st);
    let b = slot_pos(g.b.xyz, st);
    // unit cone: apex at the origin, base at z −1 with radius 1
    let world = a + vec3<f32>(p.xy * g.a.w, 0.0) + (b - a) * (-p.z);
    var out: GlowOut;
    out.clip = globals.view_proj * vec4<f32>(world, 1.0);
    out.uv = vec2<f32>(-p.z, 0.0);
    out.color = glow_strength(g, st) * CONE_ALPHA;
    out.kind = 3u;
    return out;
}

@fragment
fn fs_cone(in: GlowOut) -> @location(0) vec4<f32> {
    // fades to 0 at the base
    return vec4<f32>(in.color * (1.0 - in.uv.x), 0.0);
}
