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

fn bell(value:f32) -> f32 { return exp(-value*value); }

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
    let intensity=control(2u)*0.01*(1.0-control(4u)*0.01);
    if input.a<=0.0 || intensity==0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let center=extent*vec2<f32>(control(0u),control(1u));
    let frame_center=extent*0.5;
    let diagonal=max(1.0,length(extent));
    let offset=(local-center)/diagonal;
    let axis=(frame_center-center)/diagonal;
    let radius=length(offset);
    let lens=u32(control(3u));
    let core_width=select(select(0.029,0.036,lens==1u),0.022,lens==2u);
    let spikes=select(select(4.0,3.0,lens==1u),6.0,lens==2u);
    let halo_radius=select(select(0.23,0.17,lens==1u),0.28,lens==2u);
    let core=1.5*bell(radius/core_width)+0.25*exp(-radius/0.11);
    var ray=0.0;
    let ray_length=0.003*control(6u);
    if ray_length>0.0 && radius>1e-6 {
        let angle=atan2(offset.y,offset.x)-radians(control(5u));
        ray=0.35*pow(abs(cos(spikes*angle)),40.0)*exp(-radius/ray_length);
    }
    let halo=0.12*bell((radius-halo_radius)/0.013);
    let ghost_a=0.16*(1.0-smoothstep(0.033,0.046,length(offset-axis*0.42)));
    let ghost_b=0.12*(1.0-smoothstep(0.052,0.065,length(offset-axis*0.95)));
    let ring=0.10*bell((length(offset-axis*1.45)-(0.045+core_width*0.8))/0.011);
    let flare=vec3<f32>(control(7u),control(8u),control(9u));
    let spike=vec3<f32>(control(10u),control(11u),control(12u));
    let light=flare*(core*vec3<f32>(1.0,0.94,0.84)+halo*vec3<f32>(0.6,0.8,1.0)
        +ghost_a*vec3<f32>(0.42,0.72,1.0)+ghost_b*vec3<f32>(0.42,1.0,0.66)
        +ring*vec3<f32>(1.0,0.53,0.28))+spike*ray;
    var output=input.rgb+light*(input.a*intensity);
    if params.hdr==0u { output=min(output,vec3<f32>(input.a)); }
    textureStore(destination,pixel,vec4<f32>(output,input.a));
}
