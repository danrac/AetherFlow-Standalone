struct Params {
    dims: vec4<u32>, // block_count, line_count, reserved
}
@group(0) @binding(0) var<storage, read> block_sums: array<u32>;
@group(0) @binding(1) var<storage, read_write> block_offsets: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let line = gid.x;
    if line >= params.dims.y { return; }
    var sum = 0u;
    for (var block = 0u; block < params.dims.x; block += 1u) {
        let index = line * params.dims.x + block;
        block_offsets[index] = sum;
        sum += block_sums[index];
    }
}
