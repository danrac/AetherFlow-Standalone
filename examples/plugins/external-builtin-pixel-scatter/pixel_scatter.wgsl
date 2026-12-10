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

fn hash2(cell: vec2<i32>, seed: u32) -> vec2<f32> {
    let p = bitcast<vec2<u32>>(cell);
    var h = vec2<u32>(p.x * 0x9e3779b1u ^ p.y * 0x85ebca77u ^ seed,
        p.x * 0xc2b2ae3du ^ p.y * 0x27d4eb2du ^ (seed + 1u));
    h = (h ^ (h >> vec2<u32>(16u))) * 0x7feb352du;
    h = (h ^ (h >> vec2<u32>(15u))) * 0x846ca68bu;
    return vec2<f32>((h ^ (h >> vec2<u32>(16u))) >> vec2<u32>(8u)) * (1.0 / 16777216.0);
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let spread = control(0u) * 0.01;
    let original = control(4u) * 0.01;
    let twist = radians(vec2<f32>(control(7u),control(8u)));
    if (spread <= 0.0 && all(twist == vec2<f32>(0.0))) || original >= 1.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let spacing = max(1.0, control(1u));
    let progress = control(3u) / 360.0 + params.time_seconds * control(5u);
    let seed = u32(control(6u));
    let pos = (vec2<f32>(pixel)+0.5) / spacing;
    let base = vec2<i32>(floor(pos));
    let max_offset = min(1.0,spread) + select(0.0,0.7,any(twist != vec2<f32>(0.0)));
    let size = clamp(control(2u) * 0.01,0.0,2.0);
    let half_size = size * 0.5;
    let aa = 0.5/spacing;
    var color = vec4<f32>(0.0);
    var nearest = 1e8;
    let add = control(9u) > 0.5;
    let radius = i32(ceil(max_offset + half_size + aa));
    for (var y = -radius; y <= radius; y += 1) {
        for (var x = -radius; x <= radius; x += 1) {
            let cell = base + vec2<i32>(x,y);
            let center_cell = vec2<f32>(cell)+0.5;
            if any(abs(pos-center_cell) > vec2<f32>(max_offset + half_size + aa)) { continue; }
            let sample = vec2<i32>(floor(center_cell * spacing));
            if any(sample < vec2<i32>(0)) || any(sample >= vec2<i32>(i32(params.width),i32(params.height))) {
                continue;
            }
            let random = hash2(cell,seed);
            let split = f32(params.width) * 0.5 / spacing;
            let lean = select(twist.x,twist.y,center_cell.x>=split);
            let skew = sin(lean) * clamp((center_cell.y*spacing/f32(params.height)-0.5)*2.0,-1.0,1.0);
            let delta = sin(random*6.2831853+progress*6.2831853) * min(1.0,spread)
                + vec2<f32>(0.0,skew*0.7);
            let d = abs(pos-center_cell-delta);
            let metric = max(d.x,d.y);
            if add || metric < nearest {
                let coverage = 1.0-smoothstep(max(0.0,half_size-aa),half_size+aa,metric);
                let sprite = textureLoad(source,sample,0);
                if sprite.a > 0.0 && coverage > 0.0 {
                    nearest = metric;
                    if add {
                        color = vec4<f32>(color.rgb + sprite.rgb*coverage,
                            min(1.0,color.a + sprite.a*coverage));
                    } else {
                        color = sprite * coverage;
                    }
                }
            }
        }
    }
    if params.hdr == 0u { color = vec4<f32>(min(color.rgb,vec3<f32>(color.a)),color.a); }
    textureStore(destination,pixel,mix(color,input,original));
}
