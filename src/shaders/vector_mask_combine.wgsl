struct Params {
    dims: vec4<u32>, // words in page, x dispatch groups, first-mask 1D LUT flag, padding
}
@group(0) @binding(0) var<storage, read_write> current_words: array<u32>;
@group(0) @binding(1) var<storage, read> next_words: array<u32>;
@group(0) @binding(2) var<storage, read> combine_table: array<u32>;
@group(0) @binding(3) var<uniform> params: Params;

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x + gid.y * params.dims.y * 64u;
    if index >= params.dims.x { return; }
    let next = next_words[index];
    var result = 0u;
    if params.dims.z != 0u {
        for (var lane = 0u; lane < 4u; lane += 1u) {
            let b = (next >> (lane * 8u)) & 255u;
            result |= (combine_table[b] & 255u) << (lane * 8u);
        }
    } else {
        let current = current_words[index];
        for (var lane = 0u; lane < 4u; lane += 1u) {
            let a = (current >> (lane * 8u)) & 255u;
            let b = (next >> (lane * 8u)) & 255u;
            result |= (combine_table[a * 256u + b] & 255u) << (lane * 8u);
        }
    }
    current_words[index] = result;
}
