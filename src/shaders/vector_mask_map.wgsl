struct Params {
    dims: vec4<u32>, // words in page, invert flag, x dispatch groups, padding
}
@group(0) @binding(0) var<storage, read_write> source_words: array<u32>;
@group(0) @binding(1) var<uniform> params: Params;

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x + gid.y * params.dims.z * 64u;
    if index >= params.dims.x { return; }
    let source = source_words[index];
    if params.dims.y == 0u {
        return;
    }
    var output = 0u;
    for (var lane = 0u; lane < 4u; lane += 1u) {
        let value = (source >> (lane * 8u)) & 255u;
        output |= (255u - value) << (lane * 8u);
    }
    source_words[index] = output;
}
