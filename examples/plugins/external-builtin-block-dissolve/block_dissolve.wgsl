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

fn visible(point: vec2<f32>, size: vec2<f32>, progress: f32) -> f32 {
    let block = bitcast<vec2<u32>>(vec2<i32>(floor(point/size)));
    var hash = block.x*0x9e3779b9u ^ block.y*0x85ebca6bu ^ 0xb10cu;
    hash = (hash ^ (hash >> 16u))*0x7feb352du;
    hash = (hash ^ (hash >> 15u))*0x846ca68bu;
    return select(0.0,1.0,f32((hash ^ (hash >> 16u)) >> 8u)/16777216.0>=progress);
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
    let size = vec2<f32>(control(1u),control(2u));
    let feather = control(3u);
    let soft = control(4u)>0.5;
    var coverage = visible(local,size,completion);
    // A bounded separable-shaped nine-tap footprint combines projected
    // pixel coverage with user feather without additional full-frame passes.
    if soft || feather>0.0 {
        coverage = 0.0;
        let dx = select(vec2<f32>(0.0),basis[0]/3.0,soft)+vec2<f32>(feather*0.5,0.0);
        let dy = select(vec2<f32>(0.0),basis[1]/3.0,soft)+vec2<f32>(0.0,feather*0.5);
        for (var y=-1; y<=1; y++) {
            for (var x=-1; x<=1; x++) {
                let weight = f32((2-abs(x))*(2-abs(y)))/16.0;
                coverage += weight*visible(local+f32(x)*dx+f32(y)*dy,size,completion);
            }
        }
    }
    textureStore(destination,pixel,input*coverage);
}
