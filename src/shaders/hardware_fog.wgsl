// Analytic fog review with an optional coherent native reciprocal depth
// guide from the same camera/raster. No volume simulation or light rays.
@group(0) @binding(0) var<storage,read> p:array<vec4f>;
@group(0) @binding(1) var image:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<storage,read> guide:array<vec4f>;
fn rot(v:vec2f,a:f32)->vec2f{return vec2f(v.x*cos(a)-v.y*sin(a),v.y*cos(a)+v.x*sin(a));}
fn local(v:vec3f)->vec3f{
 let a=vec3f(rot(v.xy,-radians(p[5].x)),v.z);
 let b=rot(a.zx,-radians(p[4].z));
 return vec3f(b.y,rot(vec2f(a.y,b.x),-radians(p[4].w)))/vec3f(p[4].x,1.,p[4].y);
}
fn world(v:vec3f)->vec3f{
 let x=rot(v.yz,-p[2].x);
 let y=rot(vec2f(x.y,v.x),-p[2].y);
 return vec3f(rot(vec2f(y.y,x.x),-p[2].z),y.x);
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) gid:vec3u){
 let dims=textureDimensions(image);if any(gid.xy>=dims){return;}
 let px=vec2i(gid.xy);
 if p[5].y<=0. || p[5].z<=0. {textureStore(image,px,vec4f(0.));return;}
 var g=vec4f(0.);
 if p[7].x>0.5 {
  g=guide[gid.y*dims.x+gid.x];
  // Unknown solid depth: preserve native color at partial coverage.
  if g.w<0.{textureStore(image,px,vec4f(0.));return;}
 }
 let screen=((vec2f(gid.xy)+0.5)/vec2f(dims)-0.5)*p[0].xy-p[0].zw;
 let camera_ray=vec3f(screen,-p[1].w);
 let view=normalize(world(camera_ray));
 let ray=local(view);
 let origin=local(p[1].xyz-p[3].xyz)/p[3].w+0.5;
 let parallel=abs(ray)<vec3f(0.000001);
 if any(parallel & ((origin<vec3f(0.)) | (origin>vec3f(1.)))){textureStore(image,px,vec4f(0.));return;}
 let inv=1./select(ray,vec3f(0.000001),parallel);
 let a=-origin*inv;let b=(1.-origin)*inv;
 let lo=select(min(a,b),vec3f(-1e20),parallel);
 let hi=select(max(a,b),vec3f(1e20),parallel);
 let start=max(0.,max(lo.x,max(lo.y,lo.z)));
 let end=min(hi.x,min(hi.y,hi.z));
 let extent=max(0.,end-start);
 var alpha=min(0.35,1.-exp(-p[5].y*p[5].z*extent));
 if p[7].x>0.5 {
  // Native guide = mean/min/max reciprocal camera-forward depth and
  // actual geometry sample coverage. Use nearest covered sample, not
  // mean of foreground/background; convert forward depth to ray length
  // and then to local box-span units. Empty coverage remains unclipped.
  if g.w>0. && g.z>0. {
   let cosine=p[1].w/length(camera_ray);
   let hit=1./(g.z*max(cosine,0.000001)*p[3].w);
   let clipped=max(0.,min(end,hit)-start);
   let clipped_alpha=min(0.35,1.-exp(-p[5].y*p[5].z*clipped));
   alpha=mix(alpha,clipped_alpha,clamp(g.w,0.,1.));
  }
 }
 alpha*=clamp(p[2].w,0.,1.);
 var color=max(p[6].rgb,vec3f(0.));
 if p[6].w<0.5{color=min(color,vec3f(1.));}
 var output=vec4f(color*alpha,alpha);
 if p[5].w!=32.{
  let levels=select(65535.,255.,p[5].w==8.);
  let qa=floor(alpha*levels+0.5)/levels;
  output=vec4f(floor(clamp(color,vec3f(0.),vec3f(1.))*levels+0.5)/levels*qa,qa);
 }
 textureStore(image,px,output);
}
