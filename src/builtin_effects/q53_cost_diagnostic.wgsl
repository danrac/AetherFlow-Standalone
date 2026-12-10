// Test-only, read-only classification of natural Q53 result records.
struct Counts { words: array<atomic<u32>, 4>, };
@group(0) @binding(0) var<storage, read> records: array<vec2<u32>>;
@group(0) @binding(1) var<storage, read_write> counts: Counts;
@group(0) @binding(2) var<uniform> extent: vec2<u32>;
var<workgroup> group_has_uncertain: atomic<u32>;
@compute @workgroup_size(8, 8, 1)
fn q53_cost_diagnostic(@builtin(global_invocation_id) gid: vec3<u32>,
                        @builtin(local_invocation_index) local_index: u32,
                        @builtin(workgroup_id) workgroup: vec3<u32>) {
    if local_index == 0u { atomicStore(&group_has_uncertain, 0u); }
    workgroupBarrier();
    if gid.x < extent.x && gid.y < extent.y {
        let index = gid.y * extent.x + gid.x;
        if index < arrayLength(&records) {
            let flag = records[index].y;
            if flag == 1u {
                atomicAdd(&counts.words[0], 1u);
            } else if flag == 0u {
                atomicAdd(&counts.words[1], 1u);
                atomicStore(&group_has_uncertain, 1u);
            } else {
                atomicAdd(&counts.words[2], 1u);
                atomicStore(&group_has_uncertain, 1u);
            }
        } else {
            atomicAdd(&counts.words[2], 1u);
            atomicStore(&group_has_uncertain, 1u);
        }
    }
    workgroupBarrier();
    if local_index == 0u && atomicLoad(&group_has_uncertain) != 0u {
        atomicAdd(&counts.words[3], 1u);
    }
}
