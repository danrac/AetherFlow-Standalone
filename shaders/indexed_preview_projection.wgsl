// Feasibility kernel: immutable indexed world geometry and camera constants.
// Stable 2 slots per source face, no atomic reordering. CPU diagnostic can
// validate, but production consumption must stay on the GPU.
struct Camera {
    row0: vec4<f32>,
    row1: vec4<f32>,
    row2: vec4<f32>,
    canvas: vec4<f32>, // source width/height, focal, projection scale
    offset_near: vec4<f32>, // projection offsets, near camera z, unused
    counts: vec4<u32>, // source vertices, faces, raster width/height
}
struct Fragment {
    s0: vec4<f32>,
    s1: vec4<f32>,
    s2: vec4<f32>,
    w0: vec4<f32>,
    w1: vec4<f32>,
    w2: vec4<f32>,
    bounds: vec4<u32>,
    metadata: vec4<u32>, // valid, source face, clip ordinal, reserved
}
@group(0) @binding(0) var<storage,read> world: array<vec4<f32>>;
@group(0) @binding(1) var<storage,read> faces: array<vec4<u32>>;
@group(0) @binding(2) var<uniform> camera: Camera;
@group(0) @binding(3) var<storage,read_write> camera_vertices: array<vec4<f32>>;
@group(0) @binding(4) var<storage,read_write> raster_fragments: array<Fragment>;

@compute @workgroup_size(64)
fn project_vertices(@builtin(global_invocation_id) gid:vec3<u32>) {
    let i=gid.x;
    if i>=camera.counts.x {return;}
    let p=world[i];
    camera_vertices[i]=vec4<f32>(dot(camera.row0,p),dot(camera.row1,p),dot(camera.row2,p),1.0);
}
fn corner(p:array<vec3<f32>,3>,w:vec3<f32>)->vec3<f32> {
    if w.x==1.0 {return p[0];}
    if w.y==1.0 {return p[1];}
    if w.z==1.0 {return p[2];}
    return p[0]*w.x+p[1]*w.y+p[2]*w.z;
}
fn screen(p:vec3<f32>)->vec4<f32> {
    let z=1.0/(camera.canvas.z-p.z);
    let half_canvas=camera.canvas.xy*0.5;
    let xy=(half_canvas+(p.xy-half_canvas)*camera.canvas.z*z+camera.offset_near.xy)*camera.canvas.w;
    return vec4<f32>(xy,z,0.0);
}
fn empty_fragment(face:u32,part:u32)->Fragment {
    let z=vec4<f32>(0.0);
    return Fragment(z,z,z,z,z,z,vec4<u32>(0u),vec4<u32>(0u,face,part,0u));
}
@compute @workgroup_size(64)
fn clip_faces(@builtin(global_invocation_id) gid:vec3<u32>) {
    let f=gid.x;
    if f>=camera.counts.y {return;}
    let idx=faces[f];
    let p=array<vec3<f32>,3>(camera_vertices[idx.x].xyz,camera_vertices[idx.y].xyz,camera_vertices[idx.z].xyz);
    let inside=array<bool,3>(p[0].z<=camera.offset_near.z,p[1].z<=camera.offset_near.z,p[2].z<=camera.offset_near.z);
    var polygon:array<vec3<f32>,4>;
    var n=0u;
    for(var c=0u;c<3u;c++){
        let prev=(c+2u)%3u;
        if inside[c]!=inside[prev] {
            let t=clamp((camera.offset_near.z-p[prev].z)/(p[c].z-p[prev].z),0.0,1.0);
            var w=vec3<f32>(0.0);
            w[prev]=1.0-t;w[c]=t;
            polygon[n]=w;n++;
        }
        if inside[c] {
            var w=vec3<f32>(0.0);w[c]=1.0;
            polygon[n]=w;n++;
        }
    }
    for(var part=0u;part<2u;part++){
        var out=empty_fragment(f,part);
        if n>=part+3u {
            let w0=polygon[0];let w1=polygon[part+1u];let w2=polygon[part+2u];
            let s0=screen(corner(p,w0));let s1=screen(corner(p,w1));let s2=screen(corner(p,w2));
            let area=(s1.x-s0.x)*(s2.y-s0.y)-(s1.y-s0.y)*(s2.x-s0.x);
            // Retain a conservative one-pixel guard for float-only GPU
            // projection experimentation. The precise renderer stays intact.
            let lo=clamp(floor(min(s0.xy,min(s1.xy,s2.xy)))-vec2<f32>(1.0),vec2<f32>(0.0),vec2<f32>(camera.counts.zw));
            let hi=clamp(ceil(max(s0.xy,max(s1.xy,s2.xy)))+vec2<f32>(1.0),vec2<f32>(0.0),vec2<f32>(camera.counts.zw));
            out=Fragment(s0,s1,s2,vec4<f32>(w0,0.0),vec4<f32>(w1,0.0),vec4<f32>(w2,0.0),vec4<u32>(vec2<u32>(lo),vec2<u32>(hi)),vec4<u32>(select(0u,1u,abs(area)>1e-9 && all(lo<hi)),f,part,0u));
        }
        raster_fragments[f*2u+part]=out;
    }
}
