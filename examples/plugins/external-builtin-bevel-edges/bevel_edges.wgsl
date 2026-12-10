struct Params {
    width: u32,
    height: u32,
    hdr: u32,
    parameter_count: u32,
    time_seconds: f32,
    stage_index: u32,
    pad0: u32,
    pad1: u32,
    values: array<vec4<f32>, 64>,
};

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn control(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}

fn local_basis() -> mat2x2<f32> {
    return mat2x2<f32>(vec2<f32>(control(32u), control(33u)),
        vec2<f32>(control(34u), control(35u)));
}

fn layer_size() -> vec2<f32> {
    return vec2<f32>(control(38u), control(39u));
}

fn light_shade(rgb: vec3<f32>, alpha: f32, normal: vec3<f32>) -> vec4<f32> {
    let angle = radians(control(1u));
    let lamp = vec3<f32>(sin(angle), -cos(angle), 1.0) * 0.7071067812;
    let shade = (dot(normal, lamp) - lamp.z) * (2.0 * control(5u));
    let color = vec3<f32>(control(2u), control(3u), control(4u));
    let shaded = rgb * max(0.0, 1.0 + min(0.0, shade)) + alpha * max(0.0, shade) * color;
    return vec4<f32>(select(clamp(shaded, vec3<f32>(0.0), vec3<f32>(alpha)), shaded, params.hdr != 0u), alpha);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let original = textureLoad(source, pixel, 0);
    let basis = local_basis();
    let position = basis * vec2<f32>(pixel) + vec2<f32>(control(36u), control(37u)) + 0.5;
    let dimensions = layer_size();
    let width = min(dimensions.x, dimensions.y) * control(0u);
    let distances = vec4<f32>(position, dimensions - position);
    let nearest = min(min(distances.x, distances.z), min(distances.y, distances.w));
    if nearest < 0.0 || nearest >= width || original.a <= 0.0 || control(5u) <= 0.0 {
        textureStore(destination, pixel, original);
        return;
    }
    var outward = vec2<f32>(0.0, 1.0);
    if nearest == distances.x { outward = vec2<f32>(-1.0, 0.0); }
    else if nearest == distances.z { outward = vec2<f32>(1.0, 0.0); }
    else if nearest == distances.y { outward = vec2<f32>(0.0, -1.0); }
    let normal = vec3<f32>(outward, 1.0) * 0.7071067812;
    textureStore(destination, pixel, light_shade(original.rgb, original.a, normal));
}
