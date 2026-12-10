struct Params { width:u32, height:u32, hdr:u32, parameter_count:u32, time_seconds:f32, stage_index:u32, pad0:u32, pad1:u32, values:array<vec4<f32>,64>, };
@group(0) @binding(0) var source_tex:texture_2d<f32>;
@group(0) @binding(1) var output_tex:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
@group(0) @binding(3) var original_tex:texture_2d<f32>;
fn p(i:u32)->f32{return params.values[i/4u][i%4u];}
fn clamp01(x:f32)->f32{return clamp(x,0.0,1.0);}
fn smooth01(x:f32)->f32{let t=clamp01(x);return t*t*(3.0-2.0*t);}
fn load_matte(x:i32,y:i32)->vec4<f32>{return textureLoad(source_tex,vec2<i32>(clamp(x,0,i32(params.width)-1),clamp(y,0,i32(params.height)-1)),0);}
fn encode(v:f32)->f32{let x=max(v,0.0);if x<=0.0031308{return x*12.92;}return 1.055*pow(x,1.0/2.4)-0.055;}
fn raw_matte(c:vec4<f32>)->f32{if c.a<=1e-8{return 0.0;}let rgb=max(c.rgb/c.a,vec3<f32>(0.0));let encoded=vec3<f32>(encode(rgb.r),encode(rgb.g),encode(rgb.b));let total=encoded.r+encoded.g+encoded.b;if total<1e-5{return 1.0;}let chroma=encoded/max(total,1e-6);let screen=vec3<f32>(p(1u),p(2u),p(3u));let key=screen/max(screen.r+screen.g+screen.b,1e-6);let distance=length(chroma-key);let width=max(p(5u),1e-4);return smooth01((distance-p(4u))/width);}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){if gid.x>=params.width||gid.y>=params.height{return;}let pos=vec2<i32>(gid.xy);
let grow=i32(floor(p(9u)+0.5));let feather=max(0,i32(floor(p(10u)+0.5)));
if params.stage_index==0u{let m=raw_matte(textureLoad(source_tex,pos,0));textureStore(output_tex,pos,vec4<f32>(m,m,m,1.0));return;}
if params.stage_index==1u{let m=textureLoad(source_tex,pos,0).r;let v=pow(clamp((m-min(p(6u),p(7u)))/max(abs(p(7u)-p(6u)),1e-4),0.0,1.0),1.0/p(8u));textureStore(output_tex,pos,vec4<f32>(v,textureLoad(source_tex,pos,0).g,v,1.0));return;}
if params.stage_index==2u||params.stage_index==3u{if grow==0{textureStore(output_tex,pos,load_matte(pos.x,pos.y));return;}let radius=abs(grow);var v=select(1.0,0.0,grow>0);for(var d=-radius;d<=radius;d=d+1){let q=select(load_matte(pos.x+d,pos.y),load_matte(pos.x,pos.y+d),params.stage_index==3u).r;v=select(min(v,q),max(v,q),grow>0);}let old=load_matte(pos.x,pos.y);textureStore(output_tex,pos,vec4<f32>(v,old.g,v,1.0));return;}
if params.stage_index==4u||params.stage_index==5u{if feather==0{textureStore(output_tex,pos,load_matte(pos.x,pos.y));return;}var v=0.0;for(var d=-feather;d<=feather;d=d+1){v+=select(load_matte(pos.x+d,pos.y),load_matte(pos.x,pos.y+d),params.stage_index==5u).r;}v/=f32(2*feather+1);let old=load_matte(pos.x,pos.y);textureStore(output_tex,pos,vec4<f32>(v,old.g,v,1.0));return;}
let c=textureLoad(original_tex,pos,0);let matte=textureLoad(source_tex,pos,0).r;let raw=textureLoad(source_tex,pos,0).g;var rgb=vec3<f32>(0.0);if c.a>1e-8{rgb=c.rgb/c.a;let axis=select(1u,2u,p(3u)>p(2u));let other0=rgb[(axis+1u)%3u];let other1=rgb[(axis+2u)%3u];let spill_target=(other0+other1)*0.5*(1.0-p(12u))+max(other0,other1)*p(12u);rgb[axis]-=max(rgb[axis]-spill_target,0.0)*p(11u)*(1.0-raw);}let alpha=c.a*matte;let keyed=vec4<f32>(rgb*alpha,alpha);textureStore(output_tex,pos,mix(c,keyed,clamp(p(0u),0.0,1.0)));}
