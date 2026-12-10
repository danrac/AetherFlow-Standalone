struct Params {
    dims: vec4<u32>,   // width, height, operation, mode/axis/flags
    values: vec4<f32>, // opacity, radius, dilate, inverted
}
@group(0) @binding(0) var input_texture: texture_2d<f32>;
@group(0) @binding(1) var mask_texture: texture_2d<f32>;
@group(0) @binding(2) var output_texture: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var<uniform> params: Params;

fn byte_coverage(value: f32) -> f32 {
    return floor(clamp(value, 0.0, 1.0) * 255.0 + 0.5) / 255.0;
}
fn mask_at(position: vec2<i32>) -> f32 {
    return byte_coverage(textureLoad(mask_texture, position, 0).a);
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let position = vec2<i32>(gid.xy);
    let operation = params.dims.z;
    let mode = params.dims.w;
    let source = textureLoad(input_texture, position, 0);
    let raw_mask = textureLoad(mask_texture, position, 0).a;
    var result = vec4<f32>(0.0);

    if operation == 0u { // invert and apply opacity to one mask
        var value = byte_coverage(raw_mask);
        if params.values.w > 0.5 { value = 1.0 - value; }
        let scaled = clamp(value * params.values.x, 0.0, 1.0);
        if mode == 0u {
            result.a = floor(scaled * 255.0 + 0.5) / 255.0;
        } else {
            // The CPU stack rounds after combining later masks, not before.
            result.a = scaled;
        }
    } else if operation == 1u { // ordered mask combination
        let current = byte_coverage(source.a);
        let next = clamp(raw_mask, 0.0, 1.0);
        var combined = current * next;
        switch mode {
            case 1u: { combined = current + next - current * next; } // add
            case 2u: { combined = current * (1.0 - next); } // subtract
            case 3u: { combined = current + next - 2.0 * current * next; } // difference
            case 4u: { combined = max(current, next); } // lighten
            case 5u: { combined = min(current, next); } // darken
            default: { }
        }
        result.a = floor(clamp(combined, 0.0, 1.0) * 255.0 + 0.5) / 255.0;
    } else if operation == 2u { // multiply premultiplied source by coverage
        result = source * byte_coverage(raw_mask);
    } else if operation == 3u { // separable square min/max morphology
        let offset = i32(params.values.z + 0.5);
        let dilate = params.values.w > 0.5;
        let delta = select(vec2<i32>(0, offset), vec2<i32>(offset, 0), mode == 0u);
        let low_pos = clamp(position - delta, vec2<i32>(0), vec2<i32>(i32(params.dims.x) - 1, i32(params.dims.y) - 1));
        let high_pos = clamp(position + delta, vec2<i32>(0), vec2<i32>(i32(params.dims.x) - 1, i32(params.dims.y) - 1));
        let center = byte_coverage(source.a);
        let low = byte_coverage(textureLoad(input_texture, low_pos, 0).a);
        let high = byte_coverage(textureLoad(input_texture, high_pos, 0).a);
        result.a = select(min(center, min(low, high)), max(center, max(low, high)), dilate);
    } else if operation == 4u { // bounded clipped-window integer box blur
        let radius = i32(params.values.y + 0.5);
        var total = 0u;
        var count = 0u;
        for (var offset = -radius; offset <= radius; offset += 1) {
            var sample_position = position;
            if mode == 0u {
                sample_position.x += offset;
                if sample_position.x < 0 || sample_position.x >= i32(params.dims.x) { continue; }
            } else {
                sample_position.y += offset;
                if sample_position.y < 0 || sample_position.y >= i32(params.dims.y) { continue; }
            }
            let sample_value = byte_coverage(textureLoad(input_texture, sample_position, 0).a);
            total += u32(floor(sample_value * 255.0 + 0.5));
            count += 1u;
        }
        result.a = f32((total + count / 2u) / count) / 255.0;
    } else if operation == 6u { // CPU contract: byte average of a 4x mask
        var total = 0u;
        for (var dy = 0; dy < 4; dy += 1) {
            for (var dx = 0; dx < 4; dx += 1) {
                let sample_position = position * 4 + vec2<i32>(dx, dy);
                total += u32(floor(mask_at(sample_position) * 255.0 + 0.5));
            }
        }
        result.a = f32((total + 8u) / 16u) / 255.0;
    } else if operation == 7u { // transparent coverage for an empty valid path
        result = vec4<f32>(0.0);
    } else { // pass-through, including an unmasked layer
        result = source;
    }
    if operation == 6u {
        let output_position = position + vec2<i32>(i32(params.values.z), i32(params.values.w));
        textureStore(output_texture, output_position, result);
    } else {
        textureStore(output_texture, position, result);
    }
}
