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
    let radius=control(0u);
    if radius==0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let aperture_radius=radius*0.5*(length(output_basis[0])+length(output_basis[1]));
    if aperture_radius<0.35 {
        textureStore(destination,pixel,input);
        return;
    }
    let iris=u32(control(1u));
    let polygon_sides=f32(iris+3u);
    let roundness=control(2u)*0.01;
    let aspect=control(3u);
    let rotation=radians(control(4u));
    let cr=cos(rotation);
    let sr=sin(rotation);
    let angle_basis=mat2x2<f32>(vec2<f32>(cr,sr),vec2<f32>(-sr,cr));
    let fringe=control(5u)/500.0;
    let gain=control(6u)*0.04;
    let threshold=control(7u)/255.0;
    let saturation=control(8u)*0.01;
    let repeat=control(9u)>0.5;
    let extent_pixels=vec2<f32>(f32(params.width),f32(params.height));
    let tap_count=u32(clamp(ceil(4.0*aperture_radius),4.0,20.0));
    let sector=6.28318530718/polygon_sides;
    let polygon_inset=cos(sector*0.5);
    var color=vec4<f32>(0.0);
    var weights=0.0;
    for (var i=0u;i<tap_count;i++) {
        let t=(f32(i)+0.5)/f32(tap_count);
        let angle=2.39996323*f32(i);
        let u=sqrt(t);
        let edge=cos((fract(angle/sector+0.5)-0.5)*sector);
        let iris_radius=select(mix(polygon_inset/edge,1.0,roundness),1.0,iris==8u);
        let disk=vec2<f32>(cos(angle)*aspect,sin(angle))*u*iris_radius*radius;
        let uv=pixel_f+output_basis*(angle_basis*disk);
        let weight=select(1.0-fringe,1.0+4.0*fringe,u>0.8);
        if repeat || (all(uv>=vec2<f32>(-0.5)) && all(uv<extent_pixels-0.5)) {
            var tap=sample_clamped(uv);
            if gain>0.0 {
                let luma=dot(tap.rgb,vec3<f32>(0.2126,0.7152,0.0722));
                if tap.a>1e-6 && luma>=threshold*tap.a {
                    let peak=max(tap.r,max(tap.g,tap.b));
                    tap=vec4<f32>(tap.rgb+gain*mix(vec3<f32>(peak),tap.rgb,saturation),tap.a);
                }
            }
            color+=tap*weight;
        }
        weights+=weight;
    }
    var output=color/max(1e-6,weights);
    if params.hdr==0u { output=vec4<f32>(min(output.rgb,vec3<f32>(output.a)),output.a); }
    textureStore(destination,pixel,output);
}
