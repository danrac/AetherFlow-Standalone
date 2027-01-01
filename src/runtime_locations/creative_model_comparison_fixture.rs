//! Offline comparison admission prototype. No provider or lease call exists.
use super::*;
use std::sync::atomic::AtomicBool;
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum Arm { Current, Gemma }
impl Arm {
    fn tag(self)->&'static str {
        match self { Self::Current=>MODEL, Self::Gemma=>"gemma4:12b" }
    }
    fn policy(self)->(&'static str,u64) {
        match self {
            Self::Current=>("qwen35-creative",12*1024_u64.pow(3)),
            Self::Gemma=>("gemma4-12b-creative",8_021_618_941+2*1024_u64.pow(3)),
        }
    }
}

fn select_profile(store:&Path,arm:Arm,requested_lane:bool,verified_runtime:bool,
                  previous_lease_reaped:bool,cancel:&AtomicBool)->Result<Value,&'static str>{
    if cancel.load(Ordering::Acquire) {return Err("cancelled");}
    if !requested_lane {return Err("not_commissioned");}
    if !verified_runtime {return Err("runtime_unverified");}
    if !previous_lease_reaped {return Err("previous_model_active");}
    if store.canonicalize().ok().as_deref()!=Some(store)||!store.is_dir(){return Err("store_unverified");}
    let spec=model_spec(arm.tag()).map_err(|_|"unsupported_model")?;
    let m=store.join(spec.relative_manifest);
    let expected=enrolled(&spec).map_err(|_|"unsafe_enrolled_manifest")?;
    let verify=|path:&Path,len:u64,hash:&str|{
        if cancel.load(Ordering::Acquire) {return Err("cancelled");}
        let metadata=path.symlink_metadata().map_err(|_|"asset_missing")?;
        if !metadata.is_file()||path.canonicalize().ok().as_deref()!=Some(path){return Err("asset_unverified");}
        if metadata.len()!=len{return Err("asset_size");}
        super::super::verify_download_controlled(path,len,hash,cancel)
            .map_err(|_|if cancel.load(Ordering::Acquire){"cancelled"}else{"asset_integrity"})
    };
    verify(&m,spec.manifest.len() as u64,spec.digest)?;
    let (profile,memory_floor)=arm.policy();
    let layers=expected["layers"].as_array().ok_or("unsafe_enrolled_manifest")?;
    let mut closure=0u64;
    for item in std::iter::once(&expected["config"]).chain(layers){
        let digest=item["digest"].as_str().and_then(|v|v.strip_prefix("sha256:")).ok_or("unsafe_enrolled_manifest")?;
        let bytes=item["size"].as_u64().ok_or("unsafe_enrolled_manifest")?;
        closure=closure.checked_add(bytes).ok_or("unsafe_enrolled_manifest")?;
        verify(&store.join("models/ollama-library/blobs").join(format!("sha256-{digest}")),bytes,digest)?;
    }
    // Metadata only; NOT readiness or memory admission. No paths, HTTP hosts,
    // resource samples or caller-selected policy values escape this gate.
    Ok(json!({"arm":arm.tag(),"profile":profile,"manifestSha256":spec.digest,"closureBytes":closure,
        "memoryFloorBytes":memory_floor,"status":"closure_verified_not_ready"}))
}
#[test]
fn offline_alternate_pin_missing_assets_and_wrong_manifest_do_not_qualify(){
    let store=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-gemma-qualification-{}",uuid::Uuid::new_v4()));
    fs::create_dir(&store).unwrap();
    let c=AtomicBool::new(false);
    let spec=model_spec(Arm::Gemma.tag()).unwrap();
    assert_eq!(Arm::Current.policy(),("qwen35-creative",12*1024_u64.pow(3)));
    assert_eq!(spec.digest,"6114515d63c17436a7c0417d82820ac65ad643e2806c5a3c89cb62846436ed0b");
    let a=enrolled(&spec).unwrap();
    assert_eq!(a["runner"],"llamacpp");
    assert_eq!(a["format"],"gguf");
    let blobs=std::iter::once(&a["config"]).chain(a["layers"].as_array().unwrap());
    assert_eq!(blobs.map(|b|b["size"].as_u64().unwrap()).sum::<u64>(),8_021_618_941);
    assert_eq!(select_profile(&store,Arm::Gemma,false,true,true,&c),Err("not_commissioned"));
    assert_eq!(select_profile(&store,Arm::Gemma,true,false,true,&c),Err("runtime_unverified"));
    assert_eq!(select_profile(&store,Arm::Gemma,true,true,false,&c),Err("previous_model_active"));
    assert_eq!(select_profile(&store,Arm::Gemma,true,true,true,&c),Err("asset_missing"));
    let path=store.join(spec.relative_manifest);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut variant=spec.manifest.to_vec();
    variant[0]=b'x'; fs::write(&path,variant).unwrap();
    assert_eq!(select_profile(&store,Arm::Gemma,true,true,true,&c),Err("asset_integrity"));
    fs::write(&path,spec.manifest).unwrap();
    assert_eq!(select_profile(&store,Arm::Gemma,true,true,true,&c),Err("asset_missing"));
    c.store(true,Ordering::Release);
    assert_eq!(select_profile(&store,Arm::Gemma,true,true,true,&c),Err("cancelled"));
    fs::remove_dir_all(store).unwrap();
}
