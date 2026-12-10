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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let completion = control(0u)*0.01;
    if completion<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    if completion>=1.0 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u))+vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u),control(39u));
    let angle = radians(control(1u));
    let axis = vec2<f32>(cos(angle),sin(angle));
    let across = vec2<f32>(-axis.y,axis.x);
    let min_u = dot(min(axis,vec2<f32>(0.0)),extent);
    let min_v = dot(min(across,vec2<f32>(0.0)),extent);
    let width = dot(abs(axis),extent);
    let height = dot(abs(across),extent);
    let thickness = control(2u);
    let slant = control(3u);
    let bars = max(1.0,ceil(height/thickness));
    let index = floor((dot(local,across)-min_v)/thickness);
    let backwards = (slant<0.0)!=(control(4u)>0.5);
    let bar = select(index,bars-1.0-index,backwards);
    let edge = completion*(width+abs(slant)*max(0.0,bars-1.0))-abs(slant)*bar;
    let coverage = select(0.0,1.0,dot(local,axis)-min_u>=edge);
    textureStore(destination,pixel,input*coverage);
}
