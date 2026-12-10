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
    let amount=control(1u);
    if amount==0.0 { textureStore(destination,pixel,input); return; }
    let center=extent*vec2<f32>(control(3u),control(4u));
    let delta=local-center;
    let zoom=amount*0.005;
    let arc=amount*0.00436332313;
    let mode=u32(control(0u));
    let spread=select(zoom,arc,mode>=3u);
    let distance=length(output_basis*delta)*abs(spread);
    let count=u32(clamp(ceil(distance*control(2u)*0.02),1.0,24.0));
    if count==1u { textureStore(destination,pixel,input); return; }
    let bounds=vec2<f32>(f32(params.width),f32(params.height));
    var total=vec4<f32>(0.0);
    var weights=0.0;
    for (var i=0u;i<count;i++) {
        let t=f32(i)/f32(count-1u);
        var offset=delta*(-zoom*t);
        var weight=1.0;
        switch mode {
            case 1u: { weight=1.05-t; }
            case 2u: { offset=delta*(zoom*(t-0.5)); }
            case 3u,4u: {
                let angle=arc*(t-0.5);
                let c=cos(angle);
                let s=sin(angle);
                offset=mat2x2<f32>(vec2<f32>(c,s),vec2<f32>(-s,c))*delta-delta;
                if mode==4u { weight=1.05-abs(2.0*t-1.0); }
            }
            default: {}
        }
        let uv=pixel_f+output_basis*offset;
        if all(uv>=vec2<f32>(-0.5)) && all(uv<bounds-0.5) {
            total+=sample_clamped(uv)*weight;
        }
        weights+=weight;
    }
    textureStore(destination,pixel,total/weights);
}
