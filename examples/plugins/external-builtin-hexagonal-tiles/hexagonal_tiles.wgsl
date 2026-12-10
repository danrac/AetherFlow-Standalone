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

fn bilinear(pos: vec2<f32>) -> vec4<f32> {
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let p=clamp(pos,vec2<f32>(0.0),vec2<f32>(hi));
    let i=vec2<i32>(floor(p));
    let j=min(i+vec2<i32>(1),hi);
    let f=fract(p);
    let a=mix(textureLoad(source,i,0),textureLoad(source,vec2<i32>(j.x,i.y),0),f.x);
    let b=mix(textureLoad(source,vec2<i32>(i.x,j.y),0),textureLoad(source,j,0),f.x);
    return mix(a,b,f.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let size=vec2<f32>(f32(params.width),f32(params.height));
    let center=vec2<f32>(control(1u),control(2u))*size-0.5;
    let origin=select(center,size*0.5-0.5,control(3u)>0.5);
    let point=vec2<f32>(pixel);
    let smear=control(5u)*0.01;
    if smear>=1.0 { textureStore(destination,pixel,input); return; }
    let radius=max(0.5,control(0u));
    let angle=radians(control(4u));
    let c=cos(angle);
    let s=sin(angle);
    let into_grid=mat2x2<f32>(c,-s,s,c);
    let from_grid=transpose(into_grid);
    let local=into_grid*(point-origin);
    let basis_radius=local/radius;
    let q=0.5773502692*basis_radius.x-basis_radius.y/3.0;
    let r=2.0*basis_radius.y/3.0;
    let coord=vec3<f32>(q,-q-r,r);
    var cell=round(coord);
    let delta=abs(cell-coord);
    if delta.x>delta.y && delta.x>delta.z { cell.x=-cell.y-cell.z; }
    else if delta.y>delta.z { cell.y=-cell.x-cell.z; }
    else { cell.z=-cell.x-cell.y; }
    let grid_center=vec2<f32>(1.7320508076*(cell.x+cell.z*0.5),1.5*cell.z)*radius;
    var offset=local-grid_center;
    let mode=u32(control(6u));
    if (abs(i32(cell.x+cell.z))%2)==1 {
        if mode==1u { offset.x=-offset.x; }
        if mode==2u { offset=-offset; }
    }
    textureStore(destination,pixel,bilinear(mix(center+from_grid*offset,point,smear)));
}
