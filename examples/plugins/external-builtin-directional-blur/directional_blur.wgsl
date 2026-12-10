struct Params { width:u32, height:u32, hdr:u32, parameter_count:u32, time_seconds:f32, stage_index:u32, pad0:u32, pad1:u32, values:array<vec4<f32>,64>, };
@group(0) @binding(0) var source_tex:texture_2d<f32>;
@group(0) @binding(1) var output_tex:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
fn p(i:u32)->f32{return params.values[i/4u][i%4u];}

// Out-of-domain taps are transparent, preserving the image domain while
// allowing the convolution to fade naturally at the canvas edges.
fn load_at(x:i32,y:i32)->vec4<f32>{
    if x<0||y<0||x>=i32(params.width)||y>=i32(params.height){return vec4<f32>(0.0);}
    return textureLoad(source_tex,vec2<i32>(x,y),0);
}

// Bilinear interpolation in pixel-center coordinates. RGB and alpha are
// interpolated together because input pixels are premultiplied linear RGBA.
fn sample_at(x:f32,y:f32)->vec4<f32>{
    let ix=i32(floor(x)); let iy=i32(floor(y));
    let fx=x-f32(ix); let fy=y-f32(iy);
    let top=mix(load_at(ix,iy),load_at(ix+1,iy),fx);
    let bottom=mix(load_at(ix,iy+1),load_at(ix+1,iy+1),fx);
    return mix(top,bottom,fy);
}


// Cardinal directions keep one coordinate integral, so two loads reproduce
// bilinear interpolation exactly, including transparent borders.
fn sample_axis(q:vec2<f32>,horizontal:bool)->vec4<f32>{
    if horizontal {
        let ix=i32(floor(q.x)); let fx=q.x-f32(ix); let iy=i32(q.y);
        return mix(load_at(ix,iy),load_at(ix+1,iy),fx);
    }
    let iy=i32(floor(q.y)); let fy=q.y-f32(iy); let ix=i32(q.x);
    return mix(load_at(ix,iy),load_at(ix,iy+1),fy);
}

@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
    if gid.x>=params.width||gid.y>=params.height{return;}
    let pos=vec2<i32>(gid.xy);
    let length_px=clamp(p(0u),0.0,128.0);
    if length_px<=0.0 { textureStore(output_tex,pos,textureLoad(source_tex,pos,0)); return; }

    // Screen y grows downward: (sin(theta), -cos(theta)) makes north 0°
    // and clockwise angles positive. ceil(length) samples keep step <= 1 px.
    let degrees=clamp(p(1u),0.0,360.0);
    let north=degrees==0.0||degrees==360.0;
    let east=degrees==90.0;
    let south=degrees==180.0;
    let west=degrees==270.0;
    let cardinal=north||east||south||west;
    var axis=vec2<f32>(0.0);
    if north { axis=vec2<f32>(0.0,-1.0); }
    else if east { axis=vec2<f32>(1.0,0.0); }
    else if south { axis=vec2<f32>(0.0,1.0); }
    else if west { axis=vec2<f32>(-1.0,0.0); }
    else {
        let theta=degrees*0.017453292519943295;
        axis=vec2<f32>(sin(theta),-cos(theta));
    }
    let taps=u32(clamp(ceil(length_px),2.0,128.0));
    let step=length_px/f32(taps);
    var sum=vec4<f32>(0.0);
    for(var i=0u;i<taps;i=i+1u){
        let offset=(f32(i)+0.5)*step-0.5*length_px;
        let q=vec2<f32>(gid.xy)+axis*offset;
        if cardinal { sum+=sample_axis(q,east||west); }
        else { sum+=sample_at(q.x,q.y); }
    }
    textureStore(output_tex,pos,sum/f32(taps));
}
