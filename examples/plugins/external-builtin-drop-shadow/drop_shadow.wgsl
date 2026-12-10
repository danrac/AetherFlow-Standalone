// Two passes share a separable alpha kernel. Each group cooperatively loads
// an 8-pixel span, the Gaussian halo, and one extra texel for the subpixel shift.
struct Params {
    width: u32, height: u32, hdr: u32, parameter_count: u32,
    time_seconds: f32, stage_index: u32, pad0: u32, pad1: u32,
    values: array<vec4<f32>, 64>,
};

@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var output_tex: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var original_tex: texture_2d<f32>;

const TILE_SIDE: u32 = 8u;
const MAX_RADIUS: u32 = 64u;
var<workgroup> alpha_tile: array<f32, (TILE_SIDE + 2u * MAX_RADIUS + 1u) * TILE_SIDE>;
var<workgroup> tile_nonempty: atomic<u32>;

fn parameter(i: u32) -> f32 {
    return params.values[i / 4u][i % 4u];
}

fn source_alpha(pos: vec2<i32>) -> f32 {
    if any(pos < vec2<i32>(0)) || any(pos >= vec2<i32>(i32(params.width), i32(params.height))) {
        return 0.0;
    }
    return textureLoad(source_tex, pos, 0).a;
}

fn tile_alpha(index: u32, fraction: f32) -> f32 {
    return mix(alpha_tile[index], alpha_tile[index + TILE_SIDE], fraction);
}

@compute @workgroup_size(8, 8, 1)
fn main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
) {
    let pos = vec2<i32>(gid.xy);
    let inside = gid.x < params.width && gid.y < params.height;
    let horizontal = params.stage_index == 0u;
    let shadow_only = parameter(7u) >= 0.5;
    let opacity = clamp(parameter(0u), 0.0, 100.0) * 0.01;
    if opacity == 0.0 {
        if inside {
            if horizontal || shadow_only {
                textureStore(output_tex, pos, vec4<f32>(0.0));
            } else {
                textureStore(output_tex, pos, textureLoad(original_tex, pos, 0));
            }
        }
        return;
    }

    let angle = radians(clamp(parameter(1u), 0.0, 360.0));
    let distance = clamp(parameter(2u), 0.0, 512.0);
    let softness = clamp(parameter(3u), 0.0, 64.0);
    let radius = u32(ceil(min(3.0 * softness, f32(MAX_RADIUS))));
    let sample_shift = select(cos(angle), -sin(angle), horizontal) * distance;
    let shift_integer = i32(floor(sample_shift));
    let shift_fraction = sample_shift - f32(shift_integer);
    let group_origin = vec2<i32>(group.xy * TILE_SIDE);
    let group_span = TILE_SIDE + 2u * radius + 1u;

    var has_alpha = false;
    for (var i = lid.y * TILE_SIDE + lid.x; i < group_span * TILE_SIDE; i += TILE_SIDE * TILE_SIDE) {
        let along = i32(i / TILE_SIDE) + shift_integer - i32(radius);
        let across = i32(i % TILE_SIDE);
        let offset = select(vec2<i32>(across, along), vec2<i32>(along, across), horizontal);
        let alpha = source_alpha(group_origin + offset);
        alpha_tile[i] = alpha;
        has_alpha = has_alpha || alpha != 0.0;
    }
    // WGSL zero-initializes workgroup storage before invocation.
    if has_alpha {
        atomicStore(&tile_nonempty, 1u);
    }
    workgroupBarrier();

    // Every output sample interpolates two entries. The loaded footprint spans
    // local pixels 0..7, the full radius on each side, and that extra texel.
    // If every alpha in it is exactly zero, the blurred alpha is exactly zero.
    if atomicLoad(&tile_nonempty) == 0u {
        if inside {
            if horizontal || shadow_only {
                textureStore(output_tex, pos, vec4<f32>(0.0));
            } else {
                textureStore(output_tex, pos, textureLoad(original_tex, pos, 0));
            }
        }
        return;
    }

    if !inside {
        return;
    }

    let along = select(lid.y, lid.x, horizontal);
    let across = select(lid.x, lid.y, horizontal);
    let center = (along + radius) * TILE_SIDE + across;
    var sum = tile_alpha(center, shift_fraction);
    var weight_sum = 1.0;
    if radius > 0u {
        let sigma = max(softness, 0.0001);
        let inv_two_sigma_squared = 0.5 / (sigma * sigma);
        let step_ratio = exp(-2.0 * inv_two_sigma_squared);
        var weight = exp(-inv_two_sigma_squared);
        var ratio = weight * step_ratio;
        for (var d = 1u; d <= radius; d += 1u) {
            let offset = d * TILE_SIDE;
            let before = tile_alpha(center - offset, shift_fraction);
            let after = tile_alpha(center + offset, shift_fraction);
            sum += (before + after) * weight;
            weight_sum += 2.0 * weight;
            weight *= ratio;
            ratio *= step_ratio;
        }
    }

    let blurred = sum / weight_sum;
    if horizontal {
        textureStore(output_tex, pos, vec4<f32>(0.0, 0.0, 0.0, blurred));
        return;
    }

    let color = clamp(
        vec3<f32>(parameter(4u), parameter(5u), parameter(6u)),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    let shadow_alpha = clamp(blurred * opacity, 0.0, 1.0);
    if shadow_only {
        textureStore(output_tex, pos, vec4<f32>(color * shadow_alpha, shadow_alpha));
    } else {
        let base = textureLoad(original_tex, pos, 0);
        let behind = shadow_alpha * (1.0 - clamp(base.a, 0.0, 1.0));
        textureStore(output_tex, pos, vec4<f32>(base.rgb + color * behind, base.a + behind));
    }
}
