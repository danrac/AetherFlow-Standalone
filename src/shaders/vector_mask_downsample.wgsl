struct Params {
    dims: vec4<u32>, // output width, output page height, high-res page rows, has stack
    page: vec4<u32>, // high-res page index, low-res output start row, has shape, padding
}
@group(0) @binding(0) var<storage, read> stack_words: array<u32>;
@group(0) @binding(1) var<storage, read> shape_words: array<u32>;
@group(0) @binding(2) var output_texture: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var<uniform> params: Params;
@group(0) @binding(4) var source_texture: texture_2d<f32>;

fn stack_byte_at(x: u32, y: u32) -> u32 {
    let local_y = y - params.page.x * params.dims.z;
    let word_index = local_y * params.dims.x + x / 4u;
    return (stack_words[word_index] >> ((x % 4u) * 8u)) & 255u;
}

fn shape_byte_at(x: u32, y: u32) -> u32 {
    let local_y = y - params.page.x * params.dims.z;
    let word_index = local_y * params.dims.x + x / 4u;
    return (shape_words[word_index] >> ((x % 4u) * 8u)) & 255u;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let output_xy = vec2<u32>(gid.x, params.page.y + gid.y);
    var sum = 0u;
    for (var dy = 0u; dy < 4u; dy += 1u) {
        for (var dx = 0u; dx < 4u; dx += 1u) {
            let x = output_xy.x * 4u + dx;
            let y = output_xy.y * 4u + dy;
            var stack_value = 255u;
            if params.dims.w != 0u {
                stack_value = stack_byte_at(x, y);
            }
            var value = stack_value;
            if params.page.z != 0u {
                let shape_value = shape_byte_at(x, y);
                value = (shape_value * stack_value + 127u) / 255u;
            }
            sum += value;
        }
    }
    let downsampled = (sum + 8u) / 16u;
    let coverage = f32(downsampled) / 255.0;
    let source = textureLoad(source_texture, vec2<i32>(output_xy), 0);
    textureStore(output_texture, vec2<i32>(output_xy), source * coverage);
}
