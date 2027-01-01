// The CPU-prepared diagnostic retains its exact existing bin list as a
// no-readback fallback. These ordered GPU references consume its exact
// raster bounds directly and never truncate an overflowing tile.
@group(0) @binding(0) var<storage,read> bounds:array<vec4<u32>>;
@group(0) @binding(1) var<uniform> config:vec4<u32>; // triangles, cols, rows, cap
@group(0) @binding(2) var<storage,read_write> bins:array<u32>;
var<workgroup> counts:array<u32,64>;
var<workgroup> offsets:array<u32,64>;
var<workgroup> total:u32;
fn overlaps(i:u32,t:vec4<u32>)->bool{
 let b=bounds[i];
 return b.x<b.z && b.y<b.w && b.x<t.z && b.z>t.x && b.y<t.w && b.w>t.y;
}
@compute @workgroup_size(64)
fn ordered_scene_bins(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_id) local:vec3<u32>){
 let tile=group.x;let tiles=config.y*config.z;
 if tile>=tiles{return;}
 let lane=local.x;let x=(tile%config.y)*16u;let y=(tile/config.y)*16u;
 let t=vec4<u32>(x,y,x+16u,y+16u);
 let chunk=(config.x+63u)/64u;
 let first=min(lane*chunk,config.x);let last=min(first+chunk,config.x);
 var count=0u;
 for(var i=first;i<last;i++){if overlaps(i,t){count++;}}
 counts[lane]=count;
 workgroupBarrier();
 if lane==0u{
  var sum=0u;
  for(var k=0u;k<64u;k++){offsets[k]=sum;sum+=counts[k];}
  total=sum;
  let base=tiles*3u+tile*config.w;
  bins[tile*3u]=base;bins[tile*3u+1u]=base+min(sum,config.w);bins[tile*3u+2u]=select(0u,1u,sum>config.w);
 }
 workgroupBarrier();
 if total>config.w{return;}
 var destination=tiles*3u+tile*config.w+offsets[lane];
 for(var i=first;i<last;i++){if overlaps(i,t){bins[destination]=i;destination++;}}
}
