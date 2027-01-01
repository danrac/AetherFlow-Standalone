//! Generate a separate opt-in native shading variant. Default legacy/SSS
//! shader source and pipeline are untouched until the host explicitly admits
//! a caustic plan. No effect on normal scenes or persisted settings.
pub fn source(stock:&str)->Result<String,&'static str>{
    let at=stock.find("@compute @workgroup_size(8,8)").ok_or("native primary shader anchor missing")?;
    let (head,main)=stock.split_at(at);
    let direct="                let transport=shadow_transport(point,v,settings);";
    let diffuse="            if medium_id>=65536u {rgb+=scattered;}";
    if main.matches(direct).count()!=1||main.matches(diffuse).count()!=1{return Err("native caustic receiver shader anchors changed");}
    let main=main.replacen(direct,&format!("                if caustic_replaces_direct(base,point,index){{continue;}}\n{direct}"),1)
        .replacen(diffuse,&format!("            rgb+=caustic_diffuse(base,point,color,n,view,model,receiver);\n{diffuse}"),1);
    Ok([head,&main,include_str!("../shaders/caustics_forward.wgsl")].concat())
}

pub fn water_source(stock:&str)->Result<String,&'static str>{
    let mut s=source(stock)?;
    let a=s.find("@compute @workgroup_size(64)\nfn caustic_emit").ok_or("water emitter anchor")?;
    let b=s[a..].find("// Native primary shader world points").map(|v|v+a).ok_or("water emitter end")?;
    s.replace_range(a..b,"");
    let a=s.find("fn caustic_replaces_direct(").ok_or("water direct anchor")?;
    let b=s[a..].find("fn caustic_diffuse(").map(|v|v+a).ok_or("water direct end")?;
    s.replace_range(a..b,"");
    s.push_str(include_str!("../shaders/caustics_open_water.wgsl"));
    Ok(s)
}

/// Replace only experimental water photon/gather entrypoints; native default
/// source remains the signed stock shader.
pub fn water_multi_source(stock:&str)->Result<String,&'static str>{
    let mut s=water_source(stock)?;
    let a=s.find("fn caustic_diffuse(").ok_or("multi receiver gather anchor")?;
    let b=s[a..].find("@group(0) @binding(10)").map(|v|a+v).ok_or("water data binding anchor")?;
    s.replace_range(a..b,"");
    let a=s.find("@compute @workgroup_size(64)\nfn caustic_emit").ok_or("multi emitter anchor")?;
    s.truncate(a);
    s.push_str(include_str!("../shaders/caustics_water_multi.wgsl"));
    Ok(s)
}

/// Actual air-to-water camera-ray path. Inject the receiver chart illumination
/// into the real secondary hit shader and replace only selected open-water
/// transmission; no 2D screen overlay and no change to stock/closed glass.
pub fn water_multi_camera_source(stock:&str)->Result<String,&'static str>{
    let mut s=water_multi_source(stock)?;
    let a=s.find("fn lit_vertex(").ok_or("native secondary shading anchor")?;
    let b=s[a..].find("// One continuation per vertex").map(|i|a+i).ok_or("native secondary shading end")?;
    let before=&s[a..b];
    let lights="        let v=triangle_vector(base,24u+i*3u);";
    let end="    if shell>=65536u {rgb+=scattered;}";
    if before.matches(lights).count()!=1||before.matches(end).count()!=1{return Err("native secondary caustic anchors changed");}
    let patched=before.replacen(lights,&format!("        if water_secondary_replaces_direct(hit,secondary_point,i){{continue;}}\n{lights}"),1)
        .replacen(end,&format!("    rgb+=water_secondary_diffuse(hit,secondary_point,color,hit_normal,hit_view,params,pbr,receiver);\n{end}"),1);
    s.replace_range(a..b,&patched);
    let primary="            if transmission>0.0 && triangle_vector(base,71u).y>0.0 {";
    if s.matches(primary).count()!=1{return Err("native primary open-water transmission anchor changed");}
    // Each actual water primary triangle has been certified against the
    // same optical BVH (world coordinates + vertex normals). Skip redundant
    // interface re-intersection and fully replaced diffuse shading, but keep
    // actual stock depth order, spatial coverage and both Fresnel rays.
    let early="            let geometric_normal=select(face_normal,-face_normal,dot(face_normal,view)<0.0);";
    if s.matches(early).count()!=1{return Err("native water winner anchor changed");}
    s=s.replacen(early,&format!("{early}\n            if triangle_vector(base,69u).w==1.0 && triangle_vector(base,71u).y==0.0{{let traced=water_camera_raster_radiance(base,point,view,geometric_normal,n);if traced.w>0.0{{depth=legacy_z;result=vec4<f32>(traced.rgb*rgba.a,rgba.a);winning_spec=vec4<f32>(0.0);winning_guide=vec4<u32>(0u);continue;}}}}"),1);
    s=s.replacen(primary,&format!("            var water_camera=vec4<f32>(0.0);\n            if transmission>0.0 && triangle_vector(base,71u).y==0.0{{water_camera=water_camera_radiance(base,point,view);}}\n            if water_camera.w>0.0{{rgb=mix(rgb,water_camera.rgb,transmission);}}else {primary}"),1);
    // One deterministic sample in every original emitter cell, not fewer
    // paths. Break the coherent lattice alias without temporal flicker.
    let emitter="let uv=(vec2<f32>(f32(i%g),f32(i/g))+vec2<f32>(0.5))/f32(g);";
    if s.matches(emitter).count()!=1{return Err("native water emitter anchor changed");}
    s=s.replacen(emitter,"let jitter=vec2<f32>(f32(diffuse_hash(i^0x9e3779b9u)>>8u),f32(diffuse_hash(i^0x85ebca6bu)>>8u))*(1.0/16777216.0);let uv=(vec2<f32>(f32(i%g),f32(i/g))+jitter)/f32(g);",1);
    s.push_str(include_str!("../shaders/caustics_water_camera.wgsl"));Ok(s)
}
