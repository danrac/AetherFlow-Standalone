// Independent AetherFlow native wavefront entrypoints. Reuse native ray/BSDF/lighting
// functions above verbatim. No imported third-party code or alternate samples.
// Original ray count and canonical per-visible-state accumulation are preserved.
struct GIProbeState {
    state_info:vec4<u32>, // base, original GI count, valid flag, spare
    point_ior:vec4<f32>,
    normal:vec4<f32>,
    view:vec4<f32>,
    geometric:vec4<f32>,
    color_metal:vec4<f32>,
    expected:vec4<f32>,
}
struct GIProbeRay {
    weight:vec4<f32>, // w is original add predicate
    radiance:vec4<f32>,
}
@group(0) @binding(8) var<storage,read_write> gi_probe_states:array<GIProbeState>;
@group(0) @binding(9) var<storage,read_write> gi_probe_rays:array<GIProbeRay>;
@group(0) @binding(10) var<storage,read_write> gi_probe_sums:array<vec4<f32>>;
@group(0) @binding(11) var<uniform> gi_probe_dims:vec4<u32>; // state count, ray stride

// Exact serial GI reference for the captured original shading state, separate
// timing from primary raster/material work. No approximated centroid.
@compute @workgroup_size(64)
fn gi_probe_serial(@builtin(global_invocation_id) invocation:vec3<u32>){
    let index=invocation.x;
    if index>=gi_probe_dims.x{return;}
    let s=gi_probe_states[index];
    var result=vec3<f32>(0.0);
    if s.state_info.z==1u{
        result=indirect_diffuse_directional(s.state_info.x,s.point_ior.xyz,s.normal.xyz,s.view.xyz,s.geometric.xyz,s.color_metal.xyz,s.color_metal.w,s.point_ior.w,s.state_info.y);
    }
    gi_probe_sums[index*2u]=vec4<f32>(result,f32(s.state_info.z));
}

// One invocation per original ray index; output explicit disjoint slots.
// Preserve separate weight and radiance, not a rounded intermediate product,
// so canonical gather repeats the source weight*rayRadiance + incident form.
@compute @workgroup_size(64)
fn gi_probe_ray(@builtin(global_invocation_id) invocation:vec3<u32>){
    let task=invocation.x;let stride=gi_probe_dims.y;
    if task>=gi_probe_dims.x*stride{return;}
    let index=task/stride;let i=task%stride;
    let s=gi_probe_states[index];
    var result=GIProbeRay();
    if s.state_info.z==1u && i<s.state_info.y{
        let base=s.state_info.x;let point=s.point_ior.xyz;let n=s.normal.xyz;let view=s.view.xyz;let geo=s.geometric.xyz;
        let axis=select(vec3<f32>(0.0,0.0,1.0),vec3<f32>(0.0,1.0,0.0),abs(n.z)>0.9);
        let t=unit(cross(axis,n));let b=cross(n,t);let phase=ao_phase(point);
        var u=(f32(i)+0.5)/f32(s.state_info.y);
        if (u32(triangle_vector(base,57u).w)&2u)!=0u {u=diffuse_nested_u(point,i);}
        let phi=phase+2.3999632297*f32(i);
        let outgoing=n*sqrt(1.0-u)+sqrt(u)*(t*cos(phi)+b*sin(phi));
        if dot(outgoing,geo)>0.0{
            let weight=directional_diffuse_weight(s.color_metal.xyz,n,view,outgoing,s.color_metal.w,s.point_ior.w,true);
            if any(weight>vec3<f32>(0.0)){
                result.weight=vec4<f32>(weight,1.0);
                result.radiance=trace_lit_path(base,point+geo*0.01,outgoing,diffuse_depth(base),i);
            }
        }
    }
    gi_probe_rays[task]=result;
}

// Original accumulation order; no parallel tree reduction or atomics.
// Rejected directions skip the add exactly as stock. Misses still contribute
// zero via an originally accepted weighted path, matching stock semantics.
@compute @workgroup_size(64)
fn gi_probe_gather(@builtin(global_invocation_id) invocation:vec3<u32>){
    let index=invocation.x;
    if index>=gi_probe_dims.x{return;}
    let s=gi_probe_states[index];
    var incident=vec3<f32>(0.0);
    if s.state_info.z==1u{
        for(var i=0u;i<s.state_info.y;i++){
            let r=gi_probe_rays[index*gi_probe_dims.y+i];
            if r.weight.w>0.0{incident+=r.weight.xyz*r.radiance.xyz;}
        }
        incident/=f32(s.state_info.y);
    }
    gi_probe_sums[index*2u+1u]=vec4<f32>(incident,f32(s.state_info.z));
}


// Metadata for one completed local chunk. One tiny record per chunk;
// full output remains resident, host reads metadata once before filtering.
@group(0) @binding(12) var<storage,read_write> gi_probe_validation:array<vec4<u32>>;
@compute @workgroup_size(1)
fn gi_probe_validate(@builtin(global_invocation_id) invocation:vec3<u32>){
    if invocation.x!=0u{return;}
    var active_count=0u;var used=0u;var skipped=0u;var paths=0u;
    for(var i=0u;i<gi_probe_dims.x;i++){
        let info=gi_probe_states[i].state_info;
        if info.z==1u{
            active_count+=1u;
            if (info.w&1u)!=0u{used+=1u;}
            paths+=info.y;
        }
        skipped+=info.w>>1u;
    }
    gi_probe_validation[gi_probe_dims.z]=vec4<u32>(active_count,used,skipped,paths);
}
