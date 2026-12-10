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

fn sample_clamped(position: vec2<f32>) -> vec4<f32> {
    let hi = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    let position_clamped = clamp(position, vec2<f32>(0.0), vec2<f32>(hi));
    let corner = vec2<i32>(floor(position_clamped));
    let adjacent = min(corner + vec2<i32>(1), hi);
    let f = fract(position_clamped);
    let top = mix(textureLoad(source, corner, 0),
        textureLoad(source, vec2<i32>(adjacent.x, corner.y), 0), f.x);
    let bottom = mix(textureLoad(source, vec2<i32>(corner.x, adjacent.y), 0),
        textureLoad(source, adjacent, 0), f.x);
    return mix(top, bottom, f.y);
}

fn cross2(a: vec2<f32>,b: vec2<f32>) -> f32 { return a.x*b.y-a.y*b.x; }

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let basis = mat2x2<f32>(
        vec2<f32>(control(32u), control(33u)),
        vec2<f32>(control(34u), control(35u))
    );
    let extent = vec2<f32>(control(38u), control(39u));
    let pixel_f = vec2<f32>(gid.xy);
    let local = basis * pixel_f + vec2<f32>(control(36u), control(37u)) + vec2<f32>(0.5);
    let det = determinant(basis);
    if abs(det) < 1e-12 {
        textureStore(destination, pixel, input);
        return;
    }
    let output_basis = mat2x2<f32>(
        vec2<f32>(basis[1].y, -basis[0].y),
        vec2<f32>(-basis[1].x, basis[0].x)
    ) * (1.0 / det);
    let ul=vec2<f32>(control(0u),control(1u));
    let ur=vec2<f32>(control(2u),control(3u));
    let ll=vec2<f32>(control(4u),control(5u));
    let lr=vec2<f32>(control(6u),control(7u));
    if all(ul==vec2<f32>(0.0,0.0)) && all(ur==vec2<f32>(1.0,0.0))
        && all(ll==vec2<f32>(0.0,1.0)) && all(lr==vec2<f32>(1.0,1.0)) {
        textureStore(destination,pixel,input);
        return;
    }
    // Consecutive edge crosses reject collapsed, concave, and crossed quads.
    let edge0=ur-ul;
    let edge1=lr-ur;
    let edge2=ll-lr;
    let edge3=ul-ll;
    let turns=vec4<f32>(cross2(edge0,edge1),cross2(edge1,edge2),
        cross2(edge2,edge3),cross2(edge3,edge0));
    if !(all(turns>vec4<f32>(1e-8)) || all(turns<vec4<f32>(-1e-8))) {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let a=ur-lr;
    let b=ll-lr;
    let d=ul-ur-ll+lr;
    let denominator=cross2(a,b);
    let perspective=vec2<f32>(cross2(d,b),cross2(a,d))/denominator;
    let h0=vec3<f32>(ur-ul+perspective.x*ur,perspective.x);
    let h1=vec3<f32>(ll-ul+perspective.y*ll,perspective.y);
    let h2=vec3<f32>(ul,1.0);
    let p=vec3<f32>(local/extent,1.0);
    let uvw=vec3<f32>(dot(p,cross(h1,h2)),dot(p,cross(h2,h0)),dot(p,cross(h0,h1)));
    if abs(uvw.z)<1e-8 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let uv=uvw.xy/uvw.z;
    var color=vec4<f32>(0.0);
    if all(uv>=vec2<f32>(0.0)) && all(uv<vec2<f32>(1.0)) {
        color=sample_clamped(pixel_f+output_basis*(uv*extent-local));
    }
    textureStore(destination,pixel,color);
}
