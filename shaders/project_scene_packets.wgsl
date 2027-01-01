// First direct screen-record path: CPU retains source-face attributes and
// materials, GPU writes final raster screen coordinates and ordered-bin bounds.
// The host admits fully-front layers conservatively; near-clipped and other
// incompatible layers retain CPU packets/bounds. No intermediate readback.
@group(0) @binding(0) var<storage,read_write> records:array<u32>;
@group(0) @binding(1) var<storage,read_write> bounds:array<vec4<u32>>;
@group(0) @binding(2) var<storage,read> camera_table:array<vec4<f32>>;
fn f3(at:u32)->vec3<f32>{return vec3<f32>(bitcast<f32>(records[at]),bitcast<f32>(records[at+1u]),bitcast<f32>(records[at+2u]));}
fn f4(at:u32)->vec4<f32>{return vec4<f32>(f3(at),bitcast<f32>(records[at+3u]));}
fn edge(a:vec2<f32>,b:vec2<f32>,p:vec2<f32>)->f32{return (b.x-a.x)*(p.y-a.y)-(b.y-a.y)*(p.x-a.x);}
@compute @workgroup_size(64)
fn project_scene_packets(@builtin(global_invocation_id) gid:vec3<u32>){
 let id=gid.x;let start=records[3u];if id>=records[start]{return;}
 let base=start+4u+id*112u;let local=base+4u;
 let camera_id=u32(bitcast<f32>(records[local+26u*4u+3u]));if camera_id==0u{return;}
 let at=(camera_id-1u)*6u;
 let row0=camera_table[at].xyz;let row1=camera_table[at+1u].xyz;let row2=camera_table[at+2u].xyz;
 let dims=camera_table[at+3u];let offset=camera_table[at+4u];
 let camera=camera_table[at+5u].xyz;
 for(var i=0u;i<3u;i++){records[local+7u*4u+i]=bitcast<u32>(camera[i]);}
 var screen:array<vec3<f32>,3>;var valid=true;
 for(var i=0u;i<3u;i++){
  let delta=f3(local+(3u+i)*4u)-camera;
  let view=vec3<f32>(dot(row0,delta),dot(row1,delta),dot(row2,delta));
  if view.z>=-1.0{valid=false;}
  let reciprocal=1.0/max(-view.z,1e-6);
  screen[i]=vec3<f32>((dims.xy*0.5+view.xy*dims.z*reciprocal+offset.xy)*dims.w,reciprocal);
 }
 let area=edge(screen[0].xy,screen[1].xy,screen[2].xy);
 if !valid || abs(area)<1e-9{
  bounds[id]=vec4<u32>(0u);
  // Never retain previous orbit's projected screen coordinates.
  for(var i=0u;i<3u;i++){let at=local+i*4u;records[at]=0u;records[at+1u]=0u;records[at+2u]=0u;}
  return;
 }
 let lo=min(screen[0].xy,min(screen[1].xy,screen[2].xy));
 let hi=max(screen[0].xy,max(screen[1].xy,screen[2].xy));
 let extent=vec2<f32>(f32(records[0]),f32(records[1]));
 bounds[id]=vec4<u32>(vec2<u32>(clamp(floor(lo),vec2<f32>(0.0),extent)),vec2<u32>(clamp(ceil(hi),vec2<f32>(0.0),extent)));
 for(var i=0u;i<3u;i++){
  let at=local+i*4u;
  records[at]=bitcast<u32>(screen[i].x);records[at+1u]=bitcast<u32>(screen[i].y);records[at+2u]=bitcast<u32>(screen[i].z);
 }
}
