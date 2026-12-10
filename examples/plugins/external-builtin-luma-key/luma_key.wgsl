struct Params { width:u32, height:u32, hdr:u32, parameter_count:u32, time_seconds:f32, stage_index:u32, pad0:u32, pad1:u32, values:array<vec4<f32>,64>, };
@group(0) @binding(0) var source_tex:texture_2d<f32>;
@group(0) @binding(1) var output_tex:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
@group(0) @binding(3) var original_tex:texture_2d<f32>;
fn p(i:u32)->f32{return params.values[i/4u][i%4u];}
fn clamp01(x:f32)->f32{return clamp(x,0.0,1.0);}
fn smooth01(x:f32)->f32{let t=clamp01(x);return t*t*(3.0-2.0*t);}
fn load_matte(x:i32,y:i32)->vec4<f32>{return textureLoad(source_tex,vec2<i32>(clamp(x,0,i32(params.width)-1),clamp(y,0,i32(params.height)-1)),0);}
fn raw_matte(c:vec4<f32>)->f32{if c.a<=1e-8{return 0.0;}let lum=dot(c.rgb/c.a,vec3<f32>(0.2126,0.7152,0.0722));let lo=min(p(1u),p(2u));let hi=max(p(1u),p(2u));let width=p(3u);var value=0.0;if width<=0.0{value=select(0.0,1.0,lum>=lo&&lum<=hi);}else{let low=smooth01((lum-lo+width)/width);let high=smooth01((lum-hi)/width);value=low*(1.0-high);}if p(4u)>=0.5{value=1.0-value;}return value;}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){if gid.x>=params.width||gid.y>=params.height{return;}let pos=vec2<i32>(gid.xy);
let grow=i32(floor(p(8u)+0.5));let feather=max(0,i32(floor(p(9u)+0.5)));
if params.stage_index==0u{let m=raw_matte(textureLoad(source_tex,pos,0));textureStore(output_tex,pos,vec4<f32>(m,m,m,1.0));return;}
if params.stage_index==1u{let m=textureLoad(source_tex,pos,0).r;let v=pow(clamp((m-min(p(5u),p(6u)))/max(abs(p(6u)-p(5u)),1e-4),0.0,1.0),1.0/p(7u));textureStore(output_tex,pos,vec4<f32>(v,textureLoad(source_tex,pos,0).g,v,1.0));return;}
if params.stage_index==2u||params.stage_index==3u{if grow==0{textureStore(output_tex,pos,load_matte(pos.x,pos.y));return;}let radius=abs(grow);var v=select(1.0,0.0,grow>0);for(var d=-radius;d<=radius;d=d+1){let q=select(load_matte(pos.x+d,pos.y),load_matte(pos.x,pos.y+d),params.stage_index==3u).r;v=select(min(v,q),max(v,q),grow>0);}let old=load_matte(pos.x,pos.y);textureStore(output_tex,pos,vec4<f32>(v,old.g,v,1.0));return;}
if params.stage_index==4u||params.stage_index==5u{if feather==0{textureStore(output_tex,pos,load_matte(pos.x,pos.y));return;}var v=0.0;for(var d=-feather;d<=feather;d=d+1){v+=select(load_matte(pos.x+d,pos.y),load_matte(pos.x,pos.y+d),params.stage_index==5u).r;}v/=f32(2*feather+1);let old=load_matte(pos.x,pos.y);textureStore(output_tex,pos,vec4<f32>(v,old.g,v,1.0));return;}
let c=textureLoad(original_tex,pos,0);let matte=textureLoad(source_tex,pos,0).r;let keyed=vec4<f32>(c.rgb*matte,c.a*matte);textureStore(output_tex,pos,mix(c,keyed,clamp(p(0u),0.0,1.0)));}
