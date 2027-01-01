// Deterministic feasibility binning: each lane scans a contiguous range;
// lane prefix yields ascending source-fragment IDs even across GPU lanes.
// Fixed per-tile capacity is a deliberately bounded prototype. Overflow is
// explicit and MUST trigger fallback rather than partial raster.
struct Fragment {
    s0:vec4<f32>,s1:vec4<f32>,s2:vec4<f32>,
    w0:vec4<f32>,w1:vec4<f32>,w2:vec4<f32>,
    bounds:vec4<u32>,metadata:vec4<u32>,
}
@group(0) @binding(0) var<storage,read> fragments:array<Fragment>;
@group(0) @binding(1) var<uniform> config:vec4<u32>; // fragment count, cols, rows, refs/tile
@group(0) @binding(2) var<storage,read_write> bins:array<vec4<u32>>; // count,overflow,offset,reserved
@group(0) @binding(3) var<storage,read_write> refs:array<u32>;
var<workgroup> lane_counts:array<u32,64>;
var<workgroup> lane_offsets:array<u32,64>;
var<workgroup> total:u32;
fn overlaps(i:u32,t:vec4<u32>)->bool {
    let b=fragments[i].bounds;
    return fragments[i].metadata.x>0u && b.x<t.z && b.z>t.x && b.y<t.w && b.w>t.y;
}
@compute @workgroup_size(64)
fn ordered_bins(@builtin(workgroup_id) wg:vec3<u32>,@builtin(local_invocation_id) local:vec3<u32>){
    let tile=wg.x;
    if tile>=config.y*config.z {return;}
    let lane=local.x;
    let x=(tile%config.y)*16u;
    let y=(tile/config.y)*16u;
    let bounds=vec4<u32>(x,y,x+16u,y+16u);
    let chunk=(config.x+63u)/64u;
    let start=min(lane*chunk,config.x);
    let end=min(start+chunk,config.x);
    var count=0u;
    for(var i=start;i<end;i++){if overlaps(i,bounds){count++;}}
    lane_counts[lane]=count;
    workgroupBarrier();
    if lane==0u {
        var sum=0u;
        for(var k=0u;k<64u;k++){lane_offsets[k]=sum;sum+=lane_counts[k];}
        total=sum;
        bins[tile]=vec4<u32>(sum,select(0u,1u,sum>config.w),tile*config.w,0u);
    }
    workgroupBarrier();
    // No partial reference list is emitted for an overflowing tile.
    if total>config.w {return;}
    var dest=tile*config.w+lane_offsets[lane];
    for(var i=start;i<end;i++){if overlaps(i,bounds){refs[dest]=i;dest++;}}
}
