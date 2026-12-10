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

fn thread(px:vec2<f32>,across:f32,along:f32,band:f32,shadow:f32,texture:f32,
    cell:vec2<i32>,top:bool) -> vec4<f32> {
    let color=sample_clamped(px);
    let profile=across/max(band,1e-6);
    let cylinder=sqrt(max(0.0,1.0-profile*profile));
    let shade=1.0-shadow*(0.8*(1.0-cylinder)+select(0.5*abs(along),0.0,top));
    var grain=bitcast<u32>(cell.x)*0x9e3779b9u ^ bitcast<u32>(cell.y)*0x85ebca6bu
        ^ u32(clamp((along+0.5)*64.0,0.0,63.0))*0xc2b2ae35u;
    grain=(grain^(grain>>16u))*0x7feb352du;
    let fiber=1.0-texture*0.3*(f32(grain>>8u)/16777216.0);
    return vec4<f32>(color.rgb*(shade*fiber),color.a);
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
    let size=vec2<f32>(control(0u),control(1u));
    let overlap=i32(control(2u));
    let angle=radians(control(3u));
    let center=extent*vec2<f32>(control(4u),control(5u));
    let coverage=control(6u)*0.01;
    if coverage==0.0 || input.a<=0.0 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let c=cos(angle);
    let s=sin(angle);
    let rotate=mat2x2<f32>(vec2<f32>(c,s),vec2<f32>(-s,c));
    let position=transpose(rotate)*(local-center);
    let uv=position/size;
    let cell=vec2<i32>(floor(uv));
    let offset=fract(uv)-0.5;
    let edge=abs(offset);
    let band=coverage*0.5;
    let aa=min(vec2<f32>(0.49),0.5*vec2<f32>(length(basis[0]),length(basis[1]))/size);
    let visible=vec2<f32>(1.0-smoothstep(band-aa.x,band+aa.x,edge.x),
        1.0-smoothstep(band-aa.y,band+aa.y,edge.y));
    let period=overlap*2;
    let interlace=((cell.x+cell.y)%period+period)%period;
    let h_top=interlace<overlap;
    let amount=select(visible.x,visible.y,h_top);
    let opacity=max(visible.x,visible.y);
    if opacity<=0.0 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let shadow=control(7u)*0.01;
    let texture=control(8u)*0.01;
    let h=thread(pixel_f-output_basis*(rotate*vec2<f32>(0.0,offset.y*size.y)),
        offset.y,offset.x,band,shadow,texture,cell,h_top);
    let v=thread(pixel_f-output_basis*(rotate*vec2<f32>(offset.x*size.x,0.0)),
        offset.x,offset.y,band,shadow,texture,cell,!h_top);
    let result=mix(select(h,v,h_top),select(v,h,h_top),amount/opacity);
    let layer_coverage=min(result.a,input.a)/max(result.a,1e-8);
    textureStore(destination,pixel,result*(opacity*layer_coverage));
}
