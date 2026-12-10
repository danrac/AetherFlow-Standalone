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


const pi: f32 = 3.141592653589793;

struct Eye {
    origin: vec2<i32>,
    size: vec2<i32>,
}

fn eye_at(pixel: vec2<i32>, packing: u32) -> Eye {
    let full = vec2<i32>(i32(params.width), i32(params.height));
    let axis = vec2<i32>(select(0, 1, packing == 2u), select(0, 1, packing == 1u));
    let split = (full / 2) * axis;
    let second = dot(vec2<f32>(pixel), vec2<f32>(axis)) >= f32(split.x + split.y);
    let offset = select(vec2<i32>(0), split, second);
    let size = select(full - split, full * (vec2<i32>(1) - axis) + split,
        !second && (split.x + split.y > 0));
    return Eye(offset, size);
}

fn panorama_tap(p: vec2<i32>, eye: Eye) -> vec4<f32> {
    // Reflect across each pole and rotate longitude 180 degrees on the
    // neighboring hemisphere. Wrapping never crosses into the other eye.
    let period = 2 * eye.size.y;
    let y = (p.y % period + period) % period;
    let across = y >= eye.size.y;
    let x = p.x + select(0, eye.size.x / 2, across);
    let wrapped = (x % eye.size.x + eye.size.x) % eye.size.x;
    return textureLoad(source, eye.origin + vec2<i32>(wrapped, select(y, period - 1 - y, across)), 0);
}

fn direction(uv: vec2<f32>) -> vec3<f32> {
    let lon = (2.0 * uv.x - 1.0) * pi;
    let lat = (0.5 - uv.y) * pi;
    let c = cos(lat);
    return vec3<f32>(sin(lon) * c, sin(lat), cos(lon) * c);
}

fn rotated_sample(d: vec3<f32>, eye: Eye) -> vec4<f32> {
    let lon = atan2(d.x, d.z);
    let lat = asin(clamp(d.y, -1.0, 1.0));
    let xy = vec2<f32>(0.5 + lon / (2.0 * pi), 0.5 - lat / pi) * vec2<f32>(eye.size) - 0.5;
    let p = vec2<i32>(floor(xy));
    let f = fract(xy);
    let a = mix(panorama_tap(p, eye), panorama_tap(p + vec2<i32>(1, 0), eye), f.x);
    let b = mix(panorama_tap(p + vec2<i32>(0, 1), eye), panorama_tap(p + vec2<i32>(1, 1), eye), f.x);
    return mix(a, b, f.y);
}

