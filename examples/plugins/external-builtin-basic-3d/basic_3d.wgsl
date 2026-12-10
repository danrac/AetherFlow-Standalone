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

fn bilinear(p: vec2<f32>) -> vec4<f32> {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let a = mix(tap(i),tap(i+vec2<i32>(1,0)),f.x);
    let b = mix(tap(i+vec2<i32>(0,1)),tap(i+vec2<i32>(1,1)),f.x);
    return mix(a,b,f.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let p = vec2<i32>(gid.xy);
    let swivel = radians(control(0u));
    let tilt = radians(control(1u));
    let distance = control(2u);
    let specular = control(3u) > 0.5;
    let wireframe = control(4u) > 0.5;
    if swivel == 0.0 && tilt == 0.0 && distance == 0.0 && !specular && !wireframe {
        textureStore(destination,p,textureLoad(source,p,0));
        return;
    }
    let size = vec2<f32>(control(38u),control(39u));
    let offset = vec2<f32>(control(36u),control(37u)) + 0.5;
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let determinant = basis[0].x*basis[1].y - basis[1].x*basis[0].y;
    let focal = max(1.0,max(size.x,size.y))*1.4;
    let center = size*0.5;
    let local = basis*vec2<f32>(p) + offset - center;
    let first = vec3<f32>(cos(swivel),0.0,-sin(swivel));
    let second = vec3<f32>(sin(swivel)*sin(tilt),cos(tilt),cos(swivel)*sin(tilt));
    let normal = cross(first,second);
    let ray = vec3<f32>(local,focal);
    let divisor = dot(ray,normal);
    if abs(divisor) < 1e-5 || abs(determinant) < 1e-8 || focal+distance <= 0.0 {
        textureStore(destination,p,vec4<f32>(0.0));
        return;
    }
    let t = (focal+distance)*normal.z/divisor;
    if t <= 0.0 {
        textureStore(destination,p,vec4<f32>(0.0));
        return;
    }
    let hit = ray*t - vec3<f32>(0.0,0.0,focal+distance);
    let location = vec2<f32>(dot(hit,first),dot(hit,second));
    let world = location + center - offset;
    let sample_pos = vec2<f32>(basis[1].y*world.x - basis[1].x*world.y,
        basis[0].x*world.y - basis[0].y*world.x)/determinant;
    var rgba = bilinear(sample_pos);
    if specular && rgba.a > 0.0 {
        let lamp = normalize(vec3<f32>(-0.5,-0.6,-1.0));
        let reflection = reflect(normalize(ray),normal);
        let glint = pow(max(0.0,dot(reflection,lamp)),40.0);
        rgba = vec4<f32>(rgba.rgb + glint*max(vec3<f32>(0.0),vec3<f32>(rgba.a)-rgba.rgb),rgba.a);
    }
    let rim = abs(abs(location) - center);
    if wireframe && min(rim.x,rim.y) < 0.75 && all(abs(location) <= center+0.75) {
        rgba = vec4<f32>(1.0);
    }
    textureStore(destination,p,rgba);
}
