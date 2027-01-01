// Auxiliary photon-only native open water BVH. No ray into a fictitious shell.
@group(0) @binding(10) var<storage,read> water_data:array<u32>;
fn water_vec3(base:u32)->vec3<f32>{return vec3<f32>(bitcast<f32>(water_data[base]),bitcast<f32>(water_data[base+1u]),bitcast<f32>(water_data[base+2u]));}
fn water_bounds(base:u32,point:vec3<f32>,safe:vec3<f32>,parallel:vec3<bool>,limit:f32)->bool{
 let lo=water_vec3(base);let hi=water_vec3(base+4u);let outside=vec3<bool>(point.x<lo.x||point.x>hi.x,point.y<lo.y||point.y>hi.y,point.z<lo.z||point.z>hi.z);
 if any(select(vec3<bool>(false),outside,parallel)){return false;}
 let a=(lo-point)/safe;let b=(hi-point)/safe;
 let entry=select(min(a,b),vec3<f32>(0.),parallel);let exit=select(max(a,b),vec3<f32>(limit),parallel);
 return max(max(max(0.,entry.x),entry.y),entry.z)<=min(min(min(limit,exit.x),exit.y),exit.z);
}
struct WaterHit{record:u32,distance:f32,u:f32,v:f32}
fn water_closest(origin:vec3<f32>,direction:vec3<f32>,max_distance:f32)->WaterHit{
 let count=water_data[0];let first=water_data[1];let parallel=direction==vec3<f32>(0.);let safe=select(direction,vec3<f32>(1.),parallel);
 var hit=WaterHit(0u,max_distance,0.,0.);var node=0u;
 while node<count{
  let base=4u+node*12u;if !water_bounds(base,origin,safe,parallel,hit.distance){node=water_data[base+3u];continue;}
  for(var i=0u;i<water_data[base+8u];i++){
   let r=first+(water_data[base+7u]+i)*24u;let a=water_vec3(r);let e1=water_vec3(r+4u)-a;let e2=water_vec3(r+8u)-a;
   let h=cross(direction,e2);let det=dot(e1,h);if abs(det)<1e-9{continue;}
   let delta=origin-a;let u=dot(delta,h)/det;if u<0.||u>1.{continue;}
   let q=cross(delta,e1);let v=dot(direction,q)/det;if v<0.||u+v>1.{continue;}
   let d=dot(e2,q)/det;
   // Native ordinal is stable along exactly shared edges.
   if d>.01&&(d<hit.distance||(d==hit.distance&&hit.record!=0u&&water_data[r+3u]<water_data[hit.record+3u])){
    hit=WaterHit(r,d,u,v);
   }
  }node+=1u;
 }
 return hit;
}
fn water_boundary(h:WaterHit,incident:vec3<f32>)->CausticBoundary{
 let r=h.record;let a=water_vec3(r);let b=water_vec3(r+4u);let c=water_vec3(r+8u);
 let raw=unit(cross(b-a,c-a));let geo=select(raw,-raw,dot(raw,incident)>0.);
 var n=unit(water_vec3(r+12u)*(1.-h.u-h.v)+water_vec3(r+16u)*h.u+water_vec3(r+20u)*h.v);
 n=select(n,-n,dot(n,incident)>0.);if dot(n,geo)<=0.{n=geo;}return CausticBoundary(geo,n);
}
@compute @workgroup_size(64)
fn caustic_emit(@builtin(global_invocation_id) invocation:vec3<u32>){
 let i=invocation.x+caustic.counts.w;let g=caustic.counts.x;if i>=g*g{return;}
 let uv=(vec2<f32>(f32(i%g),f32(i/g))+vec2<f32>(0.5))/f32(g);
 let direction=caustic.direction_ior.xyz;let eta=caustic.direction_ior.w;
 let origin=caustic.emit_origin.xyz+caustic.emit_u.xyz*uv.x+caustic.emit_v.xyz*uv.y;
 let blocker=caustic_closest_any(origin,direction);
 let entry=water_closest(origin,direction,blocker.distance);
 if entry.record==0u{return;}
 let p=origin+entry.distance*direction;let e=water_boundary(entry,direction);
 let inside=caustic_transmit(direction,e,1.,eta);if inside.throughput<=0.{return;}
 let refracted_origin=p-e.geo*0.02;
 let receiver=caustic_closest_any(refracted_origin,inside.direction);
 // Opaque submerged cube/other geometry wins the nearest native hit, so
 // rays blocked by these objects never brighten the floor chart.
 if receiver.record!=caustic.identity.y&&receiver.record!=caustic.identity.z{return;}
 if dot(inside.direction,caustic.chart_normal_area.xyz)>=0.{return;}
 caustic_deposit(refracted_origin+inside.direction*receiver.distance,inside.throughput);
}
fn caustic_replaces_direct(base:u32,p:vec3<f32>,index:u32)->bool{
 if index!=caustic.identity.w||!caustic_primary_triangle(base){return false;}
 let origin=p+caustic.chart_normal_area.xyz*0.02;let d=-caustic.direction_ior.xyz;
 let blocker=caustic_closest_any(origin,d);return water_closest(origin,d,blocker.distance).record!=0u;
}
