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

fn tap(p: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(i32(params.width),i32(params.height));
    if any(p < vec2<i32>(0)) || any(p >= size) { return vec4<f32>(0.0); }
    return textureLoad(source,p,0);
}

fn sample_page(pos: vec2<f32>) -> vec4<f32> {
    let i = vec2<i32>(floor(pos));
    let f = fract(pos);
    let a = mix(tap(i),tap(i+vec2<i32>(1,0)),f.x);
    let b = mix(tap(i+vec2<i32>(0,1)),tap(i+vec2<i32>(1,1)),f.x);
    return mix(a,b,f.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let size = vec2<f32>(control(38u),control(39u));
    let pos = basis * vec2<f32>(pixel) + vec2<f32>(control(36u),control(37u)) + 0.5;
    let determinant = basis[0].x*basis[1].y-basis[1].x*basis[0].y;
    let radius = control(4u);
    let view = u32(control(6u));
    let corner = u32(control(0u));
    let angle = radians(control(3u));
    var normal = vec2<f32>(-sin(angle),cos(angle));
    var fold = vec2<f32>(control(1u),control(2u))*size;
    if corner != 0u {
        let original_corner = size * vec2<f32>(
            select(0.0,1.0,(corner%2u)==0u), select(0.0,1.0,corner>=3u));
        let drag = original_corner - fold;
        let distance = length(drag);
        if distance < 1e-5 {
            textureStore(destination,pixel,select(textureLoad(source,pixel,0),vec4<f32>(0.0),view==1u));
            return;
        }
        normal = drag/distance;
        fold += normal * max(0.0, (distance - 3.141592654*radius)*0.5);
    }
    let side = dot(pos-fold,normal);
    var out = vec4<f32>(0.0);
    if abs(determinant) >= 1e-8 && side <= radius {
        let screen_normal = vec2<f32>(
            basis[1].y*normal.x - basis[1].x*normal.y,
            basis[0].x*normal.y - basis[0].y*normal.x) / determinant;
        let bend = asin(clamp(side/max(0.01,radius),0.0,1.0));
        let front_distance = select(radius*bend,side,side<=0.0);
        let back_distance = 3.141592654*radius-front_distance;
        if view != 1u {
            let front = sample_page(vec2<f32>(pixel)+screen_normal*(front_distance-side));
            let light_angle = radians(control(5u));
            let lamp = vec2<f32>(sin(light_angle),-cos(light_angle));
            let shade = 1.0-0.45*(bend/1.570796327)*(0.5+0.5*dot(normal,lamp));
            out = vec4<f32>(front.rgb*shade,front.a);
        }
        if view != 2u && radius > 0.0 {
            let back = sample_page(vec2<f32>(pixel)+screen_normal*(back_distance-side));
            let tint = vec3<f32>(control(8u),control(9u),control(10u));
            let alpha = back.a*control(7u)*0.01;
            let color = mix(back.rgb*control(7u)*0.01,tint*alpha,0.6)*(0.65+0.3*cos(bend));
            out = vec4<f32>(color,alpha) + out*(1.0-alpha);
        }
    }
    textureStore(destination,pixel,out);
}
