// Ground grid (P8.2.3, D15): one world-space quad on the active floor's elevation,
// 1 m lines in `line2`-equivalent alpha with `smoothstep` AA and a radial fade from the
// house centre. Drawn before walls with depth test on and depth write off.

struct GridUniform {
    // xy: house centre (m), z: floor elevation (m), w: quad half-extent (m)
    center_elev_half: vec4<f32>,
    // x: inner fade radius (m), y: outer fade radius (m), z: grid spacing (m), w: unused
    fade: vec4<f32>,
    // rgb: line colour, a: base alpha (line2-equivalent)
    color: vec4<f32>,
};

@group(1) @binding(0) var<uniform> grid: GridUniform;

struct GridOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_xy: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) corner: u32) -> GridOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let xy = grid.center_elev_half.xy + corners[corner] * grid.center_elev_half.w;
    // sit 2 mm below the floor slab so floors always cover the grid without z-fighting
    let world = vec3<f32>(xy, grid.center_elev_half.z - 0.002);
    var out: GridOut;
    out.clip = globals.view_proj * vec4<f32>(world, 1.0);
    out.world_xy = xy;
    return out;
}

@fragment
fn fs_main(in: GridOut) -> @location(0) vec4<f32> {
    let spacing = max(grid.fade.z, 1e-3);
    let coord = in.world_xy / spacing;
    let deriv = max(fwidth(coord), vec2<f32>(1e-4));
    let cell = abs(fract(coord - 0.5) - 0.5) / deriv;
    let line = 1.0 - min(min(cell.x, cell.y), 1.0);
    let aa = smoothstep(0.0, 1.0, line);

    let dist = length(in.world_xy - grid.center_elev_half.xy);
    let inner = grid.fade.x;
    let outer = max(grid.fade.y, inner + 1e-4);
    let radial = 1.0 - smoothstep(inner, outer, dist);

    let alpha = aa * radial * grid.color.a * (1.0 - colors.params.x * 0.5);
    if (alpha <= 0.001) {
        discard;
    }
    return vec4<f32>(grid.color.rgb, alpha);
}
