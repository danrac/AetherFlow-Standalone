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

fn sample_clamped(position: vec2<f32>) -> vec4<f32> {
    let hi = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    let position_clamped = clamp(position, vec2<f32>(0.0), vec2<f32>(hi));
    let corner = vec2<i32>(floor(position_clamped));
    let adjacent = min(corner + vec2<i32>(1), hi);
    let f = fract(position_clamped);
    let top = mix(textureLoad(source, corner, 0),
        textureLoad(source, vec2<i32>(adjacent.x, corner.y), 0), f.x);
    let bottom = mix(textureLoad(source, vec2<i32>(corner.x, adjacent.y), 0),
        textureLoad(source, adjacent, 0), f.x);
    return mix(top, bottom, f.y);
}

fn pixel_hash(pixel: vec2<i32>, seed: u32) -> f32 {
    var value = bitcast<u32>(pixel.x)*0x9e3779b9u ^ bitcast<u32>(pixel.y)*0x85ebca6bu ^ seed;
    value = (value ^ (value >> 16u)) * 0x7feb352du;
    value = (value ^ (value >> 15u)) * 0x846ca68bu;
    return f32((value ^ (value >> 16u)) >> 8u) / 16777216.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let basis = mat2x2<f32>(
        vec2<f32>(control(32u), control(33u)),
        vec2<f32>(control(34u), control(35u))
    );
    let extent = vec2<f32>(control(38u), control(39u));
    let pixel_f = vec2<f32>(gid.xy);
    let local = basis * pixel_f + vec2<f32>(control(36u), control(37u)) + vec2<f32>(0.5);
    let det = determinant(basis);
    if abs(det) < 1e-12 {
        textureStore(destination, pixel, input);
        return;
    }
    let output_basis = mat2x2<f32>(
        vec2<f32>(basis[1].y, -basis[0].y),
        vec2<f32>(-basis[1].x, basis[0].x)
    ) * (1.0 / det);
    let amount = control(0u);
    if amount == 0.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let offset = local - extent * vec2<f32>(control(1u), control(2u));
    let count = select(8u, 16u, control(4u) > 0.5);
    let seed = u32(control(5u));
    let jitter = select(0.0, pixel_hash(vec2<i32>(floor(local)), seed) - 0.5, seed != 0u);
    let step = 1.0 / f32(count);
    let zoom = control(3u) == 1.0;
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < count; i++) {
        let t = (f32(i) + 0.5 + jitter) * step - 0.5;
        var sample_offset = offset;
        if zoom {
            sample_offset *= max(0.0, 1.0 + t * amount * 0.01);
        } else {
            let angle = radians(t * amount);
            let c = cos(angle);
            let s = sin(angle);
            sample_offset = vec2<f32>(c*offset.x-s*offset.y, s*offset.x+c*offset.y);
        }
        sum += sample_clamped(pixel_f + output_basis * (sample_offset-offset));
    }
    textureStore(destination, pixel, sum*step);
}
