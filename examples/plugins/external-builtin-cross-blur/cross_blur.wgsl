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

@group(0) @binding(3) var original: texture_2d<f32>;

fn choose2(n: i32) -> f32 {
    return f32(max(0,n)*max(0,n-1))*0.5;
}

fn triple_box(distance: i32,radius: i32) -> f32 {
    // Number of ways to express distance as the sum of three bounded offsets.
    let n=distance+3*radius+2;
    let length=2*radius+1;
    return choose2(n)-3.0*choose2(n-length)+3.0*choose2(n-2*length)-choose2(n-3*length);
}

fn sample_base(uv: vec2<f32>) -> vec4<f32> {
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let position=clamp(uv,vec2<f32>(0.0),vec2<f32>(hi));
    let corner=vec2<i32>(floor(position));
    let adjacent=min(corner+1,hi);
    let f=fract(position);
    let a=mix(textureLoad(original,corner,0),textureLoad(original,vec2<i32>(adjacent.x,corner.y),0),f.x);
    let b=mix(textureLoad(original,vec2<i32>(corner.x,adjacent.y),0),textureLoad(original,adjacent,0),f.x);
    return mix(a,b,f.y);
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
    let radii=vec2<f32>(control(0u),control(1u));
    if all(round(radii*vec2<f32>(length(output_basis[0]),length(output_basis[1])))==vec2<f32>(0.0)) {
        textureStore(destination,pixel,input);
        return;
    }
    let horizontal=params.stage_index==0u;
    let axis=select(output_basis[1],output_basis[0],horizontal);
    let axis_length=length(axis);
    let direction=axis/axis_length;
    let radius=clamp(i32(round(control(select(1u,0u,horizontal))*axis_length)),0,24);
    let taps=min(radius*3,18);
    let stride=max(1.0,f32(radius*3)/f32(max(taps,1)));
    let repeat=control(3u)>0.5;
    let hi=vec2<f32>(f32(params.width),f32(params.height))-0.5;
    let last=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let offset=direction*stride;
    let integer_steps=all(offset==round(offset));
    var sum=vec4<f32>(0.0);
    var norm=0.0;
    for (var i=-taps; i<=taps; i++) {
        let distance=f32(i)*stride;
        let uv=pixel_f+offset*f32(i);
        let w=triple_box(i32(round(distance)),radius);
        if repeat || (all(uv>=vec2<f32>(-0.5)) && all(uv<hi)) {
            var sample_color=vec4<f32>(0.0);
            if integer_steps {
                let coordinate=clamp(vec2<i32>(uv),vec2<i32>(0),last);
                if horizontal {
                    sample_color=textureLoad(source,coordinate,0);
                } else {
                    sample_color=textureLoad(original,coordinate,0);
                }
            } else if horizontal {
                sample_color=sample_clamped(uv);
            } else {
                sample_color=sample_base(uv);
            }
            sum+=sample_color*w;
        }
        norm+=w;
    }
    let blurred=sum/max(norm,1.0);
    if horizontal {
        textureStore(destination,pixel,blurred);
        return;
    }
    var result=(input+blurred)*0.5;
    switch u32(control(2u)) {
        case 1u: { result=input+blurred; }
        case 2u: { result=input+blurred-input*blurred; }
        case 3u: { result=max(input,blurred); }
        default: {}
    }
    let alpha=clamp(result.a,0.0,1.0);
    var rgb=result.rgb;
    if params.hdr==0u { rgb=clamp(rgb,vec3<f32>(0.0),vec3<f32>(alpha)); }
    textureStore(destination,pixel,vec4<f32>(rgb,alpha));
}
