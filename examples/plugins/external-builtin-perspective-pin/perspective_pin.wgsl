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

fn in_unit(uv:vec2<f32>) -> bool {
    return all(uv>=vec2<f32>(0.0)) && all(uv<vec2<f32>(1.0));
}

fn bilinear(uv:vec2<f32>,ul:vec2<f32>,ur:vec2<f32>,ll:vec2<f32>,lr:vec2<f32>) -> vec2<f32> {
    return mix(mix(ul,ur,uv.x),mix(ll,lr,uv.x),uv.y);
}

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
    if all(vec4<f32>(control(10u),control(11u),control(12u),control(13u))==vec4<f32>(0.0)) && all(ul==vec2<f32>(0.0,0.0)) && all(ur==vec2<f32>(1.0,0.0))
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
    let perspective_mix=control(8u)*0.01;
    let min_uv=-vec2<f32>(control(11u),control(10u))*0.01;
    let max_uv=vec2<f32>(1.0)+vec2<f32>(control(12u),control(13u))*0.01;
    let size=max_uv-min_uv;
    if any(size<=vec2<f32>(1e-6)) {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let coord=local/extent;
    var sample_uv=vec2<f32>(0.0);
    if control(9u)>0.5 {
        let uv=(coord-min_uv)/size;
        if !in_unit(uv) {
            textureStore(destination,pixel,vec4<f32>(0.0));
            return;
        }
        let fwd=h0*uv.x+h1*uv.y+h2;
        sample_uv=mix(bilinear(uv,ul,ur,ll,lr),fwd.xy/max(1e-8,fwd.z),perspective_mix);
    } else {
        let p=vec3<f32>(coord,1.0);
        let uvw=vec3<f32>(dot(p,cross(h1,h2)),dot(p,cross(h2,h0)),dot(p,cross(h0,h1)));
        if abs(uvw.z)<1e-8 {
            textureStore(destination,pixel,vec4<f32>(0.0));
            return;
        }
        let projective_uv=uvw.xy/uvw.z;
        var uv=projective_uv;
        if perspective_mix<1.0 {
            var guess=clamp(projective_uv,vec2<f32>(-4.0),vec2<f32>(5.0));
            let diagonals=lr-ll-ur+ul;
            for (var i=0u;i<6u;i++) {
                let residual=bilinear(guess,ul,ur,ll,lr)-coord;
                let du=ur-ul+guess.y*diagonals;
                let dv=ll-ul+guess.x*diagonals;
                let det=cross2(du,dv);
                if abs(det)<1e-8 { break; }
                guess-=vec2<f32>(cross2(residual,dv),cross2(du,residual))/det;
            }
            if length(bilinear(guess,ul,ur,ll,lr)-coord)>0.001 {
                textureStore(destination,pixel,vec4<f32>(0.0));
                return;
            }
            uv=mix(guess,projective_uv,perspective_mix);
        }
        sample_uv=min_uv+uv*size;
    }
    var color=vec4<f32>(0.0);
    if in_unit(sample_uv) && !(control(9u)<0.5 && perspective_mix>0.0 &&
        (h0.z*((sample_uv.x-min_uv.x)/size.x)+h1.z*((sample_uv.y-min_uv.y)/size.y)+h2.z)<=0.0) {
        color=sample_clamped(pixel_f+output_basis*(sample_uv*extent-local));
    }
    textureStore(destination,pixel,color);
}
