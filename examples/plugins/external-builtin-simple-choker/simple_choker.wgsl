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

fn sample_at(point: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(i32(params.width),i32(params.height));
    if any(point<vec2<i32>(0)) || any(point>=size) { return vec4<f32>(0.0); }
    return textureLoad(source,point,0);
}

fn extreme(a: vec4<f32>, b: vec4<f32>, shrink: bool) -> vec4<f32> {
    return select(a,b,select(b.a>a.a,b.a<a.a,shrink));
}

fn with_alpha(donor: vec4<f32>, alpha: f32) -> vec4<f32> {
    if donor.a<=0.0 { return vec4<f32>(0.0); }
    return vec4<f32>(donor.rgb*(alpha/donor.a),alpha);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let choke = control(0u);
    let horizontal = params.stage_index==0u;
    let axis = select(vec2<i32>(0,1),vec2<i32>(1,0),horizontal);
    let shrink = choke>=0.0;
    let count = i32(floor(abs(choke)));
    var core = sample_at(pixel);
    for (var i=1; i<=count; i++) {
        let offset = axis*i;
        core = extreme(extreme(core,sample_at(pixel+offset),shrink),
            sample_at(pixel-offset),shrink);
    }
    let edge = axis*(count+1);
    let outer = extreme(extreme(core,sample_at(pixel+edge),shrink),
        sample_at(pixel-edge),shrink);
    let alpha = mix(core.a,outer.a,fract(abs(choke)));
    if horizontal {
        let donor = select(outer,core,core.a>0.0);
        textureStore(destination,pixel,with_alpha(donor,alpha));
        return;
    }
    if control(1u)>0.5 {
        textureStore(destination,pixel,vec4<f32>(vec3<f32>(alpha),1.0));
        return;
    }
    let input = textureLoad(original,pixel,0);
    let donor = select(select(outer,core,core.a>0.0),input,input.a>0.0);
    textureStore(destination,pixel,with_alpha(donor,alpha));
}
