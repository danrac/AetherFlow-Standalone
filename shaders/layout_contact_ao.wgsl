// Layout-only screen-space contact indication. Known opaque geometry depth
// only; no hidden/offscreen intersections, no ray tracing, no final shading.
struct Params { width:u32,height:u32,offset:u32,radius:u32,strength:f32,pad0:u32,pad1:u32,pad2:u32 }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var<storage,read> guides:array<vec4<u32>>;
@group(0) @binding(2) var<uniform> p:Params;
@group(0) @binding(3) var output:texture_storage_2d<rgba32float,write>;
fn depth(q:vec2<i32>)->vec4<f32>{
 if any(q<vec2<i32>(0))||q.x>=i32(p.width)||q.y>=i32(p.height){return vec4<f32>(0.);}
 return bitcast<vec4<f32>>(guides[p.offset+u32(q.y)*p.width+u32(q.x)]);
}
fn pair(c:vec4<f32>, q:vec2<i32>, step:vec2<i32>)->f32 {
 let a=depth(q+step);let b=depth(q-step);
 // No guessed samples beyond a silhouette or mixed AA edge.
 if a.w!=1.0||b.w!=1.0||min(a.x,b.x)<=0. {return 0.;}
 // The guide counts nonzero alpha; the actual native group color
 // supplies the exact opaque-sample proof. Partial alpha is excluded
 // from both sides of the contact estimate, not guessed as solid.
 if textureLoad(source,q+step,0).a!=1.0||textureLoad(source,q-step,0).a!=1.0{return 0.;}
 let dz=max(abs(a.x-c.x),abs(b.x-c.x))/c.x;
 // Reciprocal depth is affine on a projected plane: paired residual
 // cancels linear slope, detecting local foreground occlusion instead.
 let bend=max(0.,(a.x+b.x-2.*c.x)/c.x);
 let locality=1.-smoothstep(0.035,0.16,dz);
 return smoothstep(0.0001,0.0013,bend)*locality;
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.width||id.y>=p.height{return;}
 let q=vec2<i32>(id.xy);let color=textureLoad(source,q,0);let c=depth(q);
 if c.w!=1.0||c.x<=0.||color.a!=1.0 {textureStore(output,q,color);return;}
 let radius=i32(p.radius);var occ=0.;
 for(var i=0;i<2;i++){
  let r=select(max(1,radius/3),radius,i==1);
  let d=max(1,i32(round(f32(r)*0.7071)));
  occ=max(occ,pair(c,q,vec2<i32>(r,0)));occ=max(occ,pair(c,q,vec2<i32>(0,r)));
  occ=max(occ,pair(c,q,vec2<i32>(d,d)));occ=max(occ,pair(c,q,vec2<i32>(d,-d)));
 }
 textureStore(output,q,vec4<f32>(color.rgb*(1.-p.strength*occ),color.a));
}
