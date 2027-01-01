//! Explicit local launch; no server is enabled by opening an ordinary project.
use aetherflow_headless::{
    capabilities::dispatch::Grant, creative, mcp::Server, session::Session, storage,
};
fn headless_render_runtime() -> Result<(), Box<dyn std::error::Error>> {
    aetherflow_headless::app_profile::validate_startup()?;
    let args = std::env::args_os().collect::<Vec<_>>();
    aetherflow_headless::plugin_api::initialize_plugin_execution_policy_for_process(&args)
        .map_err(|e| e.to_string())?;
    // Reuse the ordinary native CLI policy/registry. Never enable packages on behalf of a model.
    aetherflow_headless::plugin_api::configure_external_effects_from_user_preferences()
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1).collect::<Vec<_>>();
    // Discover only a current remembered owner connection in this private
    // application profile. Never open Studio or create/extend a grant here.
    if args.first().is_some_and(|arg|arg=="--live-paired"){
        if args.len()!=1{return Err("Unexpected remembered connection arguments".into());}
        let endpoint=aetherflow_headless::capabilities::paired_operator::PairedEndpoint::connect(
            aetherflow_headless::capabilities::paired_operator::Store::profile()?)?;
        let mut server=Server::from_endpoint(Box::new(endpoint),"liveEditor")?;
        server.serve(std::io::stdin().lock(),std::io::stdout().lock())?;
        return Ok(());
    }
    let paired_flag=args.first().and_then(|v|v.to_str()).and_then(|flag|match flag{
        "--live-paired-status"=>Some(("--live-status",1)),
        "--live-paired-request"=>Some(("--live-request",1)),
        "--live-paired-render-png"=>Some(("--live-render-png",1)),
        "--publish-paired-generated-image"=>Some(("--publish-generated-image",4)),
        _=>None
    });
    if let Some((target,count))=paired_flag{
        if args.len()!=count{return Err("Unexpected remembered connection arguments".into());}
        let endpoint=match aetherflow_headless::capabilities::paired_operator::Store::profile().and_then(|s|s.paired_endpoint()){
            Ok(path)=>path,Err(message)=>{
                let error=aetherflow_headless::error("SESSION_CLOSED","pairing",&message);
                let value=serde_json::to_string(&serde_json::json!({"error":error}))?;
                if target=="--live-render-png"{eprintln!("{value}");}else{println!("{value}");}
                std::process::exit(1);
            }
        };
        args[0]=target.into();args.insert(1,endpoint.into_os_string());
    }
    // One typed operator command over the same authenticated, bounded native
    // owner queue. No shell JSON-RPC handshake, model path argument, or grant
    // expansion. Structured host failures remain inspectable on stdout.
    if let [flag,endpoint]=args.as_slice(){
        if flag=="--live-request"||flag=="--live-status"||flag=="--live-render-png" {
            use aetherflow_headless::capabilities::control::{self,Endpoint,Request};
            let result=(||->aetherflow_headless::Result<control::Output>{
                let request=if flag=="--live-status"{Request::Context}else{control::read_live_command(std::io::stdin().lock())?};
                if flag=="--live-render-png"&&!matches!(&request,Request::RenderArtifact{..}|Request::RenderInteractiveArtifact{..}|Request::RenderViewerAuthoredArtifact{..}){
                    return Err(aetherflow_headless::error("INVALID_REQUEST","command","Binary PNG output requires explicit renderArtifact or renderInteractiveArtifact request"));
                }
                let mut remote=aetherflow_headless::capabilities::ipc::Remote::load(std::path::Path::new(endpoint))?;
                remote.execute(&request,&std::sync::atomic::AtomicBool::new(false))
            })();
            match result {
                Ok(mut output) if flag=="--live-render-png"=>{
                    let artifact=output.value.as_object_mut().and_then(|o|o.remove("artifact")).ok_or("Missing native artifact receipt")?;
                    let summary=serde_json::json!({"format":artifact["format"],"byteLength":artifact["byteLength"],"sha256":artifact["sha256"]});
                    let bytes=aetherflow_headless::capabilities::preview_artifact::decode(artifact,&std::sync::atomic::AtomicBool::new(false))?;
                    use std::io::Write;
                    std::io::stdout().lock().write_all(&bytes)?;
                    output.value["artifact"]=summary;
                    eprintln!("{}",serde_json::to_string(&serde_json::json!({"result":output.value}))?);
                },
                Ok(output)=>println!("{}",serde_json::to_string(&serde_json::json!({"result":output}))?),
                Err(error)=>{
                    let message=serde_json::to_string(&serde_json::json!({"error":error}))?;
                    if flag=="--live-render-png"{eprintln!("{message}");}else{println!("{message}");}
                    std::process::exit(1);
                }
            }
            return Ok(());
        }
    }
    // Local generator handoff: obtain the inbox only from the actual
    // authorized live endpoint; no source path argument or generic filesystem scan.
    if let [flag,endpoint,id,name,format]=args.as_slice(){
        if flag=="--publish-generated-image"{
            use aetherflow_headless::capabilities::control::{Endpoint,Request};
            let mut remote=aetherflow_headless::capabilities::ipc::Remote::load(std::path::Path::new(endpoint))?;
            let context=remote.execute(&Request::Context,&std::sync::atomic::AtomicBool::new(false))?.value;
            let directory=context["generatedAssetInbox"]["directory"].as_str().ok_or("No current host-authorized generated image inbox")?;
            let result=aetherflow_headless::capabilities::dispatch::publish_generated_image(std::path::Path::new(directory),id.to_str().ok_or("UUID required")?,name.to_str().ok_or("Display filename required")?,format.to_str().ok_or("Format required")?)?;
            // Bind publisher content witness in the native owner's grant. A
            // later disk manifest rewrite cannot change the registered identity.
            let registered=remote.execute(&Request::RegisterGenerated{
                session:context["sessionId"].as_u64().ok_or("Missing native session")?,
                revision:context["revision"].as_u64().ok_or("Missing native revision")?,
                id:result["id"].as_str().ok_or("Missing published ID")?.to_owned(),
                sha256:result["sha256"].as_str().ok_or("Missing published SHA")?.to_owned()
            },&std::sync::atomic::AtomicBool::new(false))?.value;
            println!("{}",serde_json::to_string(&registered)?);return Ok(());
        }
    }
    let mut server = match args.as_slice() {
        [flag, path] if flag == "--headless-read-only" => {
            headless_render_runtime()?;
            Server::new(Session::new(storage::open(std::path::Path::new(path))?)?)?
        }
        [flag, path] if flag == "--live-compact" => Server::from_endpoint(
            Box::new(aetherflow_headless::capabilities::ipc::Remote::load(std::path::Path::new(path))?),"liveEditor")?.with_compact_presentation(),
        [flag, path] if flag == "--live" => Server::from_endpoint(
            Box::new(aetherflow_headless::capabilities::ipc::Remote::load(
                std::path::Path::new(path),
            )?),
            "liveEditor",
        )?,
        [flag, path] if flag == "--headless-create" || flag == "--headless-create-large-journal" => {
            let extended = flag == "--headless-create-large-journal";
            let path = std::path::PathBuf::from(path);
            let parent = path.parent().ok_or("Output parent required")?;
            if path.exists() || aetherflow_headless::capabilities::operator_launch::canonical_existing(parent,"Output parent").is_err() {
                return Err("Choose a NEW directory in a canonical host-selected parent; existing projects are never overwritten".into());
            }
            headless_render_runtime()?;
            std::fs::create_dir(&path)?;
            let root = path.canonicalize()?;
            let media = root.join("Media");
            std::fs::create_dir(&media)?;
            let mut document=aetherflow_headless::editor::blank();
            let source_ids=creative::import_operator_assets(&mut document,&media)?;
            let session = Session::new(document)?;
            let ids = session
                .document()
                .compositions
                .iter()
                .map(|c| c.id.clone())
                .collect::<Vec<_>>();
            let mut grant = Grant::read_only(&session, &ids)?;
            grant.allow_asset_sources(&session,&source_ids)?;
            grant.allow_creative(
                &session,
                &[],
                creative::Resources::new(&media, creative::system_fonts())?.with_operator_references()?,
                true,
            )?;
            // Only explicit host launch can opt in. No MCP message can
            // extend a grant or split a proposal into partial commits.
            if extended {
                grant.allow_scoped_command_budget(&session, 128)?;
            }
            grant.allow_task_commit(&session)?;
            grant.allow_save_new(&session, root.join("project.afp"))?;
            Server::with_grant(session, grant, "headlessCreative")?
        }
        _ => {
            return Err(
                "usage: afs-mcp --headless-read-only <project> | --headless-create <NEW-directory> | --headless-create-large-journal <NEW-directory> | --live-paired | --live-paired-status | --live-paired-request | --live-paired-render-png | --publish-paired-generated-image <uuid> <displayFilename> <png|jpg|jpeg> | --live <private-endpoint-file> | --live-compact <private-endpoint-file> | --live-status <private-endpoint-file> | --live-request <private-endpoint-file> (one typed JSON request on stdin) | --live-render-png <private-endpoint-file> (renderArtifact JSON stdin, verified PNG stdout, receipt stderr) | --publish-generated-image <private-endpoint-file> <uuid> <displayFilename> <png|jpg|jpeg>"
                    .into(),
            )
        }
    };
    server.serve(std::io::stdin().lock(), std::io::stdout().lock())?;
    Ok(())
}
