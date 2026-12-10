struct Params {
    tile: vec4<u32>, // width, height, global x, global y
    page: vec4<u32>, // canvas width, page start row, reserved
}
@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> output_words: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;

fn coverage_byte(value: f32) -> u32 {
    return u32(floor(clamp(value, 0.0, 1.0) * 255.0 + 0.5));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let word_x = gid.x;
    let y = gid.y;
    if word_x >= params.tile.x / 4u || y >= params.tile.y { return; }
    let global_y = params.tile.w + y;
    let page_y = global_y - params.page.y;
    let words_per_row = params.page.x / 4u;
    let word_index = page_y * words_per_row + params.tile.z / 4u + word_x;
    var packed = 0u;
    for (var channel = 0u; channel < 4u; channel += 1u) {
        let local_x = word_x * 4u + channel;
        let alpha = textureLoad(source_texture, vec2<i32>(i32(local_x), i32(y)), 0).a;
        packed |= coverage_byte(alpha) << (channel * 8u);
    }
    output_words[word_index] = packed;
}
