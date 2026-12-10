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
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let mix_ratio = control(6u)*0.01;
    if mix_ratio <= 0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let bounds = vec2<f32>(f32(params.width),f32(params.height));
    let spacing = max(1.0, control(0u));
    let size = control(1u)*0.005;
    let center = 0.5 * bounds;
    let angle = radians(control(5u));
    let c = cos(angle);
    let s = sin(angle);
    let v = vec2<f32>(pixel)+0.5-center;
    let pos = (vec2<f32>(v.x*c+v.y*s,v.y*c-v.x*s)+center)/spacing;
    let base = vec2<i32>(floor(pos));
    let scatter = control(3u)*0.01;
    let phase = radians(control(4u));
    let aa = 0.5 / spacing;
    let max_range = size+scatter+aa;
    let radius = min(3,i32(ceil(max_range)));
    var best = 1e8;
    var output = vec4<f32>(0.0);
    if size > 0.0 {
        for (var y=-radius; y<=radius; y+=1) {
            for (var x=-radius; x<=radius; x+=1) {
                let cell = base+vec2<i32>(x,y);
                let origin = vec2<f32>(cell)+0.5;
                let delta_center = pos-origin;
                if dot(delta_center,delta_center)>max_range*max_range { continue; }
                let sample = vec2<i32>(floor(origin*spacing));
                if any(sample<vec2<i32>(0)) || any(sample>=vec2<i32>(bounds)) { continue; }
                let offset = sin(hash2(cell,u32(control(7u)))*6.2831853+phase)*scatter;
                let d = delta_center-offset;
                let metric=dot(d,d);
                if metric>=best || metric>=pow(size+aa,2.0) { continue; }
                let color = textureLoad(source,sample,0);
                if color.a <= 0.0 { continue; }
                best=metric;
                let coverage=1.0-smoothstep(max(0.0,size-aa),size+aa,sqrt(metric));
                let normal=vec3<f32>(d/size,sqrt(max(0.0,1.0-metric/(size*size))));
                let light=vec3<f32>(-0.4,-0.4,0.8246211);
                let shading=control(2u)*0.01;
                let signed_light=vec3<f32>(light.xy*sign(shading),light.z);
                let diffuse=mix(1.0,0.33+0.67*max(0.0,dot(normal,signed_light)),abs(shading));
                output=vec4<f32>(color.rgb*diffuse,color.a)*coverage;
            }
        }
    }
    textureStore(destination,pixel,mix(input,output,mix_ratio));
}
