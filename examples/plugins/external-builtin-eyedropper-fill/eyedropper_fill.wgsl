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
    if params.stage_index==0u {
        // Evaluate the uniform color once. Only the first texel is read by
        // the fill pass; the GPU supplies the scalar without a CPU readback.
        if any(gid.xy!=vec2<u32>(0u)) { return; }
        let point=extent*vec2<f32>(control(0u),control(1u));
        let center=output_basis*(point-local);
        let axis_size=vec2<f32>(length(output_basis[0]),length(output_basis[1]));
        let radius=control(2u)*max(1e-6,0.5*(axis_size.x+axis_size.y));
        let step=max(1,i32(ceil(radius/16.0)));
        let grid=clamp(i32(ceil(radius))/step,0,16);
        let center_pixel=vec2<i32>(floor(center+0.5));
        let bound=vec2<i32>(i32(params.width),i32(params.height));
        let mode=u32(control(3u));
        var total=vec4<f32>(0.0);
        var count=0.0;
        for (var y=-grid;y<=grid;y++) {
            for (var x=-grid;x<=grid;x++) {
                let offset=vec2<i32>(x,y)*step;
                let pos=center_pixel+offset;
                if any(pos<vec2<i32>(0)) || any(pos>=bound) ||
                    f32(dot(vec2<f32>(offset),vec2<f32>(offset)))>radius*radius+0.5 { continue; }
                let value=textureLoad(source,pos,0);
                let straight=value.rgb/select(1.0,value.a,value.a>1e-6);
                if mode==0u && value.a<=1e-4 { continue; }
                total+=vec4<f32>(select(value.rgb,straight,mode<2u),select(1.0,value.a,mode==3u));
                count+=1.0;
            }
        }
        textureStore(destination,pixel,total/max(1.0,count));
        return;
    }
    let base=textureLoad(original,pixel,0);
    let sample_color=textureLoad(source,vec2<i32>(0),0);
    let alpha=select(sample_color.a,base.a,control(4u)>0.5);
    let straight=sample_color.rgb/select(1.0,sample_color.a,sample_color.a>1e-6);
    let fill=vec4<f32>(straight*alpha,alpha);
    textureStore(destination,pixel,mix(fill,base,control(5u)*0.01));
}
