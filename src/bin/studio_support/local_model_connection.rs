//! Optional local runtime inventory and project-scoped assistant setup. No
//! provider is launched, installed, configured globally, or sent project data.
use std::{io::{Read,Write},net::{Ipv4Addr,SocketAddr,SocketAddrV4,TcpStream},path::{Path,PathBuf},sync::mpsc,time::{Duration,Instant}};
const LIMIT:usize=1024*1024;
const DEADLINE:Duration=Duration::from_secs(3);
pub const OPENAI_COMPATIBLE_URL:&str="http://127.0.0.1:11434/v1";
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Model{pub name:String,pub bytes:Option<u64>}
#[derive(Debug)]
pub struct Inventory{pub models:Result<Vec<Model>,String>,pub qwen_code:bool}
#[derive(Default)]
pub struct Setup{session:Option<u64>,pending:Option<mpsc::Receiver<Inventory>>,pub inventory:Option<Inventory>,pub selected:Option<String>,#[cfg(test)] pub test_address:Option<SocketAddr>}
impl Setup{
 pub fn scope(&mut self,session:u64){if self.session!=Some(session){*self=Self{session:Some(session),..Default::default()};}}
 pub fn pending(&self)->bool{self.pending.is_some()}
 pub fn refresh(&mut self){if self.pending.is_some(){return}let(tx,rx)=mpsc::sync_channel(1);self.pending=Some(rx);let address=SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST,11434));#[cfg(test)] let address=self.test_address.unwrap_or(address);std::thread::spawn(move||{let _=tx.send(Inventory{models:query_models(address),qwen_code:installed_qwen()});});}
 pub fn poll(&mut self){if let Some(rx)=self.pending.as_ref(){match rx.try_recv(){Ok(v)=>{let old=self.selected.take();self.selected=v.models.as_ref().ok().and_then(|models|old.filter(|n|models.iter().any(|m|&m.name==n)).or_else(||models.first().map(|m|m.name.clone())));self.inventory=Some(v);self.pending=None;},Err(mpsc::TryRecvError::Disconnected)=>{self.pending=None;self.inventory=Some(Inventory{models:Err("Could not check local models.".into()),qwen_code:false});},Err(mpsc::TryRecvError::Empty)=>{}}}}
}
fn installed_qwen()->bool{
 let Some(path)=std::env::var_os("PATH") else{return false};
 // No executable runs and no shell expands a user-selected model name.
 std::env::split_paths(&path).take(64).filter(|p|p.is_absolute()).any(|p|{
  let path=p.join(if cfg!(windows){"qwen.cmd"}else{"qwen"});
  path.metadata().is_ok_and(|m|{#[cfg(unix)]{use std::os::unix::fs::PermissionsExt;m.is_file()&&m.permissions().mode()&0o111!=0}#[cfg(not(unix))]{m.is_file()}})
 })
}
fn query_models(address:SocketAddr)->Result<Vec<Model>,String>{
 // This internal helper is tested using a private loopback server. Production
 // always supplies the constant IPv4 loopback Ollama port, never an artist- or
 // model-selected address and never a proxy/DNS lookup.
 if !address.ip().is_loopback(){return Err("Local runtime address required.".into())}
 let error=||"Local Ollama is unavailable. Start your installed runtime, then check again.".to_string();
 let mut stream=TcpStream::connect_timeout(&address,Duration::from_millis(800)).map_err(|_|error())?;
 stream.set_write_timeout(Some(Duration::from_millis(800))).map_err(|_|error())?;
 // HTTP/1.0 requests a close-delimited response, avoiding chunk framing and
 // persistent sockets. Never follow redirects or read arbitrary files.
 stream.write_all(b"GET /api/tags HTTP/1.0\r\nHost: 127.0.0.1:11434\r\nConnection: close\r\nAccept: application/json\r\n\r\n").map_err(|_|error())?;
 let deadline=Instant::now()+DEADLINE;let mut bytes=Vec::new();let mut buffer=[0u8;8192];
 loop{let remaining=deadline.saturating_duration_since(Instant::now());if remaining.is_zero(){return Err(error())}stream.set_read_timeout(Some(remaining)).map_err(|_|error())?;let n=stream.read(&mut buffer).map_err(|_|error())?;if n==0{break}if bytes.len()+n>LIMIT{return Err("Local model list exceeds the safe size limit.".into())}bytes.extend_from_slice(&buffer[..n]);}
 parse_response(&bytes)
}
fn parse_response(bytes:&[u8])->Result<Vec<Model>,String>{
 let invalid=||"Local runtime returned an unsupported model list.".to_string();
 if bytes.len()>LIMIT{return Err(invalid())}
 let split=bytes.windows(4).position(|w|w==b"\r\n\r\n").ok_or_else(invalid)?;
 let head=std::str::from_utf8(&bytes[..split]).map_err(|_|invalid())?;let mut lines=head.split("\r\n");
 let status=lines.next().unwrap_or("").split_whitespace().collect::<Vec<_>>();if status.len()<2||!matches!(status[0],"HTTP/1.0"|"HTTP/1.1")||status[1]!="200"{return Err(invalid())}
 let body=&bytes[split+4..];for line in lines{if let Some((key,value))=line.split_once(':'){if key.eq_ignore_ascii_case("transfer-encoding"){return Err(invalid())}if key.eq_ignore_ascii_case("content-length")&&value.trim().parse::<usize>().ok()!=Some(body.len()){return Err(invalid())}}}
 let json:serde_json::Value=serde_json::from_slice(body).map_err(|_|invalid())?;let models=json.get("models").and_then(|v|v.as_array()).ok_or_else(invalid)?;if models.len()>512{return Err(invalid())}
 let mut result=Vec::new();for value in models{let Some(name)=value.get("name").and_then(|v|v.as_str())else{continue};if name.is_empty()||name.len()>256||name.chars().any(|c|c.is_control()){continue}if result.iter().any(|m:&Model|m.name==name){continue}result.push(Model{name:name.into(),bytes:value.get("size").and_then(|v|v.as_u64())});}result.sort_by(|a,b|a.name.cmp(&b.name));Ok(result)
}
/// Discover only our adjacent packaged stdio bridge. Do not search PATH for
/// a possibly different AetherFlow version or execute an arbitrary binary.
pub fn bundled_bridge()->Option<PathBuf>{let path=std::env::current_exe().ok()?.parent()?.join(if cfg!(windows){"afs-mcp.exe"}else{"afs-mcp"});path.is_file().then_some(path)}
/// An explicit clipboard action only. Never write another program's settings,
/// include a bearer token, or expand its permissions beyond the live endpoint.
pub fn mcp_configuration(bridge:&Path,endpoint:&Path)->Result<String,String>{mcp_configuration_mode(bridge,endpoint,false)}
pub fn mcp_configuration_mode(bridge:&Path,endpoint:&Path,compact:bool)->Result<String,String>{
 if !bridge.is_absolute()||!endpoint.is_absolute()||!bridge.is_file()||!endpoint.is_file()||endpoint.file_name().and_then(|v|v.to_str())!=Some("connection.json"){return Err("Connect this project first and use the bundled AetherFlow bridge.".into())}
 let command=bridge.to_str().ok_or("Connection path is not supported.")?;let endpoint=endpoint.to_str().ok_or("Connection path is not supported.")?;
 serde_json::to_string_pretty(&serde_json::json!({"mcpServers":{"aetherflow":{"command":command,"args":[if compact{"--live-compact"}else{"--live"},endpoint]}}})).map_err(|_|"Couldn't prepare connection settings.".into())
}
#[cfg(test)] mod tests {
 use super::*;use std::{net::TcpListener,io::{BufRead,BufReader}};
 #[test]fn actual_opt_in_loopback_inventory_and_bounds(){
  let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();let addr=listener.local_addr().unwrap();let worker=std::thread::spawn(move||{let(mut stream,_)=listener.accept().unwrap();let mut reader=BufReader::new(&mut stream);let mut request=String::new();loop{let mut line=String::new();reader.read_line(&mut line).unwrap();request.push_str(&line);if line=="\r\n"{break}}assert_eq!(request,"GET /api/tags HTTP/1.0\r\nHost: 127.0.0.1:11434\r\nConnection: close\r\nAccept: application/json\r\n\r\n");let body=r#"{"models":[{"name":"qwen3.8:27b","size":17000000000},{"name":"qwen3.5:9b","size":6600000000},{"name":"qwen3.5:9b"},{"name":"bad\nname"}]}"#;write!(stream,"HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{}",body.len(),body).unwrap();});
  let models=query_models(addr).unwrap();worker.join().unwrap();assert_eq!(models,vec![Model{name:"qwen3.5:9b".into(),bytes:Some(6600000000)},Model{name:"qwen3.8:27b".into(),bytes:Some(17000000000)}]);
  assert!(query_models("192.0.2.1:11434".parse().unwrap()).is_err());assert!(parse_response(b"HTTP/1.0 302 Found\r\nLocation: https://example.invalid/\r\n\r\n").is_err());assert!(parse_response(b"HTTP/1.0 200 OK\r\nContent-Length: 999\r\n\r\n{}").is_err());assert!(parse_response(&vec![0;LIMIT+1]).is_err());
 }
 #[test]fn scoped_config_uses_exact_paths_no_secret_or_settings_write(){
  let dir=std::env::temp_dir().join(format!("afs local model setup {}",uuid::Uuid::new_v4()));std::fs::create_dir(&dir).unwrap();let bridge=dir.join("afs-mcp");let endpoint=dir.join("connection.json");std::fs::write(&bridge,b"fixture").unwrap();std::fs::write(&endpoint,b"PRIVATE-BEARER-NOT-FOR-CLIPBOARD").unwrap();let before=std::fs::read(&endpoint).unwrap();
  let text=mcp_configuration(&bridge,&endpoint).unwrap();let val:serde_json::Value=serde_json::from_str(&text).unwrap();assert_eq!(val["mcpServers"]["aetherflow"]["command"],bridge.to_str().unwrap());assert_eq!(val["mcpServers"]["aetherflow"]["args"],serde_json::json!(["--live",endpoint.to_str().unwrap()]));assert!(!text.contains("PRIVATE-BEARER"));let compact=mcp_configuration_mode(&bridge,&endpoint,true).unwrap();let compact_value:serde_json::Value=serde_json::from_str(&compact).unwrap();assert_eq!(compact_value["mcpServers"]["aetherflow"]["command"],val["mcpServers"]["aetherflow"]["command"]);assert_eq!(compact_value["mcpServers"]["aetherflow"]["args"],serde_json::json!(["--live-compact",endpoint.to_str().unwrap()]));assert!(!compact.contains("PRIVATE-BEARER"));assert_eq!(std::fs::read(&endpoint).unwrap(),before);assert_eq!(std::fs::read_dir(&dir).unwrap().count(),2);
  std::fs::remove_file(&endpoint).unwrap();assert!(mcp_configuration(&bridge,&endpoint).is_err());std::fs::remove_dir_all(dir).unwrap();
 }
}

/// Installed metadata is discovery only, never authoring/tool certification.
impl Setup{
    pub fn model_available(&self,model:&str)->bool{
        self.inventory.as_ref().and_then(|i|i.models.as_ref().ok()).is_some_and(|models|models.iter().any(|m|m.name==model))
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum HostExitReason{UnavailableModel,UnsupportedModel,ToolProbe,VisionProbe,Connection,Other}
impl HostExitReason{
    pub fn message(self)->&'static str{match self{
        Self::UnavailableModel=>"The selected local model is unavailable. Check installed models.",
        Self::UnsupportedModel=>"This local model does not support the required project tools.",
        Self::ToolProbe=>"This local model did not pass the project-tool check. Try another model.",
        Self::VisionProbe=>"This local model did not pass the image-recognition check.",
        Self::Connection=>"The local project connection closed. Reconnect to continue.",
        Self::Other=>"The local assistant stopped. Disconnect to reconnect.",
    }}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum HostEvent{Probing,VisionProbe,Enrolled(bool),Ready(bool),Closed(HostExitReason)}
fn host_event(line:&[u8])->Option<HostEvent>{
    if line.len()>8192{return None}
    let value:serde_json::Value=serde_json::from_slice(line).ok()?;
    match value.get("event")?.as_str()?{
        "probing"=>Some(HostEvent::Probing),"visionProbe"=>Some(HostEvent::VisionProbe),
        "enrolled"=>Some(HostEvent::Enrolled(value.get("vision").and_then(|v|v.as_bool())==Some(true))),
        "ready"=>Some(HostEvent::Ready(value.get("vision").and_then(|v|v.as_bool())==Some(true))),
        "closed"=>{
            // The driver may provide details for diagnostics, but only these
            // exact known categories reach artist UI. Never display raw text,
            // model names, tool arguments, paths or prompt IDs from stdout.
            let code=match value.get("reasonCode").and_then(|v|v.as_str()){
                Some("model_unavailable")=>HostExitReason::UnavailableModel,
                Some("unsupported_model")=>HostExitReason::UnsupportedModel,
                Some("tool_probe_failed")=>HostExitReason::ToolProbe,
                Some("vision_probe_failed")=>HostExitReason::VisionProbe,
                Some("connection_closed")=>HostExitReason::Connection,
                _=>match value.get("reason").and_then(|v|v.as_str()).unwrap_or(""){
                    "Choose an installed local model, not a cloud or remote alias."|"Selected model is not a verified installed local artifact."|"Selected local model has no valid installed digest."|"Local Ollama request failed."=>HostExitReason::UnavailableModel,
                    "Remote model inference is not permitted."|"Selected model does not report a supported local weight format."|"Selected installed model does not advertise native tool calling."=>HostExitReason::UnsupportedModel,
                    "Selected local model did not pass the native tool-call handshake."=>HostExitReason::ToolProbe,
                    "Selected local model did not pass the image recognition handshake."=>HostExitReason::VisionProbe,
                    "The connection is no longer available."|"The project connection changed."|"A native preview was cancelled. Reconnect to continue."=>HostExitReason::Connection,
                    _=>HostExitReason::Other,
                },
            };Some(HostEvent::Closed(code))
        }
        _=>None
    }
}
fn read_host_events(mut output:impl Read,tx:mpsc::SyncSender<HostEvent>){
    let mut chunk=[0u8;2048];let mut line=Vec::with_capacity(1024);let mut oversized=false;
    loop{
        let n=match output.read(&mut chunk){Ok(0)|Err(_)=>break,Ok(n)=>n};
        for byte in &chunk[..n]{
            if *byte==b'\n'{
                if !oversized{if let Some(event)=host_event(&line){let _=tx.try_send(event);}}
                line.clear();oversized=false;
            }else if !oversized{
                if line.len()==8192{line.clear();oversized=true;}else{line.push(*byte);}
            }
        }
    }
    if !oversized&&!line.is_empty(){if let Some(event)=host_event(&line){let _=tx.try_send(event);}}
}

/// Native Studio owns exactly one process, not a global model server. All
/// transport credentials remain in the existing private connection file.
pub struct OwnedHost{
    child:std::process::Child,
    stopping_since:Option<Instant>,
    events:Option<mpsc::Receiver<HostEvent>>,
    phase:Option<HostEvent>,
    exit_seen:Option<Instant>,
}
impl OwnedHost{
    pub fn supported()->bool{cfg!(target_os="macos")}
    fn packaged_paths()->Result<(PathBuf,PathBuf),String>{
        if !Self::supported(){return Err("Automatic local assistant is not available on this platform yet.".into());}
        let exe=std::env::current_exe().and_then(|p|p.canonicalize()).map_err(|_|"Could not locate this application.")?;
        let mac=exe.parent().ok_or("Application bundle unavailable.")?;
        let contents=mac.parent().ok_or("Application bundle unavailable.")?;
        let app=contents.parent().ok_or("Application bundle unavailable.")?;
        if mac.file_name().and_then(|s|s.to_str())!=Some("MacOS")||contents.file_name().and_then(|s|s.to_str())!=Some("Contents")||app.extension().and_then(|s|s.to_str())!=Some("app"){
            return Err("The packaged local assistant is not available in this development executable.".into());
        }
        let dir=contents.join("Resources/Tools").canonicalize().map_err(|_|"The packaged local assistant is missing.")?;
        if !dir.starts_with(contents){return Err("Unexpected packaged assistant location.".into());}
        let driver=dir.join("automatic_local_assistant.py").canonicalize().map_err(|_|"The packaged local assistant is missing.")?;
        let siblings=["external_assistant_client.py","local_model_admission.py","creative_local_harness.py"];
        let exact_siblings=siblings.iter().all(|name|dir.join(name).canonicalize().is_ok_and(|p|p.parent()==Some(dir.as_path())&&p.is_file()));
        if driver.parent()!=Some(dir.as_path())||!driver.is_file()||!exact_siblings||!Path::new("/usr/bin/python3").is_file(){
            return Err("The packaged local assistant or Python runtime is unavailable.".into());
        }
        Ok((app.to_path_buf(),driver))
    }
    pub fn available()->bool{Self::packaged_paths().is_ok()}
    pub fn start(endpoint:&Path,model:&str)->Result<Self,String>{
        use std::process::{Command,Stdio};
        let(app,driver)=Self::packaged_paths()?;
        if model.is_empty()||model.len()>256||model.chars().any(char::is_control){return Err("Choose the exact installed model.".into());}
        if endpoint.file_name().and_then(|p|p.to_str())!=Some("connection.json")||!endpoint.is_absolute()||!endpoint.is_file(){
            return Err("Connect this project before starting its local assistant.".into());
        }
        // Ignore user Python environment/site configuration while admitting the
        // exact packaged sibling module. No shell or global configuration.
        let mut command=Command::new("/usr/bin/python3");
        command.args(["-E","-s","-B"]).arg(&driver).arg("--app").arg(&app).arg("--connection").arg(endpoint).arg("--model").arg(model).arg("--vision-if-available");
        command.env_clear().env("PATH","/usr/bin:/bin").current_dir(driver.parent().unwrap()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child=command.spawn().map_err(|_|"Could not start the packaged local assistant.".to_string())?;
        let output=child.stdout.take().ok_or("Could not monitor the local assistant.")?;
        let(tx,rx)=mpsc::sync_channel(8);
        std::thread::spawn(move||read_host_events(output,tx));
        Ok(Self{child,stopping_since:None,events:Some(rx),phase:None,exit_seen:None})
    }
    pub fn stopping(&self)->bool{self.stopping_since.is_some()}
    pub fn request_stop(&mut self){
        if self.stopping_since.is_some(){return}
        self.stopping_since=Some(Instant::now());
        if self.child.try_wait().ok().flatten().is_some(){return}
        // Child PID is reserved until this owned Child is reaped. No shell,
        // process-name search or model-server termination.
        #[cfg(unix)] {
            if !std::process::Command::new("/bin/kill").args(["-TERM",&self.child.id().to_string()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s|s.success()){
                let _=self.child.kill();
            }
        }
        #[cfg(not(unix))] {let _=self.child.kill();}
    }
    fn poll_events(&mut self){
        if let Some(rx)=self.events.as_ref(){loop{match rx.try_recv(){
            Ok(event)=>self.phase=Some(event),Err(mpsc::TryRecvError::Empty)=>break,
            Err(mpsc::TryRecvError::Disconnected)=>{self.events=None;break;}
        }}}
    }
    pub fn wait_label(&self)->&'static str{match self.phase{
        Some(HostEvent::Probing)=>"Checking model tools…",Some(HostEvent::VisionProbe)=>"Checking model image recognition…",Some(HostEvent::Enrolled(_))=>"Connecting to project…",
        Some(HostEvent::Ready(_))=>"Waiting for project messages…",Some(HostEvent::Closed(_))=>"Local assistant stopped",None=>"Starting local assistant…"
    }}
    pub fn vision_available(&self)->Option<bool>{match self.phase{Some(HostEvent::Ready(vision))=>Some(vision),_=>None}}
    pub fn exit_reason(&self)->HostExitReason{match self.phase{Some(HostEvent::Closed(reason))=>reason,_=>HostExitReason::Other}}
    pub fn finished(&mut self)->bool{
        self.poll_events();
        if self.child.try_wait().ok().flatten().is_some(){
            // Drain the bounded event channel asynchronously; do not lose a
            // final fixed rejection category if process exit races its pipe.
            let seen=*self.exit_seen.get_or_insert_with(Instant::now);
            return self.events.is_none()||matches!(self.phase,Some(HostEvent::Closed(_)))||seen.elapsed()>=Duration::from_millis(250);
        }
        // The Python handler gets time to cancel its exact HTTP child group
        // and close/unregister the existing mailbox.
        if self.stopping_since.is_some_and(|t|t.elapsed()>=Duration::from_secs(6)){let _=self.child.kill();}
        false
    }
}
impl Drop for OwnedHost{
    fn drop(&mut self){
        self.request_stop();
        let deadline=Instant::now()+Duration::from_secs(6);
        while !self.finished()&&Instant::now()<deadline{std::thread::sleep(Duration::from_millis(20));}
        if !self.finished(){let _=self.child.kill();let _=self.child.wait();}
    }
}
#[cfg(test)]
mod owned_host_lifecycle_tests{
    use super::*;
    #[test]
    fn bounded_host_event_reader_only_returns_safe_fixed_categories(){
        let mut bytes=vec![b'x';9000];bytes.extend_from_slice(b"\n");
        bytes.extend_from_slice(br#"{"event":"modelStarted","promptId":"private"}"#);bytes.push(b'\n');
        bytes.extend_from_slice(br#"{"event":"probing","model":"private"}"#);bytes.push(b'\n');
        bytes.extend_from_slice(br#"{"event":"closed","reason":"Selected local model did not pass the native tool-call handshake."}"#);bytes.push(b'\n');
        let(tx,rx)=mpsc::sync_channel(8);read_host_events(bytes.as_slice(),tx);
        assert_eq!(rx.try_recv().unwrap(),HostEvent::Probing);
        assert_eq!(rx.try_recv().unwrap(),HostEvent::Closed(HostExitReason::ToolProbe));assert!(rx.try_recv().is_err());
        assert_eq!(host_event(br#"{"event":"closed","reason":"Private prompt and /secret/path"}"#),Some(HostEvent::Closed(HostExitReason::Other)));
        assert_eq!(host_event(br#"{"event":"ready","vision":false}"#),Some(HostEvent::Ready(false)));
        assert_eq!(host_event(br#"{"event":"ready","vision":true}"#),Some(HostEvent::Ready(true)));
    }
    #[test]
    fn exact_owned_child_term_without_terminating_other_processes(){
        if !OwnedHost::supported(){return;}
        use std::process::{Command,Stdio};
        let root=std::env::temp_dir().join(format!("afs-local-host-lifecycle-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let ready=root.join("ready");let stopped=root.join("stopped");
        let script="import pathlib,signal,sys,time\ndef end(*_):\n pathlib.Path(sys.argv[2]).write_text('terminated')\n sys.exit(0)\nsignal.signal(signal.SIGTERM,end)\npathlib.Path(sys.argv[1]).write_text('running')\nwhile True: time.sleep(.02)";
        let child=Command::new("/usr/bin/python3").arg("-c").arg(script).arg(&ready).arg(&stopped).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let mut host=OwnedHost{child,stopping_since:None,events:None,phase:None,exit_seen:None};
        let until=Instant::now()+Duration::from_secs(3);while !ready.exists(){assert!(Instant::now()<until);std::thread::sleep(Duration::from_millis(10));}
        assert!(!host.finished());host.request_stop();assert!(host.stopping());
        while !host.finished(){assert!(Instant::now()<until);std::thread::sleep(Duration::from_millis(10));}
        assert_eq!(std::fs::read_to_string(stopped).unwrap(),"terminated");drop(host);std::fs::remove_dir_all(root).unwrap();
    }
}
