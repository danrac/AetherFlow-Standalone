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

fn random_bead(index: u32, salt: u32) -> f32 {
    var hash = index * 0x9e3779b1u ^ salt ^ u32(control(11u)) * 0x85ebca77u;
    hash = (hash ^ (hash >> 16u)) * 0x7feb352du;
    hash = (hash ^ (hash >> 15u)) * 0x846ca68bu;
    return f32((hash ^ (hash >> 16u)) >> 8u) / 16777216.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let size = vec2<f32>(f32(params.width), f32(params.height));
    let under = select(textureLoad(source, pixel, 0), vec4<f32>(0.0), control(6u) > 0.5);
    let radius = 0.5 * control(2u);
    let wobble = vec2<f32>(control(7u), control(8u));
    let origin = vec2<f32>(control(0u), control(1u)) * size;
    let local = vec2<f32>(pixel) + 0.5 - origin;
    let count = u32(control(3u));
    let opacity = control(5u) * 0.01;
    if radius <= 0.0 || count == 0u || opacity == 0.0 ||
        any(abs(local) > vec2<f32>(1.45 * radius + 1.0) + wobble) {
        textureStore(destination, pixel, under);
        return;
    }

    var pigment = vec4<f32>(0.0);
    var highest = -1.0;
    let pi = 3.14159265;
    let light_direction = radians(control(4u));
    let elevation = radians(control(12u));
    let light = vec3<f32>(cos(light_direction)*cos(elevation),
        -sin(light_direction)*cos(elevation),sin(elevation));
    let base = vec3<f32>(control(16u),control(17u),control(18u));
    for (var i=0u; i<count; i+=1u) {
        let angle = 2.0*pi*random_bead(i,1u);
        let spread = select(radius*0.40*random_bead(i,2u),0.0,i==0u);
        let phase = 2.0*pi*fract(params.time_seconds*control(9u)+random_bead(i,3u));
        let center = spread*vec2<f32>(cos(angle),sin(angle)) + wobble*vec2<f32>(sin(phase),cos(phase));
        let r = radius*mix(0.72,1.0,random_bead(i,4u));
        let delta = (local-center)/max(0.025,r);
        let dist2 = dot(delta,delta);
        if dist2 > 1.0 + 2.0/max(r,0.025) { continue; }
        let height = sqrt(max(0.0,1.0-dist2));
        let coverage = (1.0-smoothstep(r-0.5,r+0.5,length(local-center)))*opacity;
        if coverage <= 0.0 || height < highest { continue; }
        highest = height;
        let normal = normalize(vec3<f32>(delta,max(0.001,height)));
        let diffuse = control(13u)*max(0.0,dot(normal,light));
        let shine = control(14u)*pow(max(0.0,reflect(-light,normal).z), control(15u));
        var tint = base*(control(10u)+diffuse) + shine;
        if params.hdr == 0u { tint = clamp(tint,vec3<f32>(0.0),vec3<f32>(1.0)); }
        pigment = vec4<f32>(tint*coverage,coverage);
    }
    textureStore(destination,pixel,pigment+under*(1.0-pigment.a));
}
