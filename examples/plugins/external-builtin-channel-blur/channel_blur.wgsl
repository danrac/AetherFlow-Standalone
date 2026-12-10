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

fn weight(offset: i32,sigma: vec4<f32>) -> vec4<f32> {
    if offset==0 { return vec4<f32>(1.0); }
    let distance=f32(abs(offset));
    return select(vec4<f32>(0.0),exp(vec4<f32>(-0.5*distance*distance)/max(sigma*sigma,vec4<f32>(1e-8))),
        vec4<f32>(distance)<=2.0*sigma);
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
    let dimensions=u32(control(5u));
    let repeat=control(4u)>0.5;
    let sigma=vec4<f32>(control(0u),control(1u),control(2u),control(3u))*0.5;
    let scale_x=length(output_basis[0]);
    let scale_y=length(output_basis[1]);
    let sampling_x=select(vec4<f32>(0.0),sigma*scale_x,dimensions!=2u);
    let sampling_y=select(vec4<f32>(0.0),sigma*scale_y,dimensions!=1u);
    let reach=max(max(sigma.r,sigma.g),max(sigma.b,sigma.a));
    if reach==0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    // An output-space grid keeps proxy work bounded. Each channel gets its
    // own weight and alpha divisor so transparent neighbors don't darken it.
    let radius=vec2<i32>(clamp(ceil(2.0*reach*vec2<f32>(scale_x,scale_y)),vec2<f32>(1.0),vec2<f32>(8.0)));
    let steps=vec2<i32>(max(1,(radius.x+2)/3),max(1,(radius.y+2)/3));
    let grid=vec2<i32>(select(radius.x/steps.x,0,dimensions==2u),
        select(radius.y/steps.y,0,dimensions==1u));
    let axis_x=output_basis[0]/scale_x;
    let axis_y=output_basis[1]/scale_y;
    let integer_axes=all(axis_x==round(axis_x)) && all(axis_y==round(axis_y));
    let size=vec2<f32>(f32(params.width),f32(params.height));
    let last=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    var horizontal_weights: array<vec4<f32>,7>;
    for (var i=-grid.x;i<=grid.x;i++) {
        horizontal_weights[u32(i+3)]=weight(i*steps.x,sampling_x);
    }
    var summed=vec4<f32>(0.0);
    var alpha_sums=vec4<f32>(0.0);
    var opacity_weights=0.0;
    for (var y=-grid.y;y<=grid.y;y++) {
        let dy=y*steps.y;
        let wy=weight(dy,sampling_y);
        for (var x=-grid.x;x<=grid.x;x++) {
            let dx=x*steps.x;
            let w=horizontal_weights[u32(x+3)]*wy;
            let pos=pixel_f+axis_x*f32(dx)+axis_y*f32(dy);
            var sample_color=vec4<f32>(0.0);
            if repeat || (all(pos>=vec2<f32>(-0.5)) && all(pos<size-0.5)) {
                if integer_axes {
                    sample_color=textureLoad(source,clamp(vec2<i32>(pos),vec2<i32>(0),last),0);
                } else {
                    sample_color=sample_clamped(pos);
                }
            }
            summed+=sample_color*w;
            alpha_sums+=sample_color.a*w;
            opacity_weights+=w.a;
        }
    }
    let out_alpha=summed.a/max(1e-8,opacity_weights);
    let rgb=summed.rgb/max(vec3<f32>(1e-8),alpha_sums.rgb);
    textureStore(destination,pixel,vec4<f32>(rgb*out_alpha,out_alpha));
}
