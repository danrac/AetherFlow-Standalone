struct Params {
    width: u32,
    height: u32,
    hdr: u32,
    parameter_count: u32,
    time_seconds: f32,
    stage_index: u32,
    pad0: u32,
    pad1: u32,
    values: array<vec4<f32>, 64>,
};

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn control(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}

@group(0) @binding(3) var original: texture_2d<f32>;
@group(0) @binding(4) var<storage,read> bins: array<u32,1024>;
@group(0) @binding(5) var<storage,read_write> tables: array<f32,1024>;

fn bin_for(x: f32) -> u32 { return u32(round(clamp(x,0.0,1.0)*255.0)); }

fn bin_at(index: u32, channel: u32) -> u32 {
    return bins[channel*256u+index];
}

fn apply_lut(x: f32, channel:u32) -> f32 {
    let index=clamp(x,0.0,1.0)*255.0;
    let left=u32(floor(index));
    let right=min(left+1u,255u);
    return mix(tables[channel*256u+left],tables[channel*256u+right],fract(index));
}

@compute @workgroup_size(8, 8, 1)
fn prepare(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.y>0u || gid.x>=256u { return; }
    let x=gid.x;
    for(var channel=0u;channel<3u;channel++) {
        var total=0u;
        for(var bin=0u;bin<256u;bin++) { total+=bin_at(bin,channel); }
        var result=f32(x)/255.0;
        if total>0u {
            let black=u32(f32(total)*control(0u)*0.01);
            let white=u32(f32(total)*control(1u)*0.01);
            var low=0u;
            var high=255u;
            var accumulated=0u;
            for(var bin=0u;bin<256u;bin++) {
                accumulated+=bin_at(bin,channel);
                if accumulated>black { low=bin; break; }
            }
            accumulated=0u;
            for(var bin=255;bin>=0;bin--) {
                accumulated+=bin_at(u32(bin),channel);
                if accumulated>white { high=u32(bin); break; }
            }
            if high>low {
                result=clamp((f32(x)-f32(low))/f32(high-low),0.0,1.0);
                if control(3u)>0.5 {
                    var mean=0.0;
                    for(var bin=0u;bin<256u;bin++) {
                        let corrected=clamp((f32(bin)-f32(low))/f32(high-low),0.0,1.0);
                        mean+=corrected*f32(bin_at(bin,channel));
                    }
                    mean/=f32(total);
                    if mean>0.01 && mean<0.99 { result=pow(result,clamp(log(0.5)/log(mean),0.2,5.0)); }
                }
            }
        }
        tables[channel*256u+x]=result;
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x>=params.width || gid.y>=params.height { return; }
    let pixel=vec2<i32>(gid.xy);
    let input=textureLoad(original,pixel,0);
    if input.a<=0.0 { textureStore(destination,pixel,input); return; }
    let rgb=input.rgb/input.a;
    let corrected=vec3<f32>(apply_lut(rgb.r,0u),apply_lut(rgb.g,1u),apply_lut(rgb.b,2u));
    let out=mix(rgb,corrected,1.0-control(2u)*0.01);
    let bounded=select(max(out,vec3<f32>(0.0)),clamp(out,vec3<f32>(0.0),vec3<f32>(1.0)),params.hdr==0u);
    textureStore(destination,pixel,vec4<f32>(bounded*input.a,input.a));
}
