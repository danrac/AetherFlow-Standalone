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

fn tap(pos: vec2<i32>) -> vec4<f32> {
    let last=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    return textureLoad(source,clamp(pos,vec2<i32>(0),last),0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x>=params.width || gid.y>=params.height { return; }
    let pixel=vec2<i32>(gid.xy);
    let radius=i32(control(0u));
    let input=textureLoad(original,pixel,0);
    if radius==0 {
        textureStore(destination,pixel,input);
        return;
    }
    let across=params.stage_index==0u;
    let axis=select(vec2<i32>(0,1),vec2<i32>(1,0),across);
    var sorted: array<vec4<f32>,9>;
    let taps=radius*2+1;
    for (var i=0; i<taps; i++) {
        var value=tap(pixel+(i-radius)*axis);
        // Insertion sorting component-wise yields an independent median for RGBA.
        for (var j=0; j<i; j++) {
            let previous=sorted[j];
            sorted[j]=min(previous,value);
            value=max(previous,value);
        }
        sorted[i]=value;
    }
    var result=sorted[radius];
    if !across {
        if control(2u)<0.5 {
            if result.a>1e-6 { result=vec4<f32>(result.rgb*(input.a/result.a),input.a); }
            else { result=input; }
        } else if params.hdr==0u {
            result=vec4<f32>(min(result.rgb,vec3<f32>(result.a)),result.a);
        }
        if all(abs(result-input)<=vec4<f32>(control(1u)/255.0)) {
            result=input;
        }
    }
    textureStore(destination,pixel,result);
}
