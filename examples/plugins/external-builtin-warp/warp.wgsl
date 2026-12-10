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

fn sample_or_clear(pos:vec2<f32>) -> vec4<f32> {
    let extent=vec2<f32>(f32(params.width),f32(params.height));
    if any(pos < vec2<f32>(-0.5)) || any(pos >= extent-0.5) { return vec4<f32>(0.0); }
    return bilinear(pos);
}

// Columns 0 and 1 are the analytic Jacobian, column 2 the warped point.
fn forward(p: vec2<f32>, style: u32, bend: f32, distortion: vec2<f32>) -> mat3x2<f32> {
    let u = p.x;
    let v = p.y;
    let pi = 3.141592654;
    let arch = 1.0 - u * u;
    let phase = pi * u;
    let b = 0.5 * bend;
    var q = p;
    var du = vec2<f32>(1.0, 0.0);
    var dv = vec2<f32>(0.0, 1.0);
    switch style {
        case 0u: {
            let skew = 0.3 * bend;
            q = vec2<f32>(u * (1.0 - skew * v), v - bend * arch);
            du = vec2<f32>(1.0 - skew * v, 2.0 * bend * u);
            dv.x = -u * skew;
        }
        case 1u: {
            q.y -= b * arch * (v + 1.0);
            du.y = bend * u * (v + 1.0);
            dv.y -= b * arch;
        }
        case 2u: {
            q.y -= b * arch * (1.0 - v);
            du.y = bend * u * (1.0 - v);
            dv.y += b * arch;
        }
        case 3u: {
            q.y -= bend * arch;
            du.y = 2.0 * bend * u;
        }
        case 4u: {
            let k = 1.0 + bend * arch;
            q.y *= k;
            du.y = -2.0 * bend * u * v;
            dv.y = k;
        }
        case 5u: {
            let k = b * arch * arch;
            q.y += k * (v + 1.0);
            du.y = -2.0 * bend * arch * u * (v + 1.0);
            dv.y += k;
        }
        case 6u: {
            let k = b * arch * arch;
            q.y -= k * (1.0 - v);
            du.y = 2.0 * bend * arch * u * (1.0 - v);
            dv.y += k;
        }
        case 7u: {
            q.y -= b * sin(phase);
            du.y = -b * pi * cos(phase);
        }
        case 8u: {
            let arg = phase + 0.5 * pi * v;
            let slope = -b * pi * cos(arg);
            q.y -= b * sin(arg);
            du.y = slope;
            dv.y += 0.5 * slope;
        }
        case 9u: {
            let k = 1.0 + b * sin(phase);
            q.y *= k;
            du.y = b * pi * v * cos(phase);
            dv.y = k;
        }
        case 10u: {
            q.y -= b * sin(phase * 0.5);
            du.y = -0.5 * b * pi * cos(phase * 0.5);
        }
        case 11u: {
            let radius_squared = dot(p, p);
            let k = 1.0 + bend * max(0.0, 1.0 - radius_squared);
            let slope = select(-2.0 * bend, 0.0, radius_squared >= 1.0);
            q *= k;
            du = vec2<f32>(k, 0.0) + slope * u * p;
            dv = vec2<f32>(0.0, k) + slope * v * p;
        }
        case 12u, 13u: {
            let bx = select(b, -b, style == 13u);
            let k = vec2<f32>(1.0 + bx * (1.0 - v * v), 1.0 + b * arch);
            q *= k;
            du = vec2<f32>(k.x, -bend * u * v);
            dv = vec2<f32>(-2.0 * bx * u * v, k.y);
        }
        default: {
            let r = length(p);
            let angle = bend * pi * max(0.0, 1.0 - r);
            let c = cos(angle);
            let s = sin(angle);
            q = mat2x2<f32>(c, s, -s, c) * p;
            let slope = select(-bend * pi / max(r, 1e-8), 0.0, r >= 1.0);
            let tangent = vec2<f32>(-q.y, q.x) * slope;
            du = vec2<f32>(c, s) + tangent * u;
            dv = vec2<f32>(-s, c) + tangent * v;
        }
    }
    let k = distortion * 0.5;
    let sy = 1.0 + k.y * q.x;
    du.y = du.y * sy + du.x * k.y * q.y;
    dv.y = dv.y * sy + dv.x * k.y * q.y;
    q.y *= sy;
    let sx = 1.0 + k.x * q.y;
    du.x = du.x * sx + du.y * k.x * q.x;
    dv.x = dv.x * sx + dv.y * k.x * q.x;
    q.x *= sx;
    return mat3x2<f32>(du, dv, q);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let strength=control(2u)*0.01;
    let authored_distortion=vec2<f32>(control(4u),control(3u))*0.01;
    if strength==0.0 && all(authored_distortion==vec2<f32>(0.0)) {
        textureStore(destination,pixel,input);
        return;
    }
    let size=vec2<f32>(f32(params.width),f32(params.height));
    let p=(vec2<f32>(pixel)+0.5)*2.0/size-1.0;
    let vertical=control(1u)>0.5;
    let keystone=select(authored_distortion,authored_distortion.yx,vertical);
    let desired=select(p,p.yx,vertical);
    let style=u32(control(0u));
    var guess=desired;
    for (var i=0u;i<8u;i++) {
        let transformed=forward(guess,style,strength,keystone);
        let error=transformed[2]-desired;
        if dot(error,error)<1e-10 { break; }
        let x=transformed[0];
        let y=transformed[1];
        let det=x.x*y.y-x.y*y.x;
        if abs(det)<1e-5 { break; }
        let correction=vec2<f32>(y.y*error.x-y.x*error.y,x.x*error.y-x.y*error.x)/det;
        guess-=clamp(correction,vec2<f32>(-0.75),vec2<f32>(0.75));
    }
    let error=forward(guess,style,strength,keystone)[2]-desired;
    if any(abs(error)>vec2<f32>(0.004)) || any(abs(guess)>vec2<f32>(1.0)) {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let local=select(guess,guess.yx,vertical);
    textureStore(destination,pixel,sample_or_clear((local+1.0)*size*0.5-0.5));
}
