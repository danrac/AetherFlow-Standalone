struct Params { width:u32, height:u32, hdr:u32, parameter_count:u32, time_seconds:f32, stage_index:u32, pad0:u32, pad1:u32, values:array<vec4<f32>,64>, };
@group(0) @binding(0) var source_tex:texture_2d<f32>;
@group(0) @binding(1) var output_tex:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
fn p(i:u32)->f32{return params.values[i/4u][i%4u];}
fn mul32(a:u32,b:u32)->vec2<u32>{let a0=a&65535u;let a1=a>>16u;let b0=b&65535u;let b1=b>>16u;let w0=a0*b0;let t=a1*b0+(w0>>16u);let w1=(t&65535u)+(a0*b1);let hi=a1*b1+(t>>16u)+(w1>>16u);let lo=(w1<<16u)|(w0&65535u);return vec2<u32>(lo,hi);}
fn mul64(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{let low=mul32(a.x,b.x);return vec2<u32>(low.x,low.y+a.y*b.x+a.x*b.y);}
fn shr64(a:vec2<u32>,n:u32)->vec2<u32>{if n==0u{return a;}if n<32u{return vec2<u32>((a.x>>n)|(a.y<<(32u-n)),a.y>>n);}if n<64u{return vec2<u32>(a.y>>(n-32u),0u);}return vec2<u32>(0u);}
fn hash_value(x:i32,y:i32,seed:u32)->f32{let xx=vec2<u32>(bitcast<u32>(x),select(0u,0xffffffffu,x<0));let yy=vec2<u32>(bitcast<u32>(y),select(0u,0xffffffffu,y<0));var n=mul64(xx,vec2<u32>(0x7f4a7c15u,0x9e3779b9u))^mul64(yy,vec2<u32>(0x1ce4e5b9u,0xbf58476du))^vec2<u32>(seed,0u);n=mul64(n^shr64(n,30u),vec2<u32>(0x1ce4e5b9u,0xbf58476du));n=mul64(n^shr64(n,27u),vec2<u32>(0x133111ebu,0x94d049bbu));n=n^shr64(n,31u);return f32(n.y)/4294967296.0;}
fn noise2(x:f32,y:f32,seed:u32)->f32{let ix=i32(floor(x));let iy=i32(floor(y));let fx=x-f32(ix);let fy=y-f32(iy);let sx=fx*fx*(3.0-2.0*fx);let sy=fy*fy*(3.0-2.0*fy);let top=hash_value(ix,iy,seed)*(1.0-sx)+hash_value(ix+1,iy,seed)*sx;let bottom=hash_value(ix,iy+1,seed)*(1.0-sx)+hash_value(ix+1,iy+1,seed)*sx;return top*(1.0-sy)+bottom*sy;}
fn load_at(x:i32,y:i32)->vec4<f32>{if x<0||y<0||x>=i32(params.width)||y>=i32(params.height){return vec4<f32>(0.0);}return textureLoad(source_tex,vec2<i32>(x,y),0);}
fn sample_at(x:f32,y:f32)->vec4<f32>{let ix=i32(floor(x));let iy=i32(floor(y));let fx=x-f32(ix);let fy=y-f32(iy);let w00=(1.0-fx)*(1.0-fy);let w10=fx*(1.0-fy);let w01=(1.0-fx)*fy;let w11=fx*fy;var out=vec4<f32>(0.0);out+=load_at(ix,iy)*w00;out+=load_at(ix+1,iy)*w10;out+=load_at(ix,iy+1)*w01;out+=load_at(ix+1,iy+1)*w11;return out;}
fn fractal(x:f32,y:f32,seed:u32)->f32{return (noise2(x,y,seed)+noise2(x*2.0,y*2.0,seed+1u)*0.5+noise2(x*4.0,y*4.0,seed+2u)*0.25+noise2(x*8.0,y*8.0,seed+3u)*0.125)/1.875;}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){if gid.x>=params.width||gid.y>=params.height{return;}let amount=clamp(p(0u),0.0,200.0);let scale=max(p(1u),2.0);let phase=params.time_seconds*p(2u);let seed=u32(max(p(3u),0.0));let x=f32(gid.x)/scale;let y=f32(gid.y)/scale;var dx=0.0;var dy=0.0;
dx=fractal(x+phase,y,seed)*2.0-1.0;dy=fractal(x,y+phase,seed+31u)*2.0-1.0;let color=sample_at(f32(gid.x)+dx*amount,f32(gid.y)+dy*amount);textureStore(output_tex,vec2<i32>(gid.xy),color);}
