// Actual water BVH buffer header word 3 gives the optional native receiver
// chart table. One photon owns exactly one nearest opaque record and deposits
// into at most one chart. No additional resident texture or storage binding.
fn water_chart_base(i:u32)->u32{return water_data[3]+4u+i*20u;}
fn water_chart_lookup(record:u32)->u32{
 let count=water_data[water_data[3]];
 for(var i=0u;i<count;i+=1u){let b=water_chart_base(i);if record==water_data[b]||record==water_data[b+1u]{return i+1u;}}
 return 0u;
}
fn water_primary_chart(base:u32)->u32{
 let a=world_vertex(base,0u);let b=world_vertex(base,1u);let c=world_vertex(base,2u);
 let count=water_data[water_data[3]];
 for(var i=0u;i<count;i+=1u){
  let at=water_chart_base(i);let x=water_data[at];let y=water_data[at+1u];
  if (caustic_has_vertex(x,a)&&caustic_has_vertex(x,b)&&caustic_has_vertex(x,c))||(caustic_has_vertex(y,a)&&caustic_has_vertex(y,b)&&caustic_has_vertex(y,c)){return i+1u;}
 }return 0u;
}
fn water_chart_uv(p:vec3<f32>,at:u32)->vec2<f32>{
 let d=p-water_vec3(at+4u);let u=water_vec3(at+8u);let v=water_vec3(at+12u);
 return vec2<f32>(dot(d,u)/dot(u,u),dot(d,v)/dot(v,v));
}
fn water_chart_deposit(record:u32,p:vec3<f32>,d:vec3<f32>,throughput:f32){
 let id=water_chart_lookup(record);if id==0u{return;}
 let at=water_chart_base(id-1u);if dot(d,water_vec3(at+16u))>=0.0{return;}
 let uv=water_chart_uv(p,at);if any(uv<vec2<f32>(-0.00001))||any(uv>vec2<f32>(1.00001)){return;}
 let stride=water_data[water_data[3]+1u];let side=water_data[at+2u];let off=(id-1u)*stride*stride;
 let xy=clamp(uv,vec2<f32>(0.0),vec2<f32>(1.0))*f32(side)-vec2<f32>(0.5);
 let lo=vec2<i32>(floor(xy));let f=fract(xy);let power=u32(floor(clamp(throughput,0.0,1.0)*f32(caustic.counts.z)));var remaining=power;
 for(var y=0i;y<2i;y++){for(var x=0i;x<2i;x++){
  let q=lo+vec2<i32>(x,y);if any(q<vec2<i32>(0))||any(q>=vec2<i32>(i32(side))){continue;}
  let weight=select(1.0-f.x,f.x,x==1)*select(1.0-f.y,f.y,y==1);
  let flux=min(remaining,u32(floor(f32(power)*weight)));remaining-=flux;
  if flux>0u{atomicAdd(&caustic_flux[off+u32(q.y)*side+u32(q.x)],flux);}
 }}
}
@compute @workgroup_size(64)
fn caustic_emit(@builtin(global_invocation_id) invocation:vec3<u32>){
 let i=invocation.x+caustic.counts.w;let g=caustic.counts.x;if i>=g*g{return;}
 let uv=(vec2<f32>(f32(i%g),f32(i/g))+vec2<f32>(0.5))/f32(g);
 let direction=caustic.direction_ior.xyz;let eta=caustic.direction_ior.w;
 let origin=caustic.emit_origin.xyz+caustic.emit_u.xyz*uv.x+caustic.emit_v.xyz*uv.y;
 let blocker=caustic_closest_any(origin,direction);let entry=water_closest(origin,direction,blocker.distance);
 if entry.record==0u{return;}
 let p=origin+entry.distance*direction;let e=water_boundary(entry,direction);let inside=caustic_transmit(direction,e,1.,eta);
 if inside.throughput<=0.{return;}
 let refracted_origin=p-e.geo*0.02;let hit=caustic_closest_any(refracted_origin,inside.direction);
 water_chart_deposit(hit.record,refracted_origin+inside.direction*hit.distance,inside.direction,inside.throughput);
}
fn water_chart_irradiance(id:u32,p:vec3<f32>)->vec3<f32>{
 let at=water_chart_base(id-1u);let uv=water_chart_uv(p,at);if any(uv<vec2<f32>(-0.00001))||any(uv>vec2<f32>(1.00001)){return vec3<f32>(0.0);}
 let stride=water_data[water_data[3]+1u];let side=water_data[at+2u];let off=(id-1u)*stride*stride;let xy=clamp(uv,vec2<f32>(0.0),vec2<f32>(1.0))*f32(side)-vec2<f32>(0.5);
 let lo=vec2<i32>(floor(xy));let f=fract(xy);var flux=0.;
 for(var y=0i;y<2i;y++){for(var x=0i;x<2i;x++){
  let q=lo+vec2<i32>(x,y);if any(q<vec2<i32>(0))||any(q>=vec2<i32>(i32(side))){continue;}
  let weight=select(1.0-f.x,f.x,x==1)*select(1.0-f.y,f.y,y==1);
  flux+=weight*f32(atomicLoad(&caustic_flux[off+u32(q.y)*side+u32(q.x)]));
 }}
 let g=caustic.counts.x;let total=f32(g*g*caustic.counts.z);let area=bitcast<f32>(water_data[at+19u])/f32(side*side);
 return caustic.light_area.xyz*(flux/total)*(caustic.light_area.w/area);
}
fn caustic_replaces_direct(base:u32,p:vec3<f32>,index:u32)->bool{
 if index!=caustic.identity.w{return false;}
 let id=water_primary_chart(base);if id==0u{return false;}
 let origin=p+water_vec3(water_chart_base(id-1u)+16u)*0.02;let d=-caustic.direction_ior.xyz;
 let blocker=caustic_closest_any(origin,d);return water_closest(origin,d,blocker.distance).record!=0u;
}
fn caustic_diffuse(base:u32,p:vec3<f32>,color:vec3<f32>,normal:vec3<f32>,view:vec3<f32>,model:vec4<f32>,receiver:u32)->vec3<f32>{
 let id=water_primary_chart(base);
 if id==0u||!receiver_has_light(receiver,caustic.identity.w){return vec3<f32>(0.);}
 if dot(normal,water_vec3(water_chart_base(id-1u)+16u))<=0.0{return vec3<f32>(0.);}
 let e=water_chart_irradiance(id,p);
 if model.y>0.0{
  let f=fresnel(color,model.z,model.w,abs(dot(normal,view)));
  return e*(vec3<f32>(1.0)-f)*(1.0-model.z)*color/3.14159265359;
 }
 return e*color;
}
