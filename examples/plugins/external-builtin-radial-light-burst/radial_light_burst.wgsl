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

const LUMA:vec3<f32> = vec3<f32>(0.2126,0.7152,0.0722);
fn finalize(color:vec4<f32>) -> vec4<f32> {
    let alpha=clamp(color.a,0.0,1.0);
    var rgb=color.rgb;
    if params.hdr==0u { rgb=clamp(rgb,vec3<f32>(0.0),vec3<f32>(alpha)); }
    return vec4<f32>(rgb,alpha);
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
    let center=extent*vec2<f32>(control(0u),control(1u));
    let intensity=control(2u)*0.01;
    let reach=(output_basis*(center-local))*(control(3u)*0.01);
    let mode=u32(control(4u));
    let tint=control(6u)>0.5;
    if all(reach==vec2<f32>(0.0)) && intensity==1.0 && !tint {
        textureStore(destination,pixel,input);
        return;
    }
    let samples=u32(clamp(ceil(length(reach))+1.0,2.0,12.0));
    var total=vec4<f32>(0.0);
    var sum=0.0;
    var brightest=input;
    var peak=dot(input.rgb,LUMA)+0.001*input.a;
    for (var i=0u;i<samples;i++) {
        let t=f32(i)/f32(samples-1u);
        let sample_color=sample_clamped(pixel_f+reach*t);
        if mode==0u {
            let strength=dot(sample_color.rgb,LUMA)+0.001*sample_color.a;
            if strength>peak {
                brightest=sample_color;
                peak=strength;
            }
        } else {
            let weight=select(1.0,1.0-t,mode==1u);
            total+=sample_color*weight;
            sum+=weight;
        }
    }
    var result=select(total/max(sum,1.0),brightest,mode==0u);
    if tint {
        result=vec4<f32>(vec3<f32>(control(7u),control(8u),control(9u))*dot(result.rgb,LUMA),result.a);
    }
    if control(5u)<0.5 {
        result=vec4<f32>(result.rgb*(input.a/max(1e-8,result.a)),input.a);
    }
    result=vec4<f32>(result.rgb*intensity,result.a);
    textureStore(destination,pixel,finalize(result));
}
