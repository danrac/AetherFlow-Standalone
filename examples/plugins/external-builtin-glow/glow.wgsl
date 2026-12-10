struct Params { width:u32, height:u32, hdr:u32, parameter_count:u32, time_seconds:f32, stage_index:u32, pad0:u32, pad1:u32, values:array<vec4<f32>,64>, };
@group(0) @binding(0) var source_tex:texture_2d<f32>;
@group(0) @binding(1) var output_tex:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
@group(0) @binding(3) var original_tex:texture_2d<f32>;
fn p(i:u32)->f32{return params.values[i/4u][i%4u];}
fn clamp01(x:f32)->f32{return clamp(x,0.0,1.0);}
fn load_at(x:i32,y:i32)->vec4<f32>{if x<0||y<0||x>=i32(params.width)||y>=i32(params.height){return vec4<f32>(0.0);}return textureLoad(source_tex,vec2<i32>(x,y),0);}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
 if gid.x>=params.width||gid.y>=params.height{return;}
 let pos=vec2<i32>(gid.xy);let amount=clamp(p(0u),0.0,5.0);let radius=i32(floor(clamp(p(1u),0.0,100.0)+0.5));let threshold=clamp(p(2u),0.0,1.0);let softness=clamp(p(3u),0.0,1.0);
 if params.stage_index==0u {let c=textureLoad(source_tex,pos,0);let a=c.a;let lum=dot(c.rgb,vec3<f32>(0.2126,0.7152,0.0722));var mask=0.0;if a>0.0&&lum>0.0{if softness<=0.0{mask=select(0.0,1.0,lum>threshold*a);}else{let rel=lum/a;let t=clamp01((rel-(threshold-softness*0.5))/softness);mask=t*t*(3.0-2.0*t);}}textureStore(output_tex,pos,c*mask);return;}
 if params.stage_index==1u||params.stage_index==2u {if radius==0{textureStore(output_tex,pos,textureLoad(source_tex,pos,0));return;}let span=f32(2*radius+1);var sum=vec4<f32>(0.0);if params.stage_index==1u{for(var d=-radius;d<=radius;d=d+1){sum+=load_at(pos.x+d,pos.y);}}else{for(var d=-radius;d<=radius;d=d+1){sum+=load_at(pos.x,pos.y+d);}}textureStore(output_tex,pos,sum/span);return;}
 let base=textureLoad(original_tex,pos,0);let light=textureLoad(source_tex,pos,0);let a=min(base.a+light.a*amount,1.0);let rgb=min(base.rgb+light.rgb*amount,vec3<f32>(a));textureStore(output_tex,pos,vec4<f32>(rgb,a));
}
