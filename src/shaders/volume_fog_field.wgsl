// Deterministic three-dimensional scalar noise in actual density texture.
// Fog is analytic per frame, not an accumulated smoke simulation.
fn fog_hash(v:vec3i,seed:u32)->f32{
 var n=bitcast<u32>(v.x)*73856093u^bitcast<u32>(v.y)*19349663u^bitcast<u32>(v.z)*83492791u^seed*2654435761u;
 n=(n^(n>>16u))*2246822519u;n=(n^(n>>13u))*3266489917u;n=n^(n>>16u);
 return f32(n&16777215u)/16777215.;
}
fn fog_noise(v:vec3f,seed:u32)->f32{
 let b=vec3i(floor(v));let f=fract(v);let t=f*f*(3.-2.*f);
 let a=mix(fog_hash(b,seed),fog_hash(b+vec3i(1,0,0),seed),t.x);
 let c=mix(fog_hash(b+vec3i(0,1,0),seed),fog_hash(b+vec3i(1,1,0),seed),t.x);
 let d=mix(fog_hash(b+vec3i(0,0,1),seed),fog_hash(b+vec3i(1,0,1),seed),t.x);
 let e=mix(fog_hash(b+vec3i(0,1,1),seed),fog_hash(b+vec3i(1,1,1),seed),t.x);
 return mix(mix(a,c,t.y),mix(d,e,t.y),t.z);
}
@compute @workgroup_size(4,4,4)
fn advect(@builtin(global_invocation_id) gid:vec3u){
 let dims=textureDimensions(field); // same native grid size
 let x=(vec3f(gid)+0.5)/vec3f(dims);
 let time=simulation_time*p[6].x;
 let scale=max(0.06,p[7].y);
 let q=(x+vec3f(-p[1].w*time,p[0].y*time*0.02,0.))/scale;
 let seed=u32(p[0].x);
 let a=fog_noise(q,seed);let b=fog_noise(q*2.01,seed+1u);let c=fog_noise(q*4.03,seed+2u);
 let detail=clamp(p[7].z*0.5,0.,1.);
 let f=mix(a,0.57*a+0.29*b+0.14*c,detail);
 let broken=mix(1.,smoothstep(0.12,0.85,f),clamp(p[0].z*0.25,0.,1.));
 let boundary=min(x,1.-x);let edge=smoothstep(0.,max(0.02,p[1].z*0.5),min(boundary.x,min(boundary.y,boundary.z)));
 let density=clamp(p[1].y*broken*edge,0.,3.);
 textureStore(next_field,gid,vec4f(0.,0.,0.,density));
}
