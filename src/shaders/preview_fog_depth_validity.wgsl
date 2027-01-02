// Both inputs are from the same native raster, before compositing or output
// precision rounding. The native guide counts any nonzero alpha as coverage,
// so require the actual raw premultiplied alpha and complete sample coverage.
struct Params { width:u32, height:u32, guide_offset:u32, pad:u32 }
@group(0) @binding(0) var<storage,read> color:array<vec4f>;
@group(0) @binding(1) var<storage,read> native_depth:array<vec4f>;
@group(0) @binding(2) var<uniform> params:Params;
@group(0) @binding(3) var<storage,read_write> owned_depth:array<vec4f>;
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) gid:vec3u){
 if gid.x>=params.width||gid.y>=params.height{return;}
 let i=gid.y*params.width+gid.x;
 let a=color[i].a;
 let g=native_depth[i+params.guide_offset];
 // Only proven empty and proven fully opaque samples admit a valid domain.
 // Partial texture alpha, antialiased edges, or inconsistent guide/alpha
 // have unknown solid depth. A negative coverage prohibits fog on that pixel.
 var result=vec4f(0.,0.,0.,-1.);
 if a==0.&&g.w==0.{result=vec4f(0.);}
 else if a==1.&&g.w==1.&&g.y>0.&&g.z>=g.y&&g.z<=1e20{result=g;}
 owned_depth[i]=result;
}
