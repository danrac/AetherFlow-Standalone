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

fn noise(cell:vec2<i32>,salt:u32)->f32 {
    let p=bitcast<vec2<u32>>(cell);
    var h=p.x*0x9e3779b1u ^ p.y*0x85ebca77u ^ salt;
    h=(h^(h>>16u))*0x7feb352du;
    h=(h^(h>>15u))*0x846ca68bu;
    return f32((h^(h>>16u))>>8u)*(1.0/16777216.0);
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
    if gid.x>=params.width || gid.y>=params.height {return;}
    let pixel=vec2<i32>(gid.xy);
    let original=textureLoad(source,pixel,0);
    let under=select(vec4<f32>(0.0),original,control(12u)>0.5);
    let length_px=control(0u);
    let density=control(2u);
    if length_px<=0.0 || density<=0.0 || control(3u)<=0.0{
        textureStore(destination,pixel,under);
        return;
    }
    let spacing=max(1.0,17.0/sqrt(density));
    let q=(vec2<f32>(pixel)+0.5)/spacing;
    let seed=u32(control(9u));
    let base=vec2<i32>(floor(q));
    let radius=clamp(control(1u)*0.5,0.05,5.0);
    let lean=control(4u);
    let count=min(24,i32(ceil(length_px/spacing))+1);
    let color=vec3<f32>(control(6u),control(7u),control(8u));
    var coverage=0.0;
    var best=vec3<f32>(0.0);
    for(var y=0;y<count;y+=1){
        let row=base.y+y;
        let row_center=f32(row)+0.5;
        let max_reach=min(f32(y)+1.0,length_px/spacing)*abs(lean);
        let offset=i32(round(select(-max_reach,max_reach,lean<0.0)*0.5));
        for(var x=-2;x<=2;x+=1){
            let cell=vec2<i32>(base.x+x+offset,row);
            // Root jitter stays in [0.18, 0.82] of the cell. Lean has one sign
            // along the entire strand, and cannot exceed the vertical distance
            // to its root multiplied by abs(lean).
            let max_root_delta=min(length_px,max(0.0,(row_center+0.32-q.y)*spacing));
            let lean_bound=lean*max_root_delta;
            let min_x=f32(cell.x)+0.18+(min(0.0,lean_bound)-radius-0.5)/spacing;
            let max_x=f32(cell.x)+0.82+(max(0.0,lean_bound)+radius+0.5)/spacing;
            if q.x<min_x-1e-4 || q.x>max_x+1e-4 {continue;}
            let random=noise(cell,seed);
            let root=(vec2<f32>(f32(cell.x)+0.18+random*0.64,
                row_center+(noise(cell,seed^0x821u)-0.5)*0.64))*spacing;
            let root_px=vec2<i32>(floor(root));
            if any(root_px<vec2<i32>(0)) || any(root_px>=vec2<i32>(i32(params.width),i32(params.height))) {continue;}
            let height=length_px*mix(0.4,1.0,noise(cell,seed^0x143u));
            let d=vec2<f32>(pixel)+0.5-root;
            let progress=-d.y/max(height,1e-5);
            if progress<0.0 || progress>1.0 {continue;}
            let warp=height*lean*progress*progress;
            let distance=abs(d.x-warp);
            let width_radius=radius*(1.0-progress*0.85);
            if distance>=width_radius+0.5 {continue;}
            let source_color=textureLoad(source,root_px,0);
            if source_color.a<=0.0{continue;}
            let alpha=(1.0-smoothstep(max(0.0,width_radius-0.5),width_radius+0.5,distance))
                *source_color.a*control(3u)*0.01;
            if alpha>coverage {
                coverage=alpha;
                let tint=mix(color,source_color.rgb/source_color.a,control(5u)*0.01);
                let sheen=0.45+0.55*max(0.0,cos(radians(control(10u)))*(1.0-progress*progress));
                best=tint*sheen*control(11u)*0.01;
            }
        }
    }
    if params.hdr==0u{best=clamp(best,vec3<f32>(0.0),vec3<f32>(1.0));}
    textureStore(destination,pixel,vec4<f32>(best*coverage,coverage)+under*(1.0-coverage));
}
