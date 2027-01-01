// Single pinhole camera depth approximation. Source pixels are premultiplied
// linear RGBA. No synthetic hidden geometry or blur on the composited 2D stack.
struct Params {
    source_w:u32, source_h:u32, crop_w:u32, crop_h:u32,
    halo:u32, tiles_w:u32, tiles_h:u32, max_radius:u32,
    recip_focus:f32, aperture_projection:f32, origin_y:u32, depth_guide_offset:u32,
}
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var<storage,read> depth:array<vec4<u32>>;
@group(0) @binding(2) var<storage,read_write> tile_radii:array<u32>;
@group(0) @binding(3) var<uniform> p:Params;
@group(0) @binding(4) var output:texture_storage_2d<rgba32float,write>;
var<workgroup> max_r:atomic<u32>;
fn info(q:vec2<u32>)->vec4<f32>{
  return bitcast<vec4<f32>>(depth[p.depth_guide_offset+q.y*p.source_w+q.x]);
}
fn z_for(g:vec4<f32>)->f32 {
  // On mixed foreground/background AA samples, retain the closer known
  // surface. Fully covered smooth depth uses its mean reciprocal distance.
  return select(g.x,g.z,g.z-g.y>max(1e-8,g.z*0.02));
}
fn coc(g:vec4<f32>)->f32{
  if g.w<=0.0{return 0.0;}
  return clamp((z_for(g)-p.recip_focus)*p.aperture_projection,-f32(p.max_radius),f32(p.max_radius));
}
@compute @workgroup_size(16,16,1)
fn classify(@builtin(global_invocation_id) id:vec3<u32>,@builtin(local_invocation_index) index:u32,@builtin(workgroup_id) group:vec3<u32>){
  if index==0u{atomicStore(&max_r,0u);}
  workgroupBarrier();
  if id.x<p.source_w&&id.y<p.source_h{
    let r=abs(coc(info(id.xy)));
    atomicMax(&max_r,u32(ceil(r+0.5)));
  }
  workgroupBarrier();
  if index==0u{tile_radii[group.y*p.tiles_w+group.x]=atomicLoad(&max_r);}
}
fn circle_weight(r:f32,d:f32)->f32{
    let impulse=select(0.0,1.0,d<0.1);
    if r<0.5{return impulse;}
    let disk=clamp(r+0.5-d,0.0,1.0)/max(1.0,3.14159265*r*r);
    return mix(impulse,disk,smoothstep(0.5,1.25,r));
}
fn normalized_premul(value:vec4<f32>)->vec4<f32>{
    if value.a<=0.0 {return vec4<f32>(0.0);}
    return value/max(1.0,value.a);
}
@compute @workgroup_size(8,8,1)
fn gather(@builtin(global_invocation_id) local:vec3<u32>){
    let id=vec3<u32>(local.x,local.y+p.origin_y,local.z);
    if id.x>=p.crop_w||id.y>=p.crop_h{return;}
    let q=id.xy+vec2<u32>(p.halo);
    let q_i=vec2<i32>(q);
    let center=textureLoad(source,q_i,0);
    let cg=info(q);
    let cz=z_for(cg);
    let cc=coc(cg);
    let tile=vec2<i32>(q/16u);
    let tile_range=i32((p.max_radius+15u)/16u+1u);
    var r_max=0u;
    for(var dy=-tile_range;dy<=tile_range;dy+=1){
      for(var dx=-tile_range;dx<=tile_range;dx+=1){
        let t=tile+vec2<i32>(dx,dy);
        if t.x>=0&&t.y>=0&&t.x<i32(p.tiles_w)&&t.y<i32(p.tiles_h){
          r_max=max(r_max,tile_radii[u32(t.y)*p.tiles_w+u32(t.x)]);
        }
      }
    }
    let bound=i32(min(r_max,p.max_radius+1u));
    if bound<=1{textureStore(output,vec2<i32>(id.xy),center);return;}
    var far=vec4<f32>(0.0);
    var near=vec4<f32>(0.0);
    // Coverage reconstruction is limited to the visible complete opaque
    // footprint of the center. It cannot assert hidden/disoccluded content.
    var all_covered=cg.w>=0.9999;
    let coverage_radius=max(abs(cc),0.5)+0.5;
    let tolerance=max(1e-8,cz*0.025);
    for(var y=-bound;y<=bound;y+=1){
      for(var x=-bound;x<=bound;x+=1){
        let a=q_i+vec2<i32>(x,y);
        if a.x<0||a.y<0||a.x>=i32(p.source_w)||a.y>=i32(p.source_h){continue;}
        let dist=length(vec2<f32>(f32(x),f32(y)));
        let gg=info(vec2<u32>(a));
        if dist<=coverage_radius && gg.w<0.9999{all_covered=false;}
        if gg.w<=0.0{continue;}
        let zz=z_for(gg);
        let c=coc(gg);
        let weight=circle_weight(abs(c),dist);
        if weight<=0.0{continue;}
        // Near color must never leak over a still closer focused/near center.
        if c>0.5 && (cg.w<=0.0||zz+tolerance>=cz){
          near+=textureLoad(source,a,0)*weight;
        }else if c<=0.5{
          // In-focus source remains pinhole. Far blurred layers cannot wash
          // nearer center geometry; near layer is overlaid separately below.
          if cg.w>0.0 && cc<=0.5 && cz>zz+tolerance {continue;}
          far+=textureLoad(source,a,0)*weight;
        }
      }
    }
    var base=normalized_premul(far);
    if (cg.w>0.0 && abs(cc)<0.5) {base=center;}
    let front=normalized_premul(near);
    // Composite visible near/far estimates, then normalize only a completely
    // covered observed center footprint. At actual silhouettes, preserve
    // premultiplied fractional alpha rather than force an opaque fill.
    var pixel=front+base*(1.0-front.a);
    if all_covered{
        if pixel.a>1e-6 {pixel=vec4<f32>(pixel.rgb/pixel.a,1.0);}
        else{pixel=center;}
    }
    textureStore(output,vec2<i32>(id.xy),pixel);
}
