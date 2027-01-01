//! Offline proof only: no production command/actor/client can call this helper.
//! Future UI must mint consent + an admission only after exact signed
//! scratch review/owner and selected-conversation checks, then route the
//! user-chosen destination through the ordinary save dialog.
use super::design_plan::{Layer,OptionPlan};
use crate::{creative,document::Time,session::{Command,Session},storage};
use std::{fs,path::{Path,PathBuf}};

pub(super) struct ReviewOrigin {session:u64,revision:u64,comp:String}
impl ReviewOrigin {
    pub(super) fn capture(owner:&Session)->Self {
        Self{session:owner.session_id(),revision:owner.revision(),comp:owner.document().composition().id.clone()}
    }
    fn is_current(&self,owner:&Session)->bool{
        self.session==owner.session_id() && self.revision==owner.revision()
            && self.comp==owner.document().composition().id
    }
}

struct PrivateStage(PathBuf);
impl Drop for PrivateStage{
    fn drop(&mut self){
        let _=fs::remove_file(self.0.join("copy.afp"));
        let _=fs::remove_dir(&self.0);
    }
}

pub(super) fn save_editable_detached_copy(
    owner:&Session,origin:&ReviewOrigin,option:&OptionPlan,namespace:&str,
    permitted_root:&Path,user_destination:&Path,
)->Result<(),String>{
    if !origin.is_current(owner){return Err("stale_review".into());}
    if option.flow.is_some() || option.layers.is_empty() || option.layers.len()>8
        || !option.layers.iter().all(|layer|matches!(layer,Layer::Primitive{..})){
        return Err("review_assets_out_of_scope".into());
    }
    let parent=user_destination.parent().ok_or("invalid_destination")?;
    if !user_destination.is_absolute() || !permitted_root.is_absolute()
        || user_destination.extension().and_then(|x|x.to_str())!=Some("afp")
        || permitted_root.canonicalize().ok().as_deref()!=Some(permitted_root)
        || parent.canonicalize().ok().as_deref()!=Some(parent)
        || !parent.starts_with(permitted_root) {
        return Err("invalid_destination".into());
    }
    if !matches!(fs::symlink_metadata(user_destination),Err(e) if e.kind()==std::io::ErrorKind::NotFound){
        return Err("destination_exists".into());
    }
    let path=parent.join(format!(".aetherflow-review-save-{}",uuid::Uuid::new_v4()));
    let mut dir=fs::DirBuilder::new();
    #[cfg(unix)] {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(&path).map_err(|_|"temporary_destination_unavailable")?;
    let stage=PrivateStage(path);
    let mut copy=Session::new(crate::editor::blank()).map_err(|e|e.to_string())?;
    let id=option.composition_id(namespace);
    let make=Command::CreateComposition{id:id.clone(),name:option.label.clone(),
        width:option.size[0],height:option.size[1],
        fps:Time::new(30,1).map_err(|e|e.to_string())?,
        duration:Time::new(i64::from(option.seconds),1).map_err(|e|e.to_string())?};
    copy.apply(copy.revision(),&[make]).map_err(|e|e.to_string())?;
    let resources=creative::Resources::new(&stage.0,Default::default()).map_err(|e|e.to_string())?;
    let ops=option.operations(namespace,&Default::default())?;
    let journal=creative::commands(copy.document(),&id,creative::Operation::Batch{operations:ops},&resources)
        .map_err(|e|e.to_string())?;
    copy.apply(copy.revision(),&journal).map_err(|e|e.to_string())?;
    copy.activate(&id).map_err(|e|e.to_string())?;
    let temp=stage.0.join("copy.afp");
    let mut writer=storage::SaveTarget::new(temp.clone()).map_err(|e|e.to_string())?;
    writer.save(copy.document(),storage::Fault::None).map_err(|e|e.to_string())?;
    writer.verify_saved().map_err(|e|e.to_string())?;
    if !origin.is_current(owner){return Err("stale_review".into());}
    // Same-directory staged, verified serialization; hard-link publication
    // atomically refuses any existing file or symlink, even after recheck.
    fs::hard_link(&temp,user_destination).map_err(|e|if e.kind()==std::io::ErrorKind::AlreadyExists {
        "destination_exists"
    }else{"destination_publish_failed"})?;
    Ok(())
}
