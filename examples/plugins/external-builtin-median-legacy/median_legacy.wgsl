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

fn median_sample(p:vec2<i32>,hi:vec2<i32>,alpha_mode:bool) -> vec4<f32> {
    let tap=textureLoad(source,clamp(p,vec2<i32>(0),hi),0);
    return select(vec4<f32>(tap.rgb/max(1e-6,tap.a),1.0),tap,alpha_mode);
}

fn median_three(a:vec4<f32>,b:vec4<f32>,c:vec4<f32>) -> vec4<f32> {
    return max(min(a,b),min(max(a,b),c));
}

fn median_nine(p:vec2<i32>,hi:vec2<i32>,alpha_mode:bool) -> vec4<f32> {
    let a=median_sample(p+vec2<i32>(-1,-1),hi,alpha_mode);
    let b=median_sample(p+vec2<i32>(0,-1),hi,alpha_mode);
    let c=median_sample(p+vec2<i32>(1,-1),hi,alpha_mode);
    let d=median_sample(p+vec2<i32>(-1,0),hi,alpha_mode);
    let e=median_sample(p,hi,alpha_mode);
    let f=median_sample(p+vec2<i32>(1,0),hi,alpha_mode);
    let g=median_sample(p+vec2<i32>(-1,1),hi,alpha_mode);
    let h=median_sample(p+vec2<i32>(0,1),hi,alpha_mode);
    let i=median_sample(p+vec2<i32>(1,1),hi,alpha_mode);
    let bottom=max(max(min(min(a,b),c),min(min(d,e),f)),min(min(g,h),i));
    let middle=median_three(median_three(a,b,c),median_three(d,e,f),median_three(g,h,i));
    let top=min(min(max(max(a,b),c),max(max(d,e),f)),max(max(g,h),i));
    return median_three(bottom,middle,top);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let radius=i32(control(0u));
    if radius<=0 { textureStore(destination,pixel,input); return; }
    let alpha_mode=control(1u)>0.5;
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    // A fixed nine-sample selection network avoids per-pixel array spilling
    // on Metal for the default 3 × 3 window. The full sort handles wider windows.
    if radius==1 {
        let value=median_nine(pixel,hi,alpha_mode);
        textureStore(destination,pixel,select(vec4<f32>(value.rgb*input.a,input.a),value,alpha_mode));
        return;
    }
    var pixels:array<vec4<f32>,49>;
    var count=0;
    for (var y=-radius;y<=radius;y++) {
        for (var x=-radius;x<=radius;x++) {
            var sample=textureLoad(source,clamp(pixel+vec2<i32>(x,y),vec2<i32>(0),hi),0);
            if !alpha_mode { sample=vec4<f32>(sample.rgb/max(1e-6,sample.a),1.0); }
            for (var i=0;i<count;i++) {
                let prior=pixels[i];
                pixels[i]=min(prior,sample);
                sample=max(prior,sample);
            }
            pixels[count]=sample;
            count++;
        }
    }
    var output=pixels[count/2];
    if !alpha_mode { output=vec4<f32>(output.rgb*input.a,input.a); }
    textureStore(destination,pixel,output);
}
