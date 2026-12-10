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

fn card_hash(cell: vec2<u32>, seed: u32) -> f32 {
    var h = cell.x * 0x9e3779b1u ^ cell.y * 0x85ebca77u ^ seed;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777216.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let original = textureLoad(source, pixel, 0);
    let completion = clamp(control(0u) * 0.01, 0.0, 1.0);
    if completion <= 0.0 {
        textureStore(destination, pixel, original);
        return;
    }
    if completion >= 1.0 {
        textureStore(destination, pixel, vec4<f32>(0.0));
        return;
    }
    let size = vec2<f32>(f32(params.width), f32(params.height));
    let grid = vec2<f32>(control(2u), control(1u));
    let tile = (vec2<f32>(pixel) + 0.5) * grid / size;
    let cell = floor(tile);
    let order = u32(control(4u));
    var delay = cell.x / max(1.0, grid.x - 1.0);
    switch order {
        case 1u: { delay = 1.0 - delay; }
        case 2u: { delay = cell.y / max(1.0, grid.y - 1.0); }
        case 3u: { delay = 1.0 - cell.y / max(1.0, grid.y - 1.0); }
        case 4u: { delay = card_hash(vec2<u32>(cell), u32(control(6u))); }
        default: {}
    }
    if order < 4u && select(grid.x, grid.y, order >= 2u) == 1.0 { delay = 0.0; }
    let window = clamp(control(5u) * 0.01, 0.01, 1.0);
    let phase = clamp((completion - delay * (1.0 - window)) / window, 0.0, 1.0);
    if phase <= 0.0 {
        textureStore(destination, pixel, original);
        return;
    }
    var flipped = vec4<f32>(0.0);
    if phase < 0.5 {
        let angle = phase * 3.14159265;
        let axis_is_y = control(3u) >= 0.5;
        let centered = fract(tile) - 0.5;
        let projected = select(centered, centered.yx, axis_is_y);
        let perspective = clamp(control(7u) * 0.01, 0.0, 1.0) * sin(angle);
        let denominator = cos(angle) - perspective * projected.x;
        if denominator > 1e-5 {
            let along = projected.x / denominator;
            let cross = projected.y * (1.0 + along * perspective);
            let uv = select(vec2<f32>(along, cross), vec2<f32>(cross, along), axis_is_y);
            if all(abs(uv) <= vec2<f32>(0.5)) {
                let source_xy = (cell + 0.5 + uv) * size / grid;
                flipped = textureLoad(source, clamp(vec2<i32>(source_xy), vec2<i32>(0), vec2<i32>(size) - 1), 0);
            }
        }
    }
    textureStore(destination, pixel, flipped);
}
