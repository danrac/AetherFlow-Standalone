struct Params { width:u32, height:u32, hdr:u32, parameter_count:u32, time_seconds:f32, stage_index:u32, pad0:u32, pad1:u32, values:array<vec4<u32>,64>, };
@group(0) @binding(0) var source_tex:texture_2d<f32>;
@group(0) @binding(1) var output_tex:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
fn p(i:u32)->f32{return bitcast<f32>(params.values[i/4u][i%4u]);}

fn qword(i:u32)->u32{return params.values[i/4u][i%4u];}
fn q_mode_enabled()->bool{return p(30u)==2.0;}
fn qadd(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{let lo=a.x+b.x;let carry=select(0u,1u,lo<a.x);return vec2<u32>(lo,a.y+b.y+carry);}
fn qmul_i32(a:vec2<u32>,b:i32)->vec2<u32>{let bb=bitcast<u32>(b);let low=mul32(a.x,bb);let correction=select(0u,a.x,b<0);return vec2<u32>(low.x,low.y+a.y*bb-correction);}
fn qshift1(a:vec2<u32>)->vec2<u32>{return vec2<u32>((a.x>>1u)|(a.y<<31u),bitcast<u32>(bitcast<i32>(a.y)>>1));}
fn qcoeff(base:u32)->vec2<u32>{return vec2<u32>(qword(base),qword(base+1u));}
fn qfloor(a:vec2<u32>)->i32{return bitcast<i32>(a.y)>>2;}
fn qfraction(a:vec2<u32>)->f32{return f32(a.y&3u)*0.25+f32(a.x)*5.820766091346741e-11;}
struct QCoord { ix:i32, fx:f32, iy:i32, fy:f32 };
fn qcoord(gid:vec3<u32>,octave:u32)->QCoord{
 if !q_mode_enabled(){return QCoord(0,0.0,0,0.0);}let base=31u+octave*12u;let dx2=i32(gid.x)*2-i32(params.width);let dy2=i32(gid.y)*2-i32(params.height);
 let xs=qcoeff(base);let xy=qcoeff(base+2u);let xi=qcoeff(base+4u);
 let ys=qcoeff(base+6u);let yy=qcoeff(base+8u);let yi=qcoeff(base+10u);
 let x=qadd(qshift1(qadd(qmul_i32(xs,dx2),qmul_i32(xy,dy2))),xi);
 let y=qadd(qshift1(qadd(qmul_i32(ys,dx2),qmul_i32(yy,dy2))),yi);
 return QCoord(qfloor(x),qfraction(x),qfloor(y),qfraction(y));
}

fn mul32(a:u32,b:u32)->vec2<u32>{let a0=a&65535u;let a1=a>>16u;let b0=b&65535u;let b1=b>>16u;let w0=a0*b0;let t=a1*b0+(w0>>16u);let w1=(t&65535u)+(a0*b1);let hi=a1*b1+(t>>16u)+(w1>>16u);let lo=(w1<<16u)|(w0&65535u);return vec2<u32>(lo,hi);}
fn mul64(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{let low=mul32(a.x,b.x);return vec2<u32>(low.x,low.y+a.y*b.x+a.x*b.y);}
fn shr64(a:vec2<u32>,n:u32)->vec2<u32>{if n==0u{return a;}if n<32u{return vec2<u32>((a.x>>n)|(a.y<<(32u-n)),a.y>>n);}if n<64u{return vec2<u32>(a.y>>(n-32u),0u);}return vec2<u32>(0u);}
fn hash_value(x:i32,y:i32,seed:u32)->f32{let xx=vec2<u32>(bitcast<u32>(x),select(0u,0xffffffffu,x<0));let yy=vec2<u32>(bitcast<u32>(y),select(0u,0xffffffffu,y<0));var n=mul64(xx,vec2<u32>(0x7f4a7c15u,0x9e3779b9u))^mul64(yy,vec2<u32>(0x1ce4e5b9u,0xbf58476du))^vec2<u32>(seed,0u);n=mul64(n^shr64(n,30u),vec2<u32>(0x1ce4e5b9u,0xbf58476du));n=mul64(n^shr64(n,27u),vec2<u32>(0x133111ebu,0x94d049bbu));n=n^shr64(n,31u);return f32(n.y)/4294967296.0;}
fn noise2_parts(ix:i32,fx:f32,iy:i32,fy:f32,seed:u32)->f32{let sx=fx*fx*(3.0-2.0*fx);let sy=fy*fy*(3.0-2.0*fy);let top=hash_value(ix,iy,seed)*(1.0-sx)+hash_value(ix+1,iy,seed)*sx;let bottom=hash_value(ix,iy+1,seed)*(1.0-sx)+hash_value(ix+1,iy+1,seed)*sx;return top*(1.0-sy)+bottom*sy;}
fn noise2(x:f32,y:f32,seed:u32)->f32{let ix=i32(floor(x));let iy=i32(floor(y));return noise2_parts(ix,x-f32(ix),iy,y-f32(iy),seed);}
fn positive_scale(value:f32)->f32{let bits=bitcast<u32>(value);let finite=(bits&0x7f800000u)!=0x7f800000u;let positive=(bits&0x80000000u)==0u;return select(1e-6,value,finite&&positive&&value>0.0);}
fn bounded(value:f32,alpha:f32)->f32{if params.hdr!=0u{return value;}return clamp(value,0.0,alpha);}
@group(0) @binding(3) var immutable_effect_start:texture_2d<f32>;
@group(0) @binding(4) var terminal_backdrop:texture_2d<f32>;
fn terminal_blend(src:vec4<f32>,dst:vec4<f32>)->vec4<f32>{
 let a=src.a;let b=dst.a;
 if params.pad0==0u{return src+dst*(1.0-a);}
 var out=vec4<f32>(0.0,0.0,0.0,a+b*(1.0-a));
 for(var channel=0u;channel<3u;channel=channel+1u){
  let s=select(0.0,src[channel]/a,a>0.0);let d=select(0.0,dst[channel]/b,b>0.0);
  var mixed=s;
  switch params.pad0 {case 1u:{mixed=s*d;} case 2u:{mixed=s+d-s*d;} default:{}}
  out[channel]=src[channel]*(1.0-b)+dst[channel]*(1.0-a)+a*b*mixed;
 }
 return out;
}

// Retain the RGBA32Float inter-stage store/load boundary in group-local memory.
// All 64 lanes, including padded edge lanes, initialize an entry and reach the
// barrier before any lane may return or run Hue.
var<workgroup> turbulence_intermediate: array<vec4<f32>, 64>;
var<workgroup> hue_intermediate: array<vec4<f32>, 64>;

@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>, @builtin(local_invocation_index) local_index:u32){
 let in_bounds = gid.x < params.width && gid.y < params.height;
 var turbulence_pixel = vec4<f32>(0.0);
 if in_bounds {
  let pos=vec2<i32>(gid.xy);
  let src=textureLoad(source_tex,pos,0);
  let amount=clamp(p(0u),0.0,1.0);
  if src.a==0.0 {
   let zero_sign=(bitcast<u32>(src.a)^bitcast<u32>(amount))&0x80000000u;
   let zero_term=bitcast<f32>(zero_sign);
   let rgb=src.rgb*(1.0-amount)+vec3<f32>(zero_term);
   turbulence_pixel=vec4<f32>(rgb,src.a);
  } else {
  let scale=positive_scale(p(1u));let ox=p(2u);let oy=p(3u);let rot=p(4u)*0.017453292519943295;let speed=p(5u);let phase=p(6u);let seed=u32(max(0.0,p(7u)));let octaves=u32(clamp(floor(p(8u)+0.5),1.0,8.0));let lac=clamp(p(9u),1.0,4.0);let persistence=clamp(p(10u),0.0,1.0);let co=cos(rot);let si=sin(rot);let dx=f32(gid.x)-f32(params.width)*0.5;let dy=f32(gid.y)-f32(params.height)*0.5;var total=0.0;var norm=0.0;var amp=1.0;for(var i=0u;i<octaves;i=i+1u){let q=qcoord(gid,i);total+=noise2_parts(q.ix,q.fx,q.iy,q.fy,seed+i)*amp;norm+=amp;amp*=persistence;}let v=total/max(norm,1e-20);let gen=vec3<f32>(v);let rgb=src.rgb*(1.0-amount)+gen*src.a*amount;
  turbulence_pixel=vec4<f32>(rgb,src.a);
  }
 }
 turbulence_intermediate[local_index] = turbulence_pixel;
 workgroupBarrier();
 let inter=turbulence_intermediate[local_index];
 let alpha=inter.a;
 let hue_amount=p(11u)*0.017453292519943295;
 let sine=sin(hue_amount);let cosine=cos(hue_amount);let unit=0.5773502691896258;
 let dot=(inter.r+inter.g+inter.b)*unit;
 let hue_rgb=vec3<f32>(
  bounded(inter.r*cosine+(inter.b*unit-inter.g*unit)*sine+unit*dot*(1.0-cosine),alpha),
  bounded(inter.g*cosine+(inter.r*unit-inter.b*unit)*sine+unit*dot*(1.0-cosine),alpha),
  bounded(inter.b*cosine+(inter.g*unit-inter.r*unit)*sine+unit*dot*(1.0-cosine),alpha));
 let hue_result=vec4<f32>(hue_rgb,alpha);
 hue_intermediate[local_index]=hue_result;
 workgroupBarrier();
 if !in_bounds { return; }
 let pos=vec2<i32>(gid.xy);
 let stored_hue=hue_intermediate[local_index];
 textureStore(output_tex,pos,terminal_blend(stored_hue,textureLoad(terminal_backdrop,pos,0)));
}
