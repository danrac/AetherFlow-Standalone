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
    if control(0u)==1.0 { return bins[768u+index]; }
    if control(0u)==2.0 { return bins[index]+bins[256u+index]+bins[512u+index]; }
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
            var sum=0u;
            for(var bin=0u;bin<=x;bin++) { sum+=bin_at(bin,channel); }
            result=f32(sum)/f32(total);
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
    var corrected=vec3<f32>(apply_lut(rgb.r,0u),apply_lut(rgb.g,1u),apply_lut(rgb.b,2u));
    if control(0u)==1.0 {
        let luma=dot(clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0)),vec3<f32>(0.2126,0.7152,0.0722));
        let mapped=apply_lut(luma,0u);
        corrected=select(vec3<f32>(mapped),rgb*(mapped/max(1e-6,luma)),luma>1e-6);
    }
    let out=mix(rgb,corrected,control(1u)*0.01);
    let bounded=select(max(out,vec3<f32>(0.0)),clamp(out,vec3<f32>(0.0),vec3<f32>(1.0)),params.hdr==0u);
    textureStore(destination,pixel,vec4<f32>(bounded*input.a,input.a));
}
