struct Params { width:u32, height:u32, hdr:u32, parameter_count:u32, time_seconds:f32, stage_index:u32, pad0:u32, pad1:u32, values:array<vec4<f32>,64>, };
@group(0) @binding(0) var source_tex:texture_2d<f32>;
@group(0) @binding(1) var output_tex:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
fn p(i:u32)->f32{return params.values[i/4u][i%4u];}
fn mul32(a:u32,b:u32)->vec2<u32>{let a0=a&65535u;let a1=a>>16u;let b0=b&65535u;let b1=b>>16u;let w0=a0*b0;let t=a1*b0+(w0>>16u);let w1=(t&65535u)+(a0*b1);let hi=a1*b1+(t>>16u)+(w1>>16u);let lo=(w1<<16u)|(w0&65535u);return vec2<u32>(lo,hi);}
fn mul64(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{let low=mul32(a.x,b.x);return vec2<u32>(low.x,low.y+a.y*b.x+a.x*b.y);}
fn shr64(a:vec2<u32>,n:u32)->vec2<u32>{if n==0u{return a;}if n<32u{return vec2<u32>((a.x>>n)|(a.y<<(32u-n)),a.y>>n);}if n<64u{return vec2<u32>(a.y>>(n-32u),0u);}return vec2<u32>(0u);}
fn hash_value(x:i32,y:i32,seed:u32)->f32{let xx=vec2<u32>(bitcast<u32>(x),select(0u,0xffffffffu,x<0));let yy=vec2<u32>(bitcast<u32>(y),select(0u,0xffffffffu,y<0));var n=mul64(xx,vec2<u32>(0x7f4a7c15u,0x9e3779b9u))^mul64(yy,vec2<u32>(0x1ce4e5b9u,0xbf58476du))^vec2<u32>(seed,0u);n=mul64(n^shr64(n,30u),vec2<u32>(0x1ce4e5b9u,0xbf58476du));n=mul64(n^shr64(n,27u),vec2<u32>(0x133111ebu,0x94d049bbu));n=n^shr64(n,31u);return f32(n.y)/4294967296.0;}
fn voronoi(x:f32,y:f32,seed:u32,jitter:f32)->f32{let ix=i32(floor(x));let iy=i32(floor(y));var best=1e30;for(var dy=-1;dy<=1;dy=dy+1){for(var dx=-1;dx<=1;dx=dx+1){let cx=ix+dx;let cy=iy+dy;let hx=hash_value(cx,cy,seed);let hy=hash_value(cx,cy,seed+19u);let fx=select(0.5+(hx-0.5)*jitter,hx,jitter==1.0);let fy=select(0.5+(hy-0.5)*jitter,hy,jitter==1.0);let dd=vec2<f32>(x-(f32(cx)+fx),y-(f32(cy)+fy));best=min(best,sqrt(dot(dd,dd)));}}return min(best,1.0);}
// Distances to the actual bisector of the nearest and competing sites.
// An extra two-cell neighborhood safely contains the nearest jittered site.
fn site(cx:i32,cy:i32,seed:u32,jitter:f32)->vec2<f32>{let hx=hash_value(cx,cy,seed);let hy=hash_value(cx,cy,seed+19u);return vec2<f32>(f32(cx)+0.5+(hx-0.5)*jitter,f32(cy)+0.5+(hy-0.5)*jitter);}
fn value_noise(q:vec2<f32>,seed:u32)->f32{let k=vec2<i32>(floor(q));let a=fract(q);let w=a*a*(3.0-2.0*a);let v0=mix(hash_value(k.x,k.y,seed),hash_value(k.x+1,k.y,seed),w.x);let v1=mix(hash_value(k.x,k.y+1,seed),hash_value(k.x+1,k.y+1,seed),w.x);return mix(v0,v1,w.y);}
fn edge_distance(point:vec2<f32>,seed:u32,jitter:f32)->f32{let ix=i32(floor(point.x));let iy=i32(floor(point.y));var nearest=vec2<f32>(0.0);var best=1e30;for(var dy=-2;dy<=2;dy=dy+1){for(var dx=-2;dx<=2;dx=dx+1){let v=site(ix+dx,iy+dy,seed,jitter)-point;let d=dot(v,v);if d<best{best=d;nearest=v;}}}var edge=1e30;for(var dy=-2;dy<=2;dy=dy+1){for(var dx=-2;dx<=2;dx=dx+1){let other=site(ix+dx,iy+dy,seed,jitter)-point;let far=other-nearest;let length_sq=dot(far,far);if length_sq>1e-12{let d=max(0.0,(dot(other,other)-best)/(2.0*sqrt(length_sq)));edge=min(edge,d);}}}return edge;}
// Opt-in deterministic height per true warped nearest-site cell.
// Use site-distance difference against a common nearest distance rather than
// a chosen second-best ID. This keeps interpolation continuous at ties and
// triple junctions. Far from the boundary only one plateau contributes.
fn cell_value(x:i32,y:i32,seed:u32,levels:u32)->f32 {
  let h=hash_value(x,y,seed+19937u);
  if levels<=1u{return clamp(h,0.0,1.0);}
  return min(floor(h*f32(levels)),f32(levels-1u))/f32(levels-1u);
}
fn cell_fill(point:vec2<f32>,seed:u32,jitter:f32,band:f32,levels:u32)->f32 {
  let ix=i32(floor(point.x)); let iy=i32(floor(point.y));
  var best=1e30;
  // Same 5x5 nearest-site search and site calculation as edge_distance.
  for(var dy=-2;dy<=2;dy+=1){for(var dx=-2;dx<=2;dx+=1){
    let v=site(ix+dx,iy+dy,seed,jitter)-point;
    best=min(best,dot(v,v));
  }}
  let nearest=sqrt(best);var total=0.0;var weights=0.0;
  // With jitter <=1 an own-cell site is <=sqrt(2) away. Band <=0.2
  // ensures every contributing site is in this same complete search.
  let width=clamp(band,1e-7,0.2);
  for(var dy=-2;dy<=2;dy+=1){for(var dx=-2;dx<=2;dx+=1){
    let cx=ix+dx;let cy=iy+dy;let v=site(cx,cy,seed,jitter)-point;
    let delta=max(sqrt(dot(v,v))-nearest,0.0);
    let weight=1.0-smoothstep(0.0,width,delta);
    if weight>0.0 {total+=weight*cell_value(cx,cy,seed,levels);weights+=weight;}
  }}
  return clamp(total/max(weights,1e-6),0.0,1.0);
}
fn positive_scale(value:f32)->f32{let bits=bitcast<u32>(value);let finite=(bits&0x7f800000u)!=0x7f800000u;let positive=(bits&0x80000000u)==0u;return select(1e-6,value,finite&&positive&&value>0.0);}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){if gid.x>=params.width||gid.y>=params.height{return;}let pos=vec2<i32>(gid.xy);let src=textureLoad(source_tex,pos,0);let amount=clamp(p(0u),0.0,1.0);let scale=positive_scale(p(1u));let ox=p(2u);let oy=p(3u);let angle=p(4u)*0.017453292519943295;let speed=p(5u);let phase=p(6u);let jitter=clamp(p(7u),0.0,1.0);let seed=u32(max(p(8u),0.0));let co=cos(angle);let si=sin(angle);let dx=f32(gid.x)-f32(params.width)*0.5;let dy=f32(gid.y)-f32(params.height)*0.5;let nx=(dx*co-dy*si+f32(params.width)*0.5+ox)/scale+params.time_seconds*speed+phase;let ny=(dx*si+dy*co+f32(params.height)*0.5+oy)/scale;var v=0.0;if p(9u)<0.5{v=voronoi(nx,ny,seed,jitter);}else{let warp=clamp(p(12u),0.0,80.0)/scale;let point=vec2<f32>(nx,ny);var warped=point+warp*vec2<f32>(value_noise(point*2.7,seed+231u)-0.5,value_noise(point*2.7,seed+577u)-0.5);let jagged=clamp(p(15u),0.0,6.0)/scale;if jagged>0.0{warped+=jagged*vec2<f32>(value_noise(point*7.3,seed+931u)-0.5,value_noise(point*7.3,seed+1297u)-0.5);}if p(9u)<1.5{let dist=edge_distance(warped,seed,jitter)*scale;let w=min(positive_scale(p(10u)),40.0);let feather=min(positive_scale(p(11u)),40.0);v=smoothstep(w,w+feather,dist);}else{let bevel=min(positive_scale(p(13u)),40.0)/scale;let levels=u32(clamp(p(14u),1.0,16.0));v=cell_fill(warped,seed,jitter,bevel,levels);}}let generated=vec3<f32>(v);textureStore(output_tex,pos,vec4<f32>(src.rgb*(1.0-amount)+generated*src.a*amount,src.a));}
