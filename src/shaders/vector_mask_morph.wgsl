struct Params {
    dims: vec4<u32>, // width, height, page rows, page index
    op: vec4<u32>,   // axis, offset, dilate, reserved
    roi: vec4<u32>,  // first packed word, local first row, word count, actual row count
}
@group(0) @binding(0) var<storage, read> previous_page: array<u32>;
@group(0) @binding(1) var<storage, read> current_page: array<u32>;
@group(0) @binding(2) var<storage, read> next_page: array<u32>;
@group(0) @binding(3) var<storage, read_write> output_page: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;

fn pixel_at(x_unclamped: i32, y_unclamped: i32) -> u32 {
    let x = u32(clamp(x_unclamped, 0, i32(params.dims.x) - 1));
    let y = u32(clamp(y_unclamped, 0, i32(params.dims.y) - 1));
    let page_start = params.dims.w * params.dims.z;
    let words_per_row = params.dims.x / 4u;
    var packed = 0u;
    if params.op.x == 0u {
        packed = current_page[(y - page_start) * words_per_row + x / 4u];
    } else if y < page_start {
        let previous_start = page_start - params.dims.z;
        packed = previous_page[(y - previous_start) * words_per_row + x / 4u];
    } else if y >= min(params.dims.y, page_start + params.dims.z) {
        let next_start = page_start + params.dims.z;
        packed = next_page[(y - next_start) * words_per_row + x / 4u];
    } else {
        packed = current_page[(y - page_start) * words_per_row + x / 4u];
    }
    return (packed >> ((x % 4u) * 8u)) & 255u;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let words_per_row = params.dims.x / 4u;
    let page_start = params.dims.w * params.dims.z;
    if gid.x >= params.roi.z || gid.y >= params.roi.w { return; }
    let word = params.roi.x + gid.x;
    let local_y = params.roi.y + gid.y;
    let global_y = page_start + local_y;
    var packed = 0u;
    for (var byte = 0u; byte < 4u; byte += 1u) {
        let x = word * 4u + byte;
        let center = pixel_at(i32(x), i32(global_y));
        let delta = i32(params.op.y);
        var a = center;
        var b = center;
        if params.op.x == 0u {
            a = pixel_at(i32(x) - delta, i32(global_y));
            b = pixel_at(i32(x) + delta, i32(global_y));
        } else {
            a = pixel_at(i32(x), i32(global_y) - delta);
            b = pixel_at(i32(x), i32(global_y) + delta);
        }
        let value = select(min(center, min(a, b)), max(center, max(a, b)), params.op.z != 0u);
        packed |= value << (byte * 8u);
    }
    let output_word = local_y * words_per_row + word;
    output_page[output_word] = packed;
}
