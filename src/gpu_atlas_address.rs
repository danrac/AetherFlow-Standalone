//! Exact wide resident atlas addressing; no texel precision changes.
//! Legacy numeric f32 offsets stay unchanged. Beyond 2^24, encode an
//! integer offset in a finite NORMAL negative f32 lane (not a subnormal,
//! NaN or lossy numeric cast). Only the distinct wide shader decodes it.
//! Width/height and mapping flags are never repurposed.
pub(crate) const LEGACY_LIMIT:usize=1<<24;
// Exact tagged representation can span two separately bounded storage
// pages. Ordinary nonpaged device/working-set capacity remains unchanged.
pub(crate) const MAX_INTEGER_TEXELS:usize=1<<26;
thread_local!{static AUTOMATIC_STAGED_ATLAS:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(crate) fn automatic_staged_atlas_requested()->bool{AUTOMATIC_STAGED_ATLAS.with(|v|v.get())}
pub(crate) fn set_automatic_staged_atlas(value:bool){AUTOMATIC_STAGED_ATLAS.with(|v|v.set(value));}
pub(crate) fn paged_requested()->bool{automatic_staged_atlas_requested()||(std::env::var("AF_EXPERIMENT_STAGE_ATLAS").ok().as_deref()==Some("1")&&std::env::var("AF_EXPERIMENT_PAGED_ATLAS").ok().as_deref()==Some("1"))}
pub(crate) fn paged_capacity(storage:u64,buffer:u64,slots:u32,budget:u64)->Option<usize>{
    if slots<7{return None;} // stock six storage bindings, tail seventh
    let single=storage.min(buffer)/16;
    // Keep at least 1/4 of unchanged transient quota available for producer
    // and scene workspace. Real reservation/admission is stricter below.
    let total=single.checked_mul(2)?.min(budget.checked_mul(3)?/4/16).min(MAX_INTEGER_TEXELS as u64);
    (total>single).then(||total as usize)
}
pub(crate) fn paged_shader_source(mut wide:String)->std::result::Result<String,String>{
    const ANCHOR:&str="fn atlas_vector(index:u32)->vec4<f32>{
    if (data[4]&512u)!=0u { return resident_atlas[index]; }
    return vector(data[5],index);
}";
    if wide.matches(ANCHOR).count()!=1||wide.contains("@binding(8)"){return Err("paged atlas shader anchor or binding collision".into());}
    wide=wide.replacen(ANCHOR,r#"@group(0) @binding(8) var<storage, read> resident_atlas_tail: array<vec4<f32>>;
fn atlas_vector(index:u32)->vec4<f32>{
    if (data[4]&512u)!=0u {
        let boundary=arrayLength(&resident_atlas);
        if index<boundary{return resident_atlas[index];}
        return resident_atlas_tail[index-boundary];
    }
    return vector(data[5],index);
}"#,1);Ok(wide)
}
const TAG:u32=0xbf800000;
// Native automatic exact addressing on capable devices. Diagnostic 0
// retains the old reference route; this never relaxes device/scene quota.
pub(crate) fn requested()->bool{std::env::var("AF_EXPERIMENT_WIDE_ATLAS").ok().as_deref()!=Some("0")}
pub(crate) fn exact_capacity(storage:u64,buffer:u64,budget:u64)->usize{
    // Every actual GPU texel requires a source copy plus atlas storage.
    // This early conservative ceiling is NOT admission: unchanged per-scene
    // working-set ledger additionally counts output/metadata/auxiliary.
    (storage.min(buffer).min(budget/2)/16).min(MAX_INTEGER_TEXELS as u64) as usize
}
pub(crate) fn encode(offset:usize)->f32{
    assert!(offset<=MAX_INTEGER_TEXELS,"atlas address exceeds bounded integer domain");
    if offset<=LEGACY_LIMIT{offset as f32}else{f32::from_bits(TAG+offset as u32)}
}
pub(crate) fn decode(value:f32,wide:bool)->Option<usize>{
    if !value.is_finite(){return None}
    if value>=0.{
        if value.fract()!=0. || value>LEGACY_LIMIT as f32{return None}
        return Some(value as usize)
    }
    if !wide{return None}
    let offset=value.to_bits().checked_sub(TAG)? as usize;
    (offset>LEGACY_LIMIT&&offset<=MAX_INTEGER_TEXELS).then_some(offset)
}
pub(crate) fn dimensions(width:f32,height:f32)->Option<(usize,usize)>{
    if [width,height].iter().all(|v|v.is_finite()&&*v>=1.&&v.fract()==0.&&*v<=LEGACY_LIMIT as f32){
        Some((width as usize,height as usize))
    }else{None}
}
pub(crate) fn reference_fits(offset:f32,width:f32,height:f32,count:usize,wide:bool)->bool{
    let Some(start)=decode(offset,wide)else{return false};
    let Some((w,h))=dimensions(width,height)else{return false};
    w.checked_mul(h).and_then(|n|start.checked_add(n)).is_some_and(|end|end<=count)
}
pub(crate) fn mip_reference_fits(offset:f32,width:f32,height:f32,levels:usize,count:usize,wide:bool)->bool{
    let Some(mut end)=decode(offset,wide)else{return false};
    let Some((mut w,mut h))=dimensions(width,height)else{return false};
    if levels>13{return false}
    for _ in 0..=levels{
        let Some(next)=w.checked_mul(h).and_then(|n|end.checked_add(n))else{return false};
        end=next;w=(w/2).max(1);h=(h/2).max(1);
    }
    end<=count
}
pub(crate) fn shader_source(mut stock:String)->std::result::Result<String,String>{
    const TEXEL:&str="fn texel(info: vec4<f32>, pos: vec2<i32>) -> vec4<f32> {";
    const ADDRESS:&str="return atlas_vector(u32(info.x)+y*u32(info.y)+x);";
    const MIP:&str="result.x+result.y*result.z";
    if [TEXEL,ADDRESS,MIP].iter().any(|a|stock.matches(a).count()!=1){
        return Err("wide atlas shader anchor changed".into())
    }
    let helpers=r#"
fn exact_atlas_offset(value:f32)->u32 {
    if value<0.0 {return bitcast<u32>(value)-0xbf800000u;}
    return u32(value);
}
fn exact_atlas_encoding(offset:u32)->f32 {
    if offset<=16777216u {return f32(offset);}
    return bitcast<f32>(0xbf800000u+offset);
}
"#;
    stock=stock.replacen(TEXEL,&format!("{helpers}{TEXEL}"),1);
    stock=stock.replacen(ADDRESS,"return atlas_vector(exact_atlas_offset(info.x)+y*u32(info.y)+x);",1);
    stock=stock.replacen(MIP,"exact_atlas_encoding(exact_atlas_offset(result.x)+u32(result.y)*u32(result.z))",1);
    Ok(stock)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn exact_all_legacy_boundary_and_adversarial_large_addresses(){
        for x in [0,1,255,LEGACY_LIMIT-1,LEGACY_LIMIT,LEGACY_LIMIT+1,LEGACY_LIMIT+2,LEGACY_LIMIT+3,MAX_INTEGER_TEXELS-1,MAX_INTEGER_TEXELS]{
            let v=encode(x);assert!(v.is_normal()||x==0);assert_eq!(decode(v,true),Some(x));
            if x<=LEGACY_LIMIT{assert_eq!(v.to_bits(),(x as f32).to_bits());assert_eq!(decode(v,false),Some(x));}
            else{assert!(v<0.);assert_eq!(decode(v,false),None);}
        }
        for x in LEGACY_LIMIT-64..LEGACY_LIMIT+1024{assert_eq!(decode(encode(x),true),Some(x));}
        assert_ne!(encode(LEGACY_LIMIT+1).to_bits(),encode(LEGACY_LIMIT+2).to_bits());
        for v in [f32::NAN,f32::INFINITY,f32::NEG_INFINITY,-1.,-2.,-3.,-10000.,0.5,-0.5,33554432.]{
            assert_eq!(decode(v,true),None,"invalid offset {v}");
        }
    }
    #[test]
    fn checked_physical_and_transient_caps_no_override(){
        let m=1024*1024;
        assert_eq!(exact_capacity(512*m,512*m,1024*m),1<<25);
        assert_eq!(paged_capacity(512*m,512*m,8,1024*m),Some(768*1024*1024/16));
        assert_eq!(paged_capacity(512*m,512*m,6,1024*m),None);
        assert_eq!(exact_capacity(256*m,512*m,1024*m),LEGACY_LIMIT);
        assert_eq!(exact_capacity(512*m,192*m,1024*m),192*1024*1024/16);
        assert_eq!(exact_capacity(512*m,512*m,600*m),300*1024*1024/16);
    }
    #[test]
    fn crossing_old_boundary_mips_and_out_of_range_are_exact(){
        let at=LEGACY_LIMIT-3;let count=LEGACY_LIMIT+2;
        assert!(reference_fits(encode(at),2.,2.,count,true));assert!(!reference_fits(encode(at),2.,2.,count-2,true));
        // 2x2 followed by 1x1 is exactly at count; last mip starts above
        // legacy boundary and therefore must use integer encoding.
        assert_eq!(decode(encode(at+4),true),Some(LEGACY_LIMIT+1));
        assert!(mip_reference_fits(encode(at),2.,2.,1,count,true));
        assert!(!mip_reference_fits(encode(at),2.,2.,1,count-1,true));
        assert!(!mip_reference_fits(encode(at),2.,2.,14,count,true));
        assert!(!reference_fits(encode(MAX_INTEGER_TEXELS),1.,1.,MAX_INTEGER_TEXELS,true));
        assert!(!reference_fits(encode(LEGACY_LIMIT+1),1.,1.,count,false));
        assert!(!reference_fits(encode(at),f32::NAN,1.,count,true));
    }
    #[test]
    fn both_native_shader_variants_parse_same_sampling_except_integer_address(){
        for source in [include_str!("../shaders/scene.wgsl"),include_str!("../shaders/scene_sss_maps.wgsl"),include_str!("../shaders/scene_residual_bump.wgsl"),include_str!("../shaders/scene_sss_maps_residual_bump.wgsl")]{
            let changed=shader_source(source.into()).unwrap();
            assert!(changed.contains("exact_atlas_offset(info.x)+y*u32(info.y)+x"));
            assert!(changed.contains("exact_atlas_encoding(exact_atlas_offset(result.x)+u32(result.y)*u32(result.z))"));
            let m=wgpu::naga::front::wgsl::parse_str(&changed).unwrap();
            wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),wgpu::naga::valid::Capabilities::all()).validate(&m).unwrap();
            let paged=paged_shader_source(changed).unwrap();assert!(paged.contains("resident_atlas_tail[index-boundary]"));
            let m=wgpu::naga::front::wgsl::parse_str(&paged).unwrap();
            wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),wgpu::naga::valid::Capabilities::all()).validate(&m).unwrap();
        }
    }
}