fn plane_tap(pixel: vec2<i32>,eye:Eye) -> vec4<f32> {
    if any(pixel<vec2<i32>(0)) || any(pixel>=eye.size) { return vec4<f32>(0.0); }
    return textureLoad(source,eye.origin+pixel,0);
}
fn plane_sample(uv:vec2<f32>,eye:Eye) -> vec4<f32> {
    let p=uv*vec2<f32>(eye.size)-0.5;
    let i=vec2<i32>(floor(p));
    let f=fract(p);
    return mix(mix(plane_tap(i,eye),plane_tap(i+vec2<i32>(1,0),eye),f.x),
        mix(plane_tap(i+vec2<i32>(0,1),eye),plane_tap(i+vec2<i32>(1,1),eye),f.x),f.y);
}
fn turn_x(v:vec3<f32>,a:f32)->vec3<f32> {
    return vec3<f32>(v.x,v.y*cos(a)-v.z*sin(a),v.y*sin(a)+v.z*cos(a));
}
fn turn_y(v:vec3<f32>,a:f32)->vec3<f32> {
    return vec3<f32>(v.x*cos(a)+v.z*sin(a),v.y,v.z*cos(a)-v.x*sin(a));
}
fn turn_z(v:vec3<f32>,a:f32)->vec3<f32> {
    return vec3<f32>(v.x*cos(a)-v.y*sin(a),v.x*sin(a)+v.y*cos(a),v.z);
}
fn orient(v:vec3<f32>,a:vec3<f32>)->vec3<f32> {
    return turn_y(turn_x(turn_z(v,a.z),a.x),a.y);
}
fn disorient(v:vec3<f32>,a:vec3<f32>)->vec3<f32> {
    return turn_z(turn_x(turn_y(v,-a.y),-a.x),-a.z);
}
fn face_direction(face:u32,p:vec2<f32>)->vec3<f32> {
    switch face {
        case 0u: {return normalize(vec3<f32>(1.0,-p.y,-p.x));}
        case 1u: {return normalize(vec3<f32>(-1.0,-p.y,p.x));}
        case 2u: {return normalize(vec3<f32>(p.x,1.0,p.y));}
        case 3u: {return normalize(vec3<f32>(p.x,-1.0,-p.y));}
        case 4u: {return normalize(vec3<f32>(p.x,-p.y,1.0));}
        default: {return normalize(vec3<f32>(-p.x,-p.y,-1.0));}
    }
}
fn cube_texcoord(d:vec3<f32>)->vec3<f32> {
    let axis = abs(d);
    if axis.x >= axis.y && axis.x >= axis.z {
        return vec3<f32>(vec2<f32>(select(-d.z,d.z,d.x<0.0),-d.y)/axis.x,select(0.0,1.0,d.x<0.0));
    }
    if axis.y >= axis.z {
        return vec3<f32>(vec2<f32>(d.x,select(d.z,-d.z,d.y<0.0))/axis.y,select(2.0,3.0,d.y<0.0));
    }
    return vec3<f32>(vec2<f32>(select(d.x,-d.x,d.z<0.0),-d.y)/axis.z,select(4.0,5.0,d.z<0.0));
}
fn cube_sample(d:vec3<f32>,eye:Eye)->vec4<f32> {
    let coord = cube_texcoord(d);
    let face = u32(coord.z);
    let index = vec2<i32>(i32(face%3u),i32(face/3u));
    let lo = eye.size * index / vec2<i32>(3,2);
    let hi = eye.size * (index+1) / vec2<i32>(3,2);
    let face_size = hi-lo;
    if any(face_size<=vec2<i32>(0)) {return vec4<f32>(0.0);}
    let texel = clamp((coord.xy*0.5+0.5)*vec2<f32>(face_size)-0.5,vec2<f32>(0.0),vec2<f32>(face_size-1));
    let i=vec2<i32>(floor(texel));
    let n=min(i+1,face_size-1);
    let o=eye.origin+lo;
    let f=fract(texel);
    let a=textureLoad(source,o+i,0);
    let b=textureLoad(source,o+vec2<i32>(n.x,i.y),0);
    let c=textureLoad(source,o+vec2<i32>(i.x,n.y),0);
    let e=textureLoad(source,o+n,0);
    return mix(mix(a,b,f.x),mix(c,e,f.x),f.y);
}
fn dome_direction(p:vec2<f32>,fov:f32)->vec3<f32> {
    let r=length(p);
    let theta=r*fov*0.5;
    let orientation=p/max(r,1e-7);
    return vec3<f32>(orientation.x*sin(theta),-orientation.y*sin(theta),cos(theta));
}
fn lens_direction(p:vec2<f32>,fov:f32,eye:Eye)->vec3<f32> {
    return normalize(vec3<f32>(p.x*tan(fov*0.5),
        -p.y*tan(fov*0.5)*f32(eye.size.y)/f32(eye.size.x),1.0));
}
fn project_direction(world:vec3<f32>,kind:u32,fov:f32,eye:Eye)->vec4<f32> {
    if kind == 0u {return rotated_sample(world,eye);}
    if kind == 1u {return cube_sample(world,eye);}
    if kind == 2u {
        if world.z <= 0.0 {return vec4<f32>(0.0);}
        let scale = tan(fov*0.5)*vec2<f32>(1.0,f32(eye.size.y)/f32(eye.size.x));
        return plane_sample(vec2<f32>(0.5)+vec2<f32>(world.x,-world.y)/(2.0*world.z*scale),eye);
    }
    let radius=acos(clamp(world.z,-1.0,1.0))/(fov*0.5);
    if radius>1.0 {return vec4<f32>(0.0);}
    let radial=vec2<f32>(world.x,-world.y);
    let d=radial/max(length(radial),1e-7);
    let aspect=vec2<f32>(f32(min(eye.size.x,eye.size.y)))/vec2<f32>(eye.size);
    return plane_sample(vec2<f32>(0.5)+0.5*radius*aspect*d,eye);
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let eye = eye_at(pixel, u32(control(0u)));
    let local = pixel - eye.origin;
    let input = textureLoad(source, pixel, 0);
    let src = u32(control(1u));
    let dst = u32(control(2u));
    let angles = radians(vec3<f32>(control(5u),control(6u),control(7u)));
    if src == dst && all(angles == vec3<f32>(0.0)) &&
        (src < 2u || control(3u) == control(4u)) {
        textureStore(destination,pixel,input);
        return;
    }
    let extent = vec2<f32>(eye.size);
    let uv = (vec2<f32>(local)+0.5)/extent;
    let p = uv*2.0-1.0;
    let requested_target_fov=control(4u);
    var target_fov = radians(select(requested_target_fov,min(179.0,requested_target_fov),dst==2u));
    var unit = direction(uv);
    if dst == 1u {
        let bin = min((local*vec2<i32>(3,2)+vec2<i32>(2,1))/eye.size,vec2<i32>(2,1));
        let lo = eye.size * bin / vec2<i32>(3,2);
        let hi = eye.size * (bin+1) / vec2<i32>(3,2);
        let coord = ((vec2<f32>(local-lo)+0.5)/vec2<f32>(max(vec2<i32>(1),hi-lo)))*2.0-1.0;
        unit = face_direction(u32(bin.x+3*bin.y),coord);
    } else if dst == 2u {
        unit = lens_direction(p,target_fov,eye);
    } else if dst == 3u {
        let dome = p*extent/min(extent.x,extent.y);
        if dot(dome,dome)>1.0 {
            textureStore(destination,pixel,vec4<f32>(0.0));
            return;
        }
        unit = dome_direction(dome,target_fov);
    }
    let world = select(orient(unit,angles), disorient(unit,angles), control(8u)>0.5);
    let requested_source_fov=control(3u);
    let source_fov=radians(select(requested_source_fov,min(179.0,requested_source_fov),src==2u));
    textureStore(destination,pixel,project_direction(world,src,source_fov,eye));
}
