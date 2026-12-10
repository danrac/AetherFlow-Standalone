struct Segment { line: vec4<f32>, arc: vec4<f32> }
struct Params {
    dims: vec4<u32>,
    stroke: vec4<f32>,
    taper: vec4<f32>,
    contour: vec4<f32>,
    inverse_linear: vec4<f32>,
    inverse_offset_aa: vec4<f32>,
    region: vec4<u32>, // global pixel origin for a bounded output tile
}

@group(0) @binding(0) var<storage, read> segments: array<Segment>;
@group(0) @binding(1) var<storage, read> tile_ranges: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read> tile_indices: array<u32>;
@group(0) @binding(3) var coverage_out: texture_storage_2d<rgba32float, write>;
@group(0) @binding(4) var<uniform> params: Params;
@group(0) @binding(5) var coverage_in: texture_2d<f32>;

fn local_point(screen: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(
        dot(params.inverse_linear.xy, screen) + params.inverse_offset_aa.x,
        dot(params.inverse_linear.zw, screen) + params.inverse_offset_aa.y,
    );
}

fn taper_factor(distance: f32) -> f32 {
    let start = params.taper.x;
    let finish = params.taper.y;
    var factor = 1.0;
    if start > 0.0 && distance < start {
        factor = params.taper.z + (1.0 - params.taper.z) * distance / start;
    }
    let from_end = max(0.0, params.contour.x - distance);
    if finish > 0.0 && from_end < finish {
        factor = min(factor, params.taper.w + (1.0 - params.taper.w) * from_end / finish);
    }
    return clamp(factor, 0.0, 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let position = vec2<i32>(gid.xy);
    let input_alpha = textureLoad(coverage_in, position, 0).a;
    if input_alpha <= 0.0 {
        textureStore(coverage_out, position, vec4<f32>(0.0));
        return;
    }
    let global = gid.xy + params.region.xy;
    let tile = (global.y / params.dims.w) * params.dims.z + global.x / params.dims.w;
    let range = tile_ranges[tile];
    let point = local_point(vec2<f32>(global) + vec2<f32>(0.5));
    let total_length = params.contour.x;
    var start_length = params.taper.x;
    var end_length = params.taper.y;
    if start_length + end_length > total_length && start_length + end_length > 0.0 {
        let scale = total_length / (start_length + end_length);
        start_length *= scale;
        end_length *= scale;
    }
    var taper_coverage = 0.0;
    for (var offset = 0u; offset < range.y; offset += 1u) {
        let segment = segments[tile_indices[range.x + offset]];
        let a = segment.line.xy;
        let b = segment.line.zw;
        let delta = b - a;
        let length_squared = dot(delta, delta);
        if length_squared <= 1e-12 { continue; }
        let t = clamp(dot(point - a, delta) / length_squared, 0.0, 1.0);
        let nearest = a + delta * t;
        let centerline_distance = distance(point, nearest);
        let along = mix(segment.arc.x, segment.arc.y, t);
        var factor = 1.0;
        if start_length > 0.0 && along < start_length {
            factor = params.taper.z + (1.0 - params.taper.z) * along / start_length;
        }
        let from_end = total_length - along;
        if end_length > 0.0 && from_end < end_length {
            factor = min(factor, params.taper.w + (1.0 - params.taper.w) * from_end / end_length);
        }
        let radius = params.stroke.x * clamp(factor, 0.0, 1.0);
        let aa = params.inverse_offset_aa.z;
        let edge_coverage = clamp((radius + aa - centerline_distance) / (2.0 * aa), 0.0, 1.0);
        taper_coverage = max(taper_coverage, edge_coverage);
    }
    let input_byte = floor(clamp(input_alpha, 0.0, 1.0) * 255.0 + 0.5);
    let output_byte = floor(input_byte * taper_coverage + 0.5);
    textureStore(coverage_out, position, vec4<f32>(0.0, 0.0, 0.0, output_byte / 255.0));
}
