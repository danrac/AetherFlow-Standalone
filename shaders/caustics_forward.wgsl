// Appended only to the separate caustic prototype variant of the native
// scene shader. data, triangle_distance_at, dielectric_fresnel, ray_oct_decode,
// unit and ao_ordered_bounds_hit are the actual existing renderer definitions.
struct CausticPlan {
 identity:vec4<u32>, // native shell, absolute ray record A/B, actual light slot
 counts:vec4<u32>, // grid side, chart side, fixed-point quantum/ray, chunk ray offset
 emit_origin:vec4<f32>, emit_u:vec4<f32>,emit_v:vec4<f32>,
 direction_ior:vec4<f32>,light_area:vec4<f32>,
 chart_origin:vec4<f32>,chart_u:vec4<f32>,chart_v:vec4<f32>,chart_normal_area:vec4<f32>,
}
@group(0) @binding(8) var<uniform> caustic:CausticPlan;
@group(0) @binding(9) var<storage,read_write> caustic_flux:array<atomic<u32>>;

// Unlike the legacy camera reflection query (shell0 excludes glass), a
// light photon must see the nearest actual opaque OR dielectric surface.
// Identical BVH order, bias and actual native triangle predicate.
fn caustic_closest_any(origin:vec3<f32>,direction:vec3<f32>)->SceneRayHit{
 let section=data[data[3]+3u];if section==0u{return SceneRayHit(0u,0.0);}
 let tree=data[section+1u];let nodes=data[tree+3u];
 let parallel=direction==vec3<f32>(0.0);
 let safe=select(direction,vec3<f32>(1.0),parallel);
 var nearest=1e12;var hit=0u;var node=0u;
 while node<nodes{
  let branch=tree+node*12u;
  if !ao_ordered_bounds_hit(branch,origin,safe,parallel,nearest){node=data[branch+3u];continue;}
  let first=data[branch+7u];let count=data[branch+8u];
  for(var i=0u;i<count;i++){
   let record=section+4u+(first+i)*40u;
   let d=triangle_distance_at(record,origin,direction,nearest,0.01);
   if d<nearest{nearest=d;hit=record;}
  }
  node+=1u;
 }
 return SceneRayHit(hit,nearest);
}
fn caustic_shell(record:u32)->u32{return u32(abs(vector(record,6u).w));}
struct CausticBoundary{geo:vec3<f32>,shade_normal:vec3<f32>}
fn caustic_boundary(record:u32,point:vec3<f32>,incident:vec3<f32>)->CausticBoundary{
 let a=vector(record,0u).xyz;let b=vector(record,1u).xyz;let c=vector(record,2u).xyz;
 let raw=unit(cross(b-a,c-a));let geo=select(raw,-raw,dot(raw,incident)>0.0);
 var shade_normal=raw;
 if vector(record,6u).w<0.0{
  let e0=b-a;let e1=c-a;let q=point-a;
  let aa=dot(e0,e0);let ab=dot(e0,e1);let bb=dot(e1,e1);let det=aa*bb-ab*ab;
  if abs(det)>1e-12{
   let qa=dot(q,e0);let qb=dot(q,e1);
   let u=(bb*qa-ab*qb)/det;let v=(aa*qb-ab*qa)/det;
   shade_normal=unit(ray_oct_decode(data[record+3u])*(1.0-u-v)+ray_oct_decode(data[record+7u])*u+ray_oct_decode(data[record+11u])*v);
  }
 }
 shade_normal=select(shade_normal,-shade_normal,dot(shade_normal,incident)>0.0);
 if dot(shade_normal,geo)<=0.0{shade_normal=geo;}
 return CausticBoundary(geo,shade_normal);
}
struct CausticInterface{direction:vec3<f32>,throughput:f32}
fn caustic_transmit(incident:vec3<f32>,boundary:CausticBoundary,n0:f32,n1:f32)->CausticInterface{
 var n=boundary.shade_normal;
 var outgoing=refract(incident,n,n0/n1);
 if length(outgoing)>1e-8&&dot(outgoing,boundary.geo)>=0.0{n=boundary.geo;outgoing=refract(incident,n,n0/n1);}
 // This first tier deposits only the physically transmitted branch (TIR
 // contributes zero until a separately qualified internal reflection tier).
 if length(outgoing)<=1e-8||dot(outgoing,boundary.geo)>=0.0{return CausticInterface();}
 outgoing=unit(outgoing);
 let f=dielectric_fresnel(max(dot(-incident,n),0.0),max(dot(-outgoing,n),0.0),n0,n1);
 return CausticInterface(outgoing,1.0-f);
}
fn caustic_chart_uv(p:vec3<f32>)->vec2<f32>{
 let d=p-caustic.chart_origin.xyz;let u=caustic.chart_u.xyz;let v=caustic.chart_v.xyz;
 return vec2<f32>(dot(d,u)/dot(u,u),dot(d,v)/dot(v,v));
}
fn caustic_deposit(p:vec3<f32>,throughput:f32){
 let uv=caustic_chart_uv(p);if any(uv<vec2<f32>(-0.00001))||any(uv>vec2<f32>(1.00001)){return;}
 let side=caustic.counts.y;
 let xy=clamp(uv,vec2<f32>(0.0),vec2<f32>(1.0))*f32(side)-vec2<f32>(0.5);
 let lo=vec2<i32>(floor(xy));let fract_xy=fract(xy);
 let power=u32(floor(clamp(throughput,0.0,1.0)*f32(caustic.counts.z)));
 var remaining=power;
 // Four-bin deterministic bilinear splat, bounded integer total. At chart
 // edges out-of-range weights remain uncollected (no artificial reflection).
 for(var y=0i;y<2i;y++){for(var x=0i;x<2i;x++){
  let q=lo+vec2<i32>(x,y);
  if any(q<vec2<i32>(0))||any(q>=vec2<i32>(i32(side))){continue;}
  let weight=select(1.0-fract_xy.x,fract_xy.x,x==1)*select(1.0-fract_xy.y,fract_xy.y,y==1);
  let flux=min(remaining,u32(floor(f32(power)*weight)));remaining-=flux;
  if flux>0u{atomicAdd(&caustic_flux[u32(q.y)*side+u32(q.x)],flux);}
 }}
}
@compute @workgroup_size(64)
fn caustic_emit(@builtin(global_invocation_id) invocation:vec3<u32>){
 let i=invocation.x+caustic.counts.w;let g=caustic.counts.x;if i>=g*g{return;}
 let uv=(vec2<f32>(f32(i%g),f32(i/g))+vec2<f32>(0.5))/f32(g);
 let direction=caustic.direction_ior.xyz;let eta=caustic.direction_ior.w;
 let origin=caustic.emit_origin.xyz+caustic.emit_u.xyz*uv.x+caustic.emit_v.xyz*uv.y;
 let entry=caustic_closest_any(origin,direction);
 if entry.record==0u||caustic_shell(entry.record)!=caustic.identity.x{return;}
 let p=origin+entry.distance*direction;let e=caustic_boundary(entry.record,p,direction);
 let inside=caustic_transmit(direction,e,1.0,eta);if inside.throughput<=0.0{return;}
 let inside_origin=p-e.geo*0.02;
 let exit=caustic_closest_any(inside_origin,inside.direction);
 if exit.record==0u||caustic_shell(exit.record)!=caustic.identity.x{return;}
 let q=inside_origin+inside.direction*exit.distance;
 let e2=caustic_boundary(exit.record,q,inside.direction);
 let leave=caustic_transmit(inside.direction,e2,eta,1.0);if leave.throughput<=0.0{return;}
 let out_origin=q-e2.geo*0.02;
 let receiver=caustic_closest_any(out_origin,leave.direction);
 if receiver.record!=caustic.identity.y&&receiver.record!=caustic.identity.z{return;}
 if dot(leave.direction,caustic.chart_normal_area.xyz)>=0.0{return;}
 caustic_deposit(out_origin+leave.direction*receiver.distance,inside.throughput*leave.throughput);
}
// Native primary shader world points identify the actual selected receiver
// triangles, not arbitrary pixels near a plane. First scope excludes clipped
// receiver faces and overlapping coincident surfaces by a host certificate.
fn caustic_has_vertex(record:u32,p:vec3<f32>)->bool{
 return all(vector(record,0u).xyz==p)||all(vector(record,1u).xyz==p)||all(vector(record,2u).xyz==p);
}
fn caustic_primary_triangle(base:u32)->bool{
 let a=world_vertex(base,0u);let b=world_vertex(base,1u);let c=world_vertex(base,2u);
 let x=caustic.identity.y;let y=caustic.identity.z;
 return (caustic_has_vertex(x,a)&&caustic_has_vertex(x,b)&&caustic_has_vertex(x,c))||
  (caustic_has_vertex(y,a)&&caustic_has_vertex(y,b)&&caustic_has_vertex(y,c));
}
fn caustic_receiver_irradiance(p:vec3<f32>)->vec3<f32>{
 let uv=caustic_chart_uv(p);if any(uv<vec2<f32>(-0.00001))||any(uv>vec2<f32>(1.00001)){return vec3<f32>(0.0);}
 let side=caustic.counts.y;
 let xy=clamp(uv,vec2<f32>(0.0),vec2<f32>(1.0))*f32(side)-vec2<f32>(0.5);
 let lo=vec2<i32>(floor(xy));let f=fract(xy);var flux=0.0;
 for(var y=0i;y<2i;y++){for(var x=0i;x<2i;x++){
  let q=lo+vec2<i32>(x,y);if any(q<vec2<i32>(0))||any(q>=vec2<i32>(i32(side))){continue;}
  let weight=select(1.0-f.x,f.x,x==1)*select(1.0-f.y,f.y,y==1);
  flux+=weight*f32(atomicLoad(&caustic_flux[u32(q.y)*side+u32(q.x)]));
 }}
 let g=caustic.counts.x;let total=f32(g*g*caustic.counts.z);
 let bin_area=caustic.chart_normal_area.w/f32(side*side);
 return caustic.light_area.xyz*(flux/total)*(caustic.light_area.w/bin_area);
}
// Remove the straight-through light term only where its actual backward
// ray encounters the selected glass; other direct/ambient terms unchanged.
fn caustic_replaces_direct(base:u32,p:vec3<f32>,index:u32)->bool{
 if index!=caustic.identity.w||!caustic_primary_triangle(base){return false;}
 let origin=p+caustic.chart_normal_area.xyz*0.02;
 let h=caustic_closest_any(origin,-caustic.direction_ior.xyz);
 return h.record!=0u&&caustic_shell(h.record)==caustic.identity.x;
}
fn caustic_diffuse(base:u32,p:vec3<f32>,color:vec3<f32>,normal:vec3<f32>,view:vec3<f32>,model:vec4<f32>,receiver:u32)->vec3<f32>{
 if !caustic_primary_triangle(base)||!receiver_has_light(receiver,caustic.identity.w)||dot(normal,caustic.chart_normal_area.xyz)<=0.0{return vec3<f32>(0.0);}
 let e=caustic_receiver_irradiance(p);
 // Diffuse energy follows the native conventional vs metallic-roughness
 // material model; the first tier is a diffuse planar receiver only.
 if model.y>0.0{
  let f=fresnel(color,model.z,model.w,abs(dot(normal,view)));
  return e*(vec3<f32>(1.0)-f)*(1.0-model.z)*color/3.14159265359;
 }
 return e*color;
}
