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
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn p(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}


fn composite_mode(mode: u32, src: vec3<f32>, dst: vec3<f32>) -> vec3<f32> {
    switch mode {
        case 1u: { return src+dst; }
        case 2u: { return src*dst; }
        case 3u: { return 1.0-(1.0-src)*(1.0-dst); }
        case 4u: { return select(2.0*src*dst, 1.0-2.0*(1.0-src)*(1.0-dst), dst>vec3<f32>(0.5)); }
        case 5u: {
            let soft = select(((16.0*dst-12.0)*dst+4.0)*dst,sqrt(dst),dst>vec3<f32>(0.25));
            return select(dst-(1.0-2.0*src)*dst*(1.0-dst),dst+(2.0*src-1.0)*(soft-dst),src>vec3<f32>(0.5));
        }
        case 6u: { return select(2.0*src*dst, 1.0-2.0*(1.0-src)*(1.0-dst), src>vec3<f32>(0.5)); }
        case 7u: { return min(src,dst); }
        case 8u: { return max(src,dst); }
        case 9u: { return abs(src-dst); }
        default: { return src; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    var alpha = input.a;
    var out = rgb;

    let foreground_alpha = alpha * p(0u)*0.01;
    let bg = vec3<f32>(p(1u),p(2u),p(3u));
    let background_alpha = p(4u)*0.01;
    alpha = foreground_alpha + background_alpha*(1.0-foreground_alpha);
    let mixed = composite_mode(u32(p(5u)),rgb,bg);
    let premultiplied = rgb*foreground_alpha*(1.0-background_alpha)
        + bg*background_alpha*(1.0-foreground_alpha) + mixed*(foreground_alpha*background_alpha);
    out = max(vec3<f32>(0.0), premultiplied / select(1.0,alpha,alpha>0.0));
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
