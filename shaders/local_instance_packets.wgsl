// First production-ABI local-indexed packet producer.
// Dispatch before project_scene_packets.wgsl and ordered tile bins.
// Only compact raster world xyz + normals are modified. Shared tables,
// UVs, materials, alpha, depth/near clipping flags and all world-space ray
// buffers remain exactly as the existing host produced them.
// Host admits rigid fully-front source meshes, no displacement or mapped
// normal tangent basis until the latter has its own exact contract.
struct Face {
    vertex: vec4<u32>, // xyz local indices; w = imported corner normals
    n0: vec4<f32>, // local raw winding normal, or imported n0
    n1: vec4<f32>,
    n2: vec4<f32>,
}
struct Instance {
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    c0: vec4<f32>, // signed cofactor rows, not plain inverse-transpose
    c1: vec4<f32>,
    c2: vec4<f32>,
    source: vec4<u32>, // source vertex start/count, source face start/count
    output: vec4<u32>, // transformed vertex start, raster face start, reserved
}
@group(0) @binding(0) var<storage,read> local_vertices: array<vec4<f32>>;
@group(0) @binding(1) var<storage,read> local_faces: array<Face>;
@group(0) @binding(2) var<storage,read> instances: array<Instance>;
@group(0) @binding(3) var<storage,read_write> transformed_vertices: array<vec4<f32>>;
@group(0) @binding(4) var<storage,read_write> records: array<u32>;

@compute @workgroup_size(64)
fn transform_local_vertices(@builtin(global_invocation_id) gid:vec3<u32>) {
    if gid.y>=arrayLength(&instances) {return;}
    let i=instances[gid.y];
    if gid.x>=i.source.y {return;}
    let v=local_vertices[i.source.x+gid.x];
    transformed_vertices[i.output.x+gid.x]=vec4<f32>(dot(i.r0,v),dot(i.r1,v),dot(i.r2,v),1.0);
}
fn transform_normal(i:Instance,n:vec3<f32>,imported:bool)->vec3<f32>{
    let w=vec3<f32>(dot(i.c0.xyz,n),dot(i.c1.xyz,n),dot(i.c2.xyz,n));
    // Existing imported corner normal helper normalizes with bounded length.
    // Existing fallback flat face normals are unnormalized cross products.
    if imported {return w/max(length(w),1e-12);}
    return w;
}
fn store_xyz(at:u32,p:vec3<f32>){
    records[at]=bitcast<u32>(p.x);
    records[at+1u]=bitcast<u32>(p.y);
    records[at+2u]=bitcast<u32>(p.z);
}
@compute @workgroup_size(64)
fn gather_local_raster_faces(@builtin(global_invocation_id) gid:vec3<u32>){
    if gid.y>=arrayLength(&instances) {return;}
    let i=instances[gid.y];
    if gid.x>=i.source.w {return;}
    let f=local_faces[i.source.z+gid.x];
    let id=i.output.y+gid.x;
    let start=records[3u];
    if id>=records[start] {return;}
    let base=start+4u+id*112u+4u;
    // Exact compact mapping in gpu_scene.rs append_triangle_tables and
    // scene.wgsl triangle_vector. 3..5 are original world positions;
    // original 6,13,14 map to compact 6,11,12.
    for(var j=0u;j<3u;j++){
        let p=transformed_vertices[i.output.x+f.vertex[j]].xyz;
        store_xyz(base+(3u+j)*4u,p);
    }
    let imported=f.vertex.w!=0u;
    store_xyz(base+6u*4u,transform_normal(i,f.n0.xyz,imported));
    store_xyz(base+11u*4u,transform_normal(i,f.n1.xyz,imported));
    store_xyz(base+12u*4u,transform_normal(i,f.n2.xyz,imported));
}
