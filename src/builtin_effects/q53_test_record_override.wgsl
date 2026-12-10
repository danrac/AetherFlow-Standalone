struct OverrideControls {
    mode: u32,
    width: u32,
    height: u32,
    reserved: u32,
};

@group(0) @binding(0) var<storage, read_write> records: array<vec2<u32>>;
@group(0) @binding(1) var<uniform> controls: OverrideControls;
@group(0) @binding(2) var<storage, read_write> route_counts: array<atomic<u32>>;

@compute @workgroup_size(8, 8, 1)
fn q53_test_override(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= controls.width || gid.y >= controls.height { return; }
    let index = gid.y * controls.width + gid.x;
    if index >= arrayLength(&records) { return; }
    var flag = 0u;
    if controls.mode == 1u {
        // Preserve only a genuinely certified value and force the other
        // records through the exact Fullwide fallback. Never promote an
        // uncertain record's zero placeholder to a certified result.
        let keep_certified = records[index].y == 1u && (gid.x + gid.y) % 2u == 0u;
        flag = select(0u, 1u, keep_certified);
        atomicAdd(&route_counts[select(1u, 0u, keep_certified)], 1u);
    } else if controls.mode == 2u {
        flag = 2u;
    } else if controls.mode == 3u {
        flag = 17u;
    } else {
        atomicAdd(&route_counts[1u], 1u);
    }
    records[index].y = flag;
}
