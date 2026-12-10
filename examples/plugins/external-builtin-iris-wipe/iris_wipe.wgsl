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
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u))+vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u),control(39u));
    let outer = control(3u);
    if outer<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let offset = local-extent*vec2<f32>(control(0u),control(1u));
    let radius = length(offset);
    let star = control(4u)>0.5;
    let inner = select(outer,min(control(5u),outer),star);
    let count = control(2u)*select(1.0,2.0,star);
    let step = 6.28318530718/count;
    let direction = select(atan2(offset.x,-offset.y),0.0,radius==0.0)-radians(control(6u));
    let sector = fract(direction/6.28318530718)*count;
    let angle = fract(sector)*step;
    let even = u32(floor(sector))%2u==0u;
    let a = select(inner,outer,even);
    let b = select(outer,inner,even);
    let denom = a*sin(angle)+b*sin(step-angle);
    var boundary = 0.0;
    if denom>1e-6 { boundary = a*b*sin(step)/denom; }
    let distance = radius-boundary;
    let feather = control(7u);
    let coverage = select(select(0.0,1.0,distance>=0.0),
        clamp(0.5+distance/max(feather,1e-6),0.0,1.0),feather>0.0);
    textureStore(destination,pixel,input*coverage);
}
