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

fn tap(point: vec2<i32>) -> vec4<f32> {
    let size=vec2<i32>(i32(params.width),i32(params.height));
    if any(point<vec2<i32>(0)) || any(point>=size) { return vec4<f32>(0.0); }
    return textureLoad(source,point,0);
}

@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x>=params.width || gid.y>=params.height { return; }
    let pixel=vec2<i32>(gid.xy);
    let stage=params.stage_index;
    let parameter=(stage%4u)/2u*3u;
    let horizontal=stage%2u==0u;
    let apply_stage=stage/4u<u32(control(6u));
    let sample_color=tap(pixel);
    var filtered=sample_color;
    if apply_stage {
        let sigma=control(parameter)*0.5;
        if sigma>=0.05 {
            let axis=select(vec2<i32>(0,1),vec2<i32>(1,0),horizontal);
            let radius=i32(ceil(3.0*sigma));
            let first=exp(-0.5/(sigma*sigma));
            let growth=first*first;
            var next=first;
            var weight=1.0;
            var divisor=1.0;
            for (var i=1; i<=radius; i++) {
                weight*=next;
                next*=growth;
                filtered+=weight*(tap(pixel+axis*i)+tap(pixel-axis*i));
                divisor+=2.0*weight;
            }
            filtered/=divisor;
        }
        if !horizontal {
            let middle=0.5+control(parameter+1u)/510.0;
            let softness=max(0.001,control(parameter+2u)*0.01);
            let alpha=clamp((filtered.a-middle)/softness+0.5,0.0,1.0);
            let rgb=filtered.rgb/select(1.0,filtered.a,filtered.a>0.0);
            filtered=vec4<f32>(rgb*alpha,alpha);
        }
    }
    if stage==7u {
        let input=textureLoad(original,pixel,0);
        if input.a>0.0 { filtered=vec4<f32>(input.rgb*(filtered.a/input.a),filtered.a); }
    }
    textureStore(destination,pixel,filtered);
}
