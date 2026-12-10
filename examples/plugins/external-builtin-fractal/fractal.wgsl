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

fn square(z:vec2<f32>) -> vec2<f32> { return vec2<f32>(z.x*z.x-z.y*z.y,2.0*z.x*z.y); }

fn iterate(z:vec2<f32>,degree:u32) -> vec2<f32> {
    let z2=square(z);
    if degree==3u { return vec2<f32>(z2.x*z.x-z2.y*z.y,z2.x*z.y+z2.y*z.x); }
    if degree==4u { return square(z2); }
    return z2;
}

fn hue_color(h:f32) -> vec3<f32> {
    return clamp(abs(fract(h+vec3<f32>(0.0,2.0/3.0,1.0/3.0))*6.0-3.0)-1.0,
        vec3<f32>(0.0),vec3<f32>(1.0));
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
    if input.a<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let which=u32(control(0u));
    let degree=u32(control(1u))+2u;
    let julia=which>=4u;
    let inverse=which%2u==1u;
    let m=vec2<f32>(control(2u),control(3u));
    let j=vec2<f32>(control(6u),control(7u));
    let zoom=select(control(4u),control(8u),julia);
    let escape_radius=select(control(5u),control(9u),julia);
    let span=3.5*exp2(-zoom)/extent.x;
    var plane=select(m,j,julia)+(local-extent*0.5)*span;
    if inverse { plane=vec2<f32>(plane.x,-plane.y)/max(1e-12,dot(plane,plane))+vec2<f32>(control(10u),control(11u)); }
    let c=select(plane,m,julia);
    var z=select(select(vec2<f32>(0.0),j,which>=2u),plane,julia);
    var steps=-1.0;
    let limited=escape_radius*escape_radius;
    let max_iterations=u32(control(19u));
    var interior=false;
    if which<2u && degree==2u && escape_radius>=2.0 {
        let dx=c.x-0.25;
        let q=dx*dx+c.y*c.y;
        interior=q*(q+dx)<0.25*c.y*c.y || dot(c+vec2<f32>(1.0,0.0),c+vec2<f32>(1.0,0.0))<0.0625;
    }
    if !interior {
        for (var i=0u;i<max_iterations;i++) {
            z=iterate(z,degree)+c;
            let modulus=dot(z,z);
            if modulus>limited {
                steps=max(0.0,f32(i)+1.0-log(max(1e-9,log(modulus)*0.5/log(escape_radius)))/log(f32(degree)));
                break;
            }
        }
    }
    let inside=steps<0.0;
    let palette=u32(control(14u));
    let hue=control(15u)/360.0;
    let transparency=control(13u)>0.5;
    let overlay=control(12u)>0.5;
    let band=fract(steps/control(16u)+control(17u)/360.0);
    var alpha=input.a;
    var rgb=vec3<f32>(0.0);
    if palette==3u {
        rgb=hue_color(hue);
        alpha=select(0.0,input.a,inside!=transparency);
    } else if inside {
        alpha=select(input.a,0.0,transparency || overlay);
    } else {
        switch palette {
            case 0u: { rgb=mix(vec3<f32>(0.0),hue_color(hue),band*2.0)+max(0.0,band*2.0-1.0)*(1.0-2.0*hue_color(hue)); }
            case 1u: { rgb=hue_color(hue+band); }
            default: { rgb=vec3<f32>(band); }
        }
        if control(18u)>0.5 {
            let edge=1.0-smoothstep(0.0,0.16,abs(fract(steps+0.5)-0.5));
            rgb=mix(rgb,vec3<f32>(1.0),edge*0.4);
        }
    }
    rgb=clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0));
    var output=vec4<f32>(rgb*alpha,alpha);
    if overlay {
        let covered=alpha/max(input.a,1e-8);
        output=vec4<f32>(output.rgb+input.rgb*(1.0-covered),input.a);
    }
    textureStore(destination,pixel,output);
}
