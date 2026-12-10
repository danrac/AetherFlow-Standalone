struct Params { width:u32, height:u32, hdr:u32, parameter_count:u32, time_seconds:f32, stage_index:u32, pad0:u32, pad1:u32, values:array<vec4<f32>,64>, };
@group(0) @binding(0) var source_tex:texture_2d<f32>;
@group(0) @binding(1) var output_tex:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
fn p(i:u32)->f32{return params.values[i/4u][i%4u];}
fn load_at(x:i32,y:i32)->vec4<f32>{if x<0||y<0||x>=i32(params.width)||y>=i32(params.height){return vec4<f32>(0.0);}return textureLoad(source_tex,vec2<i32>(x,y),0);}
fn sample_at(x:f32,y:f32)->vec4<f32>{let ix=i32(floor(x));let iy=i32(floor(y));let fx=x-f32(ix);let fy=y-f32(iy);let w00=(1.0-fx)*(1.0-fy);let w10=fx*(1.0-fy);let w01=(1.0-fx)*fy;let w11=fx*fy;return load_at(ix,iy)*w00+load_at(ix+1,iy)*w10+load_at(ix,iy+1)*w01+load_at(ix+1,iy+1)*w11;}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){if gid.x>=params.width||gid.y>=params.height{return;}let amount=clamp(p(0u),0.0,200.0);let scale=max(p(1u),2.0);let speed=p(2u);let phase=params.time_seconds*speed;let dy=f32(gid.y);let dx=sin((dy/scale)*6.283185307179586+phase)*amount;let value=sample_at(f32(gid.x)+dx,dy);textureStore(output_tex,vec2<i32>(gid.xy),value);}
