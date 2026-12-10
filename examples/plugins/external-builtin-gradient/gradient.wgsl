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

@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var output_tex: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn p(i: u32) -> f32 {
    return params.values[i / 4u][i % 4u];
}

fn legacy_position(pixel: vec2<f32>, size: vec2<f32>) -> f32 {
    let angle = p(1u) * 0.017453292519943295;
    let direction = vec2<f32>(cos(angle), sin(angle));
    let extent = max(dot(size, abs(direction)), 1.0);
    let center = clamp(vec2<f32>(p(2u), p(3u)), vec2<f32>(0.0), vec2<f32>(1.0)) * size;
    let spread = clamp(p(4u), 0.25, 2.0);
    return clamp(dot(pixel - center, direction) / (extent * spread) + 0.5, 0.0, 1.0);
}

fn endpoint_position(pixel: vec2<u32>, shape: f32) -> f32 {
    let extent = vec2<u32>(params.width, params.height);
    let size = vec2<f32>(extent);
    let start = vec2<f32>(p(13u), p(14u)) * size;
    let delta = vec2<f32>(p(15u), p(16u)) * size - start;
    let offset = vec2<f32>(pixel) - start;
    let length2 = dot(delta, delta);
    if length2 < 1e-8 {
        return 0.0;
    }

    var raw: f32;
    if shape == 2.0 {
        raw = sqrt(dot(offset, offset) / length2);
    } else {
        raw = dot(offset, delta) / length2;
    }
    raw = clamp(raw, 0.0, 1.0);
    let scatter = p(17u);
    if scatter > 0.0 {
        // Normalized cells and an integer hash keep the pattern fixed as time advances.
        let cell = pixel * 1024u / extent;
        let hash = (cell.x * 0x9e3779b9u ^ cell.y * 0x85ebca6bu) * 0xc2b2ae35u;
        let noise = f32((hash ^ (hash >> 16u)) & 65535u) / 65535.0 - 0.5;
        raw = clamp(raw + noise * scatter / 1000.0, 0.0, 1.0);
    }
    return raw;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height {
        return;
    }
    let pos = vec2<i32>(gid.xy);
    let src = textureLoad(source_tex, pos, 0);
    let amount = clamp(p(0u), 0.0, 1.0);
    let shape = p(12u);
    var raw: f32;
    if shape == 0.0 {
        raw = legacy_position(vec2<f32>(gid.xy), vec2<f32>(f32(params.width), f32(params.height)));
    } else {
        raw = endpoint_position(gid.xy, shape);
    }
    let midpoint = clamp(p(5u), 0.1, 0.9);
    var t: f32;
    if raw <= midpoint {
        t = 0.5 * raw / midpoint;
    } else {
        t = 0.5 + 0.5 * (raw - midpoint) / (1.0 - midpoint);
    }
    let a = vec3<f32>(p(6u), p(7u), p(8u));
    let b = vec3<f32>(p(9u), p(10u), p(11u));
    let rgb = src.rgb * (1.0 - amount) + mix(a, b, t) * src.a * amount;
    textureStore(output_tex, pos, vec4<f32>(rgb, src.a));
}
