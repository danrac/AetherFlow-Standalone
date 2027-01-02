//! Private bounded native MCP failure diagnostics. Never persist payloads,
//! paths, prompts, bearer secrets, raw messages, labels from the model or media.
use super::Request;
use serde::{Deserialize,Serialize};
use std::{path::{Path,PathBuf},fs,io::Read,sync::Mutex,time::{SystemTime,UNIX_EPOCH}};
const MAX_ROWS:usize=256;
const MAX_BYTES:u64=256*1024;
static WRITER:Mutex<()>=Mutex::new(());
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Record{timestamp_ms:u64,project_tag:String,session_tag:String,source_revision:Option<u64>,operation:String,code:String,reason:String}
pub(super) struct Journal{directory:PathBuf,project_tag:String,session_tag:String}
impl Journal{
    pub(super) fn for_project(project:&str)->Option<Self>{
        let directory=if std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_some(){crate::app_profile::local_test_path("MCP Diagnostics")?}else{crate::crash_report::directory()?.parent()?.join("MCP Diagnostics")};
        Some(Self::new(directory,project))
    }
    pub(super) fn new(directory:PathBuf,project:&str)->Self{let tag=crate::creative_knowledge::content_sha256(project.as_bytes());Self{directory,project_tag:tag[..16].to_owned(),session_tag:uuid::Uuid::new_v4().to_string()}}
    pub(super) fn record(&self,request:&Request,label:&'static str,e:&crate::Error){
        // Only authenticated native requests reach this method. A failed
        // journal file write must never alter or block native tool semantics.
        let code=safe_code(&e.code);
        let reason=match (code,e.path.as_str(),e.message.as_str()){
            ("PERMISSION_DENIED","grant","Native project save/sequence staging includes the whole project; full composition and asset read scope is required")=>"Whole-project read scope incomplete",
            ("PERMISSION_DENIED","save","No host-selected output file")=>"No approved save destination",
            ("PERMISSION_DENIED","grant","Grant was revoked")=>"Project access revoked",
            ("PERMISSION_DENIED","grant","Composition is outside the granted scope")=>"Composition outside approved scope",
            ("CONNECTION_ERROR","ipc","Response not delivered")=>"Native result could not be delivered",
            ("LIMIT_EXCEEDED","ipc","IPC response exceeds bounded transport")=>"Native response exceeds transport bound",
            _=>super::activity::failed(code).1,
        };
        let row=Record{timestamp_ms:SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis().min(u64::MAX as u128) as u64,project_tag:self.project_tag.clone(),session_tag:self.session_tag.clone(),source_revision:source_revision(request),operation:label.into(),code:code.into(),reason:reason.into()};
        let Ok(_guard)=WRITER.lock()else{return;};let _=self.append(row);
    }
    fn append(&self,row:Record)->std::io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        if self.directory.canonicalize()?!=self.directory{return Err(std::io::Error::other("diagnostic directory must be canonical"));}
        #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;fs::set_permissions(&self.directory,fs::Permissions::from_mode(0o700))?;}
        let path=self.directory.join("native-mcp-failures.json");
        let mut rows=read_records(&path).unwrap_or_default();rows.push(row);if rows.len()>MAX_ROWS{rows.drain(..rows.len()-MAX_ROWS);}
        let encoded=serde_json::to_vec(&rows).map_err(std::io::Error::other)?;if encoded.len() as u64>MAX_BYTES{return Err(std::io::Error::other("diagnostic bound"));}
        if path.symlink_metadata().is_ok_and(|m|!m.is_file()){return Err(std::io::Error::other("diagnostic path is not a regular file"));}
        crate::storage::atomic_write(&path,&encoded,crate::storage::Fault::None).map_err(std::io::Error::other)?;
        #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;fs::set_permissions(&path,fs::Permissions::from_mode(0o600))?;}
        Ok(())
    }
}
fn read_records(path:&Path)->std::io::Result<Vec<Record>>{
    if !path.symlink_metadata()?.is_file(){return Err(std::io::Error::other("not regular"));}
    #[cfg(unix)] let file={use std::os::unix::fs::OpenOptionsExt;fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(path)?};
    #[cfg(not(unix))] let file=fs::File::open(path)?;
    if file.metadata()?.len()>MAX_BYTES{return Err(std::io::Error::other("diagnostic bound"));}
    let mut bytes=Vec::new();file.take(MAX_BYTES+1).read_to_end(&mut bytes)?;
    if bytes.len() as u64>MAX_BYTES{return Err(std::io::Error::other("diagnostic bound"));}
    let rows:Vec<Record>=serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;if rows.len()>MAX_ROWS{return Err(std::io::Error::other("diagnostic bound"));}Ok(rows)
}
fn source_revision(r:&Request)->Option<u64>{
    match r{
        Request::Invoke{invocation,..}=>Some(invocation.expected_revision),
        Request::Render{revision,..}|Request::RenderArtifact{revision,..}|Request::RenderInteractive{revision,..}|Request::RenderInteractiveArtifact{revision,..}|Request::RenderViewerAuthored{revision,..}|Request::RenderViewerAuthoredArtifact{revision,..}|Request::RenderInspection{revision,..}|Request::RenderFastReview{revision,..}|Request::ContactSheet{revision,..}|Request::Export{revision,..}|Request::SetFrame{revision,..}|Request::Validate{revision,..}|Request::Commit{revision,..}|Request::CommitQuick{revision,..}|Request::CommitScoped{revision,..}|Request::ImportAuthorized{revision,..}|Request::ImportGenerated{revision,..}|Request::RegisterGenerated{revision,..}|Request::Save{revision,..}|Request::Undo{revision,..}|Request::Activate{revision,..}=>Some(*revision),
        _=>None,
    }
}
fn safe_code(code:&str)->&str{
    match code{
        "ARTWORK_IMPORT"|"ASSET_IO"|"ASSISTANT_UNAVAILABLE"|"ATMOS_CACHE"|"BUSY"|"CACHE_CONFLICT"|"CACHE_ERROR"|"CACHE_INVALIDATED_DURING_RENDER"|"CAMERA_SOLVE_ERROR"|"CANCELLED"|"CAUSTIC_PROTOTYPE_REFUSED"|"CAUSTIC_WATER_REFUSED"|"COMPOSITION_CYCLE"|"CONNECTION_ERROR"|"CPU_REFERENCE_EFFECT_FAILED"|"CREATIVE_SCRIPT_REJECTED"|"CREATIVE_VALIDATION_REQUIRED"|"DEPTH_DOF_PREVIEW_UNSUPPORTED"|"DESIGN_CONFLICT"|"DOCUMENT_ERROR"|"DURABILITY_UNCERTAIN"|"EDIT_BLOCKED"|"EDIT_FAILED"|"EFFECT_PLUGIN_FAILED"|"EFFECT_UNAVAILABLE"|"ENCODER_ERROR"|"ENCODER_TIMEOUT"|"EXISTING_OUTPUT"|"EXPRESSION_ERROR"|"EXTERNAL_CHANGE"|"FFMPEG"|"FRAME_MIX_UNSUPPORTED"|"FRAME_SELECTION_MISMATCH"|"GLB_IMPORT_IO"|"GPU_COMPOSITOR_ERROR"|"GPU_CONTEXT"|"GPU_CONTEXT_MISMATCH"|"GPU_DEPTH_DOF_PREVIEW"|"GPU_DEVICE_ERROR"|"GPU_DISPLAY_ERROR"|"GPU_EFFECT_ERROR"|"GPU_EFFECT_FAILED"|"GPU_EFFECT_LIMIT"|"GPU_EFFECT_PACKAGE"|"GPU_EFFECT_SHADER_INVALID"|"GPU_EFFECT_UNAVAILABLE"|"GPU_ERROR"|"GPU_IMPLEMENTATION_REQUIRED"|"GPU_KEYER_ERROR"|"GPU_MATERIAL_MAP_ERROR"|"GPU_MEDIA_ERROR"|"GPU_MESH_TEXTURE_ERROR"|"GPU_PARTICLE_ERROR"|"GPU_PARTICLE_PACKAGE"|"GPU_PARTICLE_UNAVAILABLE"|"GPU_PICKER_ERROR"|"GPU_PIPELINE_ERROR"|"GPU_READBACK_ERROR"|"GPU_RENDER_BUSY"|"GPU_REQUIRED"|"GPU_RESOURCE_BUDGET"|"GPU_SAMPLE_ACCUM"|"GPU_SCENE_BUFFER_LIMIT"|"GPU_SCENE_ERROR"|"GPU_SCENE_STORAGE_BINDING"|"GPU_SHADER_INVALID"|"GPU_SOURCE_REQUIRED"|"GPU_SOURCE_UNAVAILABLE"|"GPU_TIMING"|"GPU_UNAVAILABLE"|"GPU_UNSUPPORTED"|"GPU_VECTOR_ERROR"|"GPU_WAIT_ERROR"|"GRAPH_CYCLE"|"HDR_SIGNAL_REFUSED"|"HDR_WORKING_PRECISION_REQUIRED"|"HISTORY_RANGE"|"IMAGE_ENCODE"|"INCOMPLETE_GRAPH"|"INVALID_ANIMATION_NODE"|"INVALID_ARGUMENTS"|"INVALID_ARTIFACT"|"INVALID_ASSUMED_INPUT"|"INVALID_CAMERA"|"INVALID_COLLECTION"|"INVALID_COLLECTION_MATERIAL"|"INVALID_COLOR_FINISHING"|"INVALID_DOCUMENT"|"INVALID_EDITORIAL_SOURCE"|"INVALID_EFFECT"|"INVALID_FACE_MATERIAL"|"INVALID_FIELD_LAYER"|"INVALID_FRAME"|"INVALID_GEOMETRY"|"INVALID_GLB"|"INVALID_GRAPH"|"INVALID_GRAPH_DENSITY"|"INVALID_IMAGE"|"INVALID_IMAGE_ROLE"|"INVALID_INSTANCE_MATERIAL"|"INVALID_LAYER_CONTRIBUTION"|"INVALID_LIGHT_COLLECTION"|"INVALID_LIGHT_LINK"|"INVALID_MARKERS"|"INVALID_MATERIAL"|"INVALID_MATERIAL_VARIATION"|"INVALID_MEDIA_FRAME"|"INVALID_MEDIA_SAMPLE"|"INVALID_MODIFIER"|"INVALID_MOGRAPH"|"INVALID_MOGRAPH_CONNECTION"|"INVALID_MOGRAPH_MESH"|"INVALID_MOGRAPH_PATH"|"INVALID_MOGRAPH_RADIAL"|"INVALID_MOGRAPH_SURFACE"|"INVALID_MOGRAPH_TRANSFORM"|"INVALID_NATIVE_PTS"|"INVALID_PARTICLE_BAKE"|"INVALID_PATH"|"INVALID_PROJECT_COLOR"|"INVALID_PROJECT_FOLDERS"|"INVALID_PROPERTY"|"INVALID_RANGE"|"INVALID_REFERENCE"|"INVALID_REQUEST"|"INVALID_RESPONSE"|"INVALID_SCHEMA"|"INVALID_SHADER_PARAMETER"|"INVALID_SHAPE_CONTENTS"|"INVALID_SOURCE_COLOR"|"INVALID_SPATIAL_CURVE"|"INVALID_STOCK_TEMPLATE"|"INVALID_SURFACE_DENSITY"|"INVALID_TANGENT"|"INVALID_TEST_PROFILE"|"INVALID_TEXT"|"INVALID_TIME"|"INVALID_TONE_MAPPING"|"INVALID_TRACK"|"INVALID_TRANSFORM"|"INVALID_VALUE"|"INVALID_WORKFLOW"|"INVALID_WORKFLOW_BRIDGE"|"IO"|"IO_ERROR"|"KNOWLEDGE_ERROR"|"LIMIT_EXCEEDED"|"MASK_TRACKING_ERROR"|"MEDIA_CHANGED"|"MEDIA_CHANGED_DURING_DECODE"|"MEDIA_CHANGED_DURING_READ"|"MEDIA_CHANGED_DURING_RENDER"|"MEDIA_CLEANUP_PENDING"|"MEDIA_ERROR"|"MEDIA_PROTOCOL_ERROR"|"MEDIA_RELINK_ERROR"|"MEDIA_TIMEOUT"|"MISSING_CAMERA"|"MISSING_EFFECT"|"MISSING_EFFECT_PACKAGES"|"MISSING_FEATURE"|"MISSING_FIELD"|"MISSING_INDEX"|"MISSING_MATERIAL"|"MISSING_MEDIA"|"MISSING_OBJECT"|"MISSING_PATH"|"MISSING_REVISION"|"MISSING_SOURCE"|"MISSING_TEXTURE"|"MISSING_TRACK"|"MISSING_UV"|"NATIVE"|"NATIVE_CORRECTION_REQUIRED"|"NATIVE_DECODE"|"NATIVE_IMAGE_PASS"|"NOT_BATCH_ELIGIBLE"|"NO_EFFECTIVE_MOTION"|"NO_REDO"|"NO_STREAM"|"NO_TRANSACTION"|"NO_UNDO"|"OBJ_IMPORT"|"PARTICLE_BAKE"|"PARTICLE_CDF_GPU_ERROR"|"PARTICLE_ERROR"|"PARTICLE_PIXEL_GPU_ERROR"|"PERMISSION_DENIED"|"PLACEMENT_NO_FIT"|"PLUGIN_CONFIGURATION"|"PLUGIN_REGISTRY_ERROR"|"PNG_ERROR"|"PNG_METADATA"|"PROTECTED_PROPERTY"|"PROTOCOL_VERSION"|"QUEUE_FULL"|"QUICK_COMMIT_UNAVAILABLE"|"RAIN_GLASS"|"RAIN_LIMIT"|"RECOVERY_FULL"|"RECOVERY_IO"|"REFERENCE_CHANGED"|"REFERENCE_IO"|"REGION_UNSUPPORTED"|"RENDER_CYCLE"|"RENDER_FAILED"|"RENDER_METADATA"|"RENDER_SUPERSEDED"|"REPORT_ERROR"|"REVISION_CONFLICT"|"REVISION_OVERFLOW"|"ROTO_ERROR"|"SCOPED_COMMIT_UNAVAILABLE"|"SCOPED_EVIDENCE_REQUIRED"|"SCRATCH_DISK_UNAVAILABLE"|"SCRIPT_OUTPUT_LIMIT"|"SCRIPT_PROCESS"|"SCRIPT_PROTOCOL"|"SCRIPT_TIMEOUT"|"SECRET_NAME"|"SESSION_CLOSED"|"SESSION_CONFLICT"|"SHARED_MATERIAL"|"SNAPSHOT_CONFLICT"|"SOURCE_CHANGED"|"SOURCE_TEXT_ERROR"|"SPATIAL_PATH_ERROR"|"STABILIZATION_ERROR"|"STALE_LAYER_CONTRIBUTION"|"STALE_RENDER"|"TEST"|"TEST_ERROR"|"TEST_PARSE"|"TEXT_ASSET_CONFLICT"|"TEXT_ASSET_IO"|"TEXT_GEOMETRY_ERROR"|"TIMEOUT"|"TIME_OUT_OF_RANGE"|"TIME_OVERFLOW"|"TRACKING_ERROR"|"UNKNOWN_CAPABILITY"|"UNKNOWN_OPERATION"|"UNSUPPORTED"|"UNSUPPORTED_BUMP"|"UNSUPPORTED_DIAGNOSTIC"|"UNSUPPORTED_DISPLACEMENT"|"UNSUPPORTED_FEATURE"|"UNSUPPORTED_GEOMETRY"|"UNSUPPORTED_GLB"|"UNSUPPORTED_GPU_SOURCE"|"UNSUPPORTED_GUIDE_LAYER"|"UNSUPPORTED_INTERACTIVE_PREVIEW"|"UNSUPPORTED_LAYER_CONTRIBUTION"|"UNSUPPORTED_MATERIAL"|"UNSUPPORTED_MEDIA_FORMAT"|"UNSUPPORTED_MOGRAPH_SOURCE"|"UNSUPPORTED_MOGRAPH_SOURCE_EFFECT"|"UNSUPPORTED_OUTPUT"|"UNSUPPORTED_OUTPUT_PROFILE"|"UNSUPPORTED_PLATFORM"|"UNSUPPORTED_PROJECT_WORKING_SPACE"|"UNSUPPORTED_PROPERTY"|"UNSUPPORTED_SOURCE"|"UNSUPPORTED_SOURCE_COLOR"|"UNSUPPORTED_SOURCE_PROFILE"|"UNSUPPORTED_VERSION"|"USAGE"|"VIEWER_DEMAND_MISMATCH"|"VISUAL_REVIEW_REQUIRED"|"VOLUME_BVH"|"VOLUME_GPU"|"WAVEFRONT_SCENE_ERROR"|"WORKFLOW_CYCLE"|"WORKFLOW_DEPTH_EXCEEDED"|"WORKFLOW_EVALUATION" =>code,
        _=>"UNCLASSIFIED_FAILURE",
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn bounded_redacted_failure_journal(){
        let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-private-diagnostics-{}",uuid::Uuid::new_v4()));
        let j=Journal::new(root.clone(),"private-project-id");
        let req=Request::Save{session:42,revision:58};
        j.record(&req,"Saving project",&crate::error("PERMISSION_DENIED","grant","Native project save/sequence staging includes the whole project; full composition and asset read scope is required"));
        let p=root.join("native-mcp-failures.json");let records=read_records(&p).unwrap();assert_eq!(records.len(),1);assert_eq!(records[0].source_revision,Some(58));assert_eq!(records[0].reason,"Whole-project read scope incomplete");assert_eq!(records[0].code,"PERMISSION_DENIED");
        for _ in 0..260{j.record(&req,"Saving project",&crate::error("GPU_SCENE_ERROR","/private/path","secret prompt token"));}
        let records=read_records(&p).unwrap();assert_eq!(records.len(),MAX_ROWS);let bytes=fs::read_to_string(&p).unwrap();for secret in ["private-project-id","private/path","secret prompt token"]{assert!(!bytes.contains(secret));}assert!(bytes.len() as u64<=MAX_BYTES);
        let _=fs::remove_dir_all(root);
    }
}
