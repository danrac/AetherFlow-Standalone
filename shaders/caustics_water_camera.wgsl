// True native air-to-water camera-side interface. Only the diagnostic
// multi-chart shader invokes these functions. The corresponding host has
// certified actual Native Water Surface and overhead camera, one opaque cube
// and floor, no nested transmissive media.
fn water_secondary_replaces_direct(hit:u32,point:vec3<f32>,light:u32)->bool{
 if light!=caustic.identity.w{return false;}
 let id=water_chart_lookup(hit);if id==0u{return false;}
 let normal=water_vec3(water_chart_base(id-1u)+16u);
 let origin=point+normal*0.02;let d=-caustic.direction_ior.xyz;let blocker=caustic_closest_any(origin,d);
 return water_closest(origin,d,blocker.distance).record!=0u;
}
fn water_secondary_diffuse(hit:u32,p:vec3<f32>,color:vec3<f32>,normal:vec3<f32>,view:vec3<f32>,params:vec4<f32>,pbr:bool,receiver:u32)->vec3<f32>{
 let id=water_chart_lookup(hit);if id==0u||!receiver_has_light(receiver,caustic.identity.w){return vec3<f32>(0.0);}
 if dot(normal,water_vec3(water_chart_base(id-1u)+16u))<=0.0{return vec3<f32>(0.0);}
 let e=water_chart_irradiance(id,p);
 if pbr{let f=fresnel(color,params.y,params.z,abs(dot(normal,view)));return e*(vec3<f32>(1.0)-f)*(1.0-params.y)*color/3.14159265359;}
 return e*color;
}
fn water_camera_radiance(base:u32,p:vec3<f32>,view:vec3<f32>)->vec4<f32>{
 // Verify the actual projected triangle point intersects the very same
 // CPU-certified photon BVH, not an unrelated translucent surface.
 let incident=-view;let start=p+view*0.08;let entry=water_closest(start,incident,0.16);
 if entry.record==0u{return vec4<f32>(0.0);}
 let point=start+incident*entry.distance;let boundary=water_boundary(entry,incident);
 let optical=caustic_transmit(incident,boundary,1.0,caustic.direction_ior.w);
 if optical.throughput<=0.0{return vec4<f32>(0.0);}
 // Real refracted ray into stock native BVH, shaded at actual hit world
 // point including its own chart irradiance. Clear water has no artificial
 // opacity/color; Fresnel reflection follows actual reflected ray.
 let medium_origin=point-boundary.geo*0.02;
 let transmitted=scene_ray_radiance_origin(base,medium_origin,optical.direction);
 let reflected_dir=unit(reflect(incident,boundary.shade_normal));
 var reflected=vec4<f32>(0.0);
 if dot(reflected_dir,boundary.geo)>0.0{reflected=scene_ray_radiance_origin(base,point+boundary.geo*0.02,reflected_dir);}
 return vec4<f32>(transmitted.rgb*optical.throughput+reflected.rgb*(1.0-optical.throughput),1.0);
}

// Actual stock raster entry has already established the native water hit
// and perspective-correct interpolated normal. Host certified actual
// world triangle and normals before enabling this variant.
fn water_camera_raster_radiance(base:u32,point:vec3<f32>,view:vec3<f32>,geo:vec3<f32>,shade:vec3<f32>)->vec4<f32>{
 let incident=-view;
 var n=select(shade,-shade,dot(shade,incident)>0.0);
 if dot(n,geo)<=0.0{n=geo;}
 let boundary=CausticBoundary(geo,n);
 let optical=caustic_transmit(incident,boundary,1.0,caustic.direction_ior.w);
 if optical.throughput<=0.0{return vec4<f32>(0.0);}
 let transmitted=scene_ray_radiance_origin(base,point-geo*0.02,optical.direction);
 let reflected_dir=unit(reflect(incident,n));var reflected=vec4<f32>(0.0);
 if dot(reflected_dir,geo)>0.0{reflected=scene_ray_radiance_origin(base,point+geo*0.02,reflected_dir);}
 return vec4<f32>(transmitted.rgb*optical.throughput+reflected.rgb*(1.0-optical.throughput),1.0);
}
