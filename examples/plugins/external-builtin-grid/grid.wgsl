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

fn blend_pattern(input: vec4<f32>, color: vec3<f32>, alpha: f32, mode: u32) -> vec4<f32> {
    if mode==0u { return vec4<f32>(color*alpha*input.a,alpha*input.a); }
    if mode==4u { return input*alpha; }
    if mode==5u { return input*(1.0-alpha); }
    let straight=input.rgb/select(1.0,input.a,input.a>0.0);
    var blended=color;
    if mode==2u { blended=straight+color; }
    if mode==3u { blended=straight*color; }
    let rgb=input.rgb*(1.0-alpha)+alpha*(color*(1.0-input.a)+blended*input.a);
    let out_alpha=alpha+input.a*(1.0-alpha);
    return vec4<f32>(select(rgb,min(rgb,vec3<f32>(out_alpha)),params.hdr==0u),out_alpha);
}

// Exact integer hash, independent of floating point sin precision or time.
fn grid_hash(x: i32, y: i32, seed: u32) -> f32 {
    var h=bitcast<u32>(x)*0x9e3779b9u ^ bitcast<u32>(y)*0x85ebca6bu ^ seed*0xc2b2ae35u;
    h=(h ^ (h >> 16u))*0x7feb352du;
    h=(h ^ (h >> 15u))*0x846ca68bu;
    h=h ^ (h >> 16u);
    return f32(h & 0x00ffffffu)/16777215.0;
}
fn wrap_index(i: i32, period: i32) -> i32 {
    if period<=0 { return i; }
    return ((i%period)+period)%period;
}
fn periodic_noise(uv: vec2<f32>, cells: i32, seed: u32) -> f32 {
    let p=fract(uv)*f32(cells);
    let i=vec2<i32>(floor(p));
    let t=fract(p);
    let f=t*t*(3.0-2.0*t);
    let a=grid_hash(wrap_index(i.x,cells),wrap_index(i.y,cells),seed);
    let b=grid_hash(wrap_index(i.x+1,cells),wrap_index(i.y,cells),seed);
    let c=grid_hash(wrap_index(i.x,cells),wrap_index(i.y+1,cells),seed);
    let d=grid_hash(wrap_index(i.x+1,cells),wrap_index(i.y+1,cells),seed);
    return mix(mix(a,b,f.x),mix(c,d,f.x),f.y);
}
fn fractal_offset(uv: vec2<f32>, seed: u32) -> f32 {
    var amplitude=1.0;
    var cells=i32(control(27u));
    var total=0.0;
    var weight=0.0;
    for(var octave=0u; octave<6u; octave++) {
        if octave>=u32(control(28u)) { break; }
        total += amplitude*(2.0*periodic_noise(uv,cells,seed+octave*137u)-1.0);
        weight += amplitude;
        amplitude *= 0.5;
        cells *= 2;
    }
    return total/max(weight,1.0);
}
fn axis_stroke(phase: f32, period: f32, cells: i32, width: f32, softness: f32, offset: f32, seed: u32) -> f32 {
    if width<=0.0 { return 0.0; }
    // Warp coordinate before nearest-line selection: no discontinuous seams
    // where the selected center changes between neighboring grid cells.
    let warped=phase-offset/period;
    let center=floor(warped+0.5);
    let index=wrap_index(i32(center),cells);
    let opacity=1.0-control(24u)*grid_hash(index,0,seed+19u);
    let thickness=width*(1.0+control(25u)*(2.0*grid_hash(index,1,seed+71u)-1.0));
    let nearest=abs(warped-center)*period;
    return clamp(0.5+(thickness*0.5-nearest)/softness,0.0,1.0)*opacity;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u))+vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u),control(39u));
    let anchor=extent*vec2<f32>(control(0u),control(1u));
    let corner=extent*vec2<f32>(control(3u),control(4u));
    let width=control(5u);
    let mode=u32(control(2u));
    var size=vec2<f32>(width,select(width,control(6u),mode==2u));
    if mode==0u { size=max(vec2<f32>(1.0),abs(corner-anchor)); }
    // Old authored Grid projects take the original arithmetic path exactly.
    // New controls only opt in when they change the visible result.
    let extended=control(16u)<0.5 || control(17u)<0.5 || control(18u)>=0.0 || control(19u)>=0.0 ||
        control(20u)>=0.0 || control(21u)>=0.0 || control(22u)>0.0 || control(23u)>0.0 ||
        control(24u)>0.0 || control(25u)>0.0 || control(26u)>0.0 || control(30u)>0.5 || control(31u)>0.5;
    if extended {
        let counts=vec2<i32>(i32(control(22u)),i32(control(23u)));
        if counts.x>0 { size.x=max(0.001,extent.x/f32(counts.x)); }
        if counts.y>0 { size.y=max(0.001,extent.y/f32(counts.y)); }
        let basis_pixel=max(vec2<f32>(0.001),abs(basis[0])+abs(basis[1]));
        let thickness=vec2<f32>(select(control(9u),control(18u),control(18u)>=0.0),select(control(9u),control(19u),control(19u)>=0.0));
        let softness=max(basis_pixel,vec2<f32>(select(control(7u),control(20u),control(20u)>=0.0),select(control(8u),control(21u),control(21u)>=0.0)));
        let phase=(local-anchor)/size;
        let uv=(local-anchor)/max(extent,vec2<f32>(1.0));
        let seed=u32(control(29u));
        var shift=vec2<f32>(0.0);
        if control(26u)>0.0 {
            shift=min(vec2<f32>(control(26u)),size*0.45)*vec2<f32>(fractal_offset(uv,seed+211u),fractal_offset(uv,seed+997u));
        }
        // Independent scalar fill. The same warped phase determines line
        // centers and adjacent cell boundaries. Width/opacity variation never
        // changes a cell's value. Wrapped integer identities preserve seams.
        if control(31u)>0.5 {
            let cell=vec2<i32>(floor(phase-shift/size));
            let x=wrap_index(cell.x,counts.x);
            let y=wrap_index(cell.y,counts.y);
            let random=grid_hash(x,y,seed+3907u);
            let value=select(random,1.0-random,control(10u)>0.5);
            // Authored endpoints occupy host-remapped words 40–41.
            let a=clamp(control(40u),0.0,1.0);
            let b=clamp(control(41u),0.0,1.0);
            let result=mix(min(a,b),max(a,b),value);
            textureStore(destination,pixel,vec4<f32>(vec3<f32>(result),1.0));
            return;
        }
        var vertical=0.0;
        var horizontal=0.0;
        if control(16u)>0.5 { vertical=axis_stroke(phase.x,size.x,counts.x,thickness.x,softness.x,shift.x,seed+123u); }
        if control(17u)>0.5 { horizontal=axis_stroke(phase.y,size.y,counts.y,thickness.y,softness.y,shift.y,seed+431u); }
        let lines=max(vertical,horizontal);
        let coverage=select(lines,1.0-lines,control(10u)>0.5)*control(14u)*0.01;
        if control(30u)>0.5 {
            textureStore(destination,pixel,vec4<f32>(vec3<f32>(coverage),1.0));
        } else {
            textureStore(destination,pixel,blend_pattern(input,vec3<f32>(control(11u),control(12u),control(13u)),coverage,u32(control(15u))));
        }
        return;
    }
    let phase=(local-anchor)/size;
    let local_pixel=max(vec2<f32>(0.001),abs(basis[0])+abs(basis[1]));
    let feather=max(local_pixel,vec2<f32>(control(7u),control(8u)));
    let nearest=min(fract(phase),1.0-fract(phase))*size;
    let border=control(9u);
    let caps=clamp(0.5+(border*0.5-nearest)/feather,vec2<f32>(0.0),vec2<f32>(1.0));
    let lines=select(0.0,max(caps.x,caps.y),border>0.0);
    let coverage=select(lines,1.0-lines,control(10u)>0.5)*control(14u)*0.01;
    let output=blend_pattern(input,vec3<f32>(control(11u),control(12u),control(13u)),coverage,u32(control(15u)));
    textureStore(destination,pixel,output);
}
