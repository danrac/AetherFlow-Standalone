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

fn cell_hash(cell:vec2<i32>,seed:u32) -> u32 {
    var hash=bitcast<u32>(cell.x)*0x9e3779b9u ^ bitcast<u32>(cell.y)*0x85ebca6bu ^ seed;
    hash=(hash^(hash>>16u))*0x7feb352du;
    hash=(hash^(hash>>15u))*0x846ca68bu;
    return hash^(hash>>16u);
}

fn fraction(v:u32) -> f32 { return f32(v>>8u)/16777216.0; }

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
    let size=control(5u);
    let origin=extent*vec2<f32>(control(6u),control(7u));
    let point=(local-origin)/size;
    let base=vec2<i32>(floor(point));
    let remainder=fract(point);
    let disperse=control(4u);
    let seed=u32(control(12u));
    let tiled=control(8u)>0.5;
    let period=vec2<i32>(i32(control(9u)),i32(control(10u)));
    let turn=fract(control(11u)/360.0)*6.28318530718;
    let rotation=mat2x2<f32>(vec2<f32>(cos(turn),sin(turn)),vec2<f32>(-sin(turn),cos(turn)));
    var first=1e9;
    var second=1e9;
    var nearest=0.0;
    for (var y=-1;y<=1;y++) {
        for (var x=-1;x<=1;x++) {
            let neighbor=vec2<i32>(x,y);
            var cell=base+neighbor;
            if tiled { cell=((cell%period)+period)%period; }
            let hash=cell_hash(cell,seed);
            let random=vec2<f32>(fraction(hash),fraction(hash*747796405u+2891336453u))-0.5;
            let feature=vec2<f32>(neighbor)+0.5+disperse*(rotation*random)*0.64;
            let difference=feature-remainder;
            let distance=dot(difference,difference);
            if distance<first {
                second=first;
                first=distance;
                nearest=fraction(cell_hash(cell,seed^0x51d7348du));
            } else {
                second=min(second,distance);
            }
        }
    }
    let f1=sqrt(first);
    let border=sqrt(second)-f1;
    var tone=0.0;
    switch u32(control(0u)) {
        case 0u: { tone=clamp(1.0-1.3*f1,0.0,1.0); }
        case 1u: { tone=0.8*nearest+0.2*max(0.0,1.0-f1); }
        case 2u: { tone=min(1.0,2.0*border); }
        case 3u: { tone=nearest*smoothstep(0.0,0.06,border); }
        case 4u: { tone=nearest; }
        case 5u: { tone=clamp(1.0-2.0*first,0.0,1.0); }
        case 6u: { tone=nearest*min(1.0,3.0*border); }
        default: { tone=1.0-min(1.0,5.0*abs(border-0.15)); }
    }
    tone=0.5+(tone-0.5)*control(2u)*0.01;
    switch u32(control(3u)) {
        case 1u: { tone=0.5+0.5*tanh((tone-0.5)*2.0); }
        case 2u: { tone=1.0-abs(1.0-2.0*fract(tone*0.5)); }
        default: { tone=clamp(tone,0.0,1.0); }
    }
    tone=select(tone,1.0-tone,control(1u)>0.5);
    textureStore(destination,pixel,vec4<f32>(vec3<f32>(tone*input.a),input.a));
}
