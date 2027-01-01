//! Explicit owner launch contract for a local native Studio connection.
//! Ordinary opens and model-facing tools never construct a grant from flags.
use std::{ffi::OsString,path::{Path,PathBuf}};

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Plan {
    pub project:PathBuf,
    pub composition:String,
    pub root:PathBuf,
    pub edit:bool,
    pub create:bool,
    pub commit:bool,
    pub text:bool,
    pub generated:bool,
    pub existing_workflows:Vec<String>,
}

/// Accept an ordinary absolute Windows drive path only when the canonical
/// result differs solely by Rust's verbatim prefix. Never follow aliases.
pub fn canonical_existing(path:&Path,what:&str)->Result<PathBuf,String>{
    if !path.is_absolute(){return Err(format!("{what} must be an absolute canonical path"));}
    let resolved=path.canonicalize().map_err(|_|format!("{what} is unavailable"))?;
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(prefix))=path.components().next(){
        if matches!(prefix.kind(),std::path::Prefix::Disk(_)){
            let mut expected=OsString::from(r"\\?\");
            expected.push(path);
            if resolved==Path::new(&expected){return Ok(resolved);}
        }
    }
    if resolved!=path{return Err(format!("{what} must not contain symlinks or relative components"));}
    Ok(resolved)
}

impl Plan {
    /// This is an explicit local operator process invocation, never a model tool,
    /// preference auto-connect, or environment-based grant. The root may only
    /// be a new private scratch directory in the operator's canonical temp root.
    pub fn parse(args:&[OsString],temp:&Path)->Result<Option<Self>,String>{
        if !args.iter().any(|s|s=="--authorize-local-mcp"){
            if args.iter().any(|s|s.to_str().is_some_and(|v|v=="--composition"||v=="--connection-root"||v.starts_with("--allow-"))){
                return Err("Scope flags require explicit --authorize-local-mcp".into());
            }
            return Ok(None)
        }
        let [project,flag,rest @ ..]=args else{return Err("Expected <canonical-project.afp> --authorize-local-mcp …".into())};
        if flag!="--authorize-local-mcp"{return Err("Place --authorize-local-mcp immediately after one exact project path".into())}
        let project=canonical_existing(Path::new(project),"Project")?;
        if !project.is_file()||project.extension().and_then(|s|s.to_str())!=Some("afp"){return Err("Choose an existing native AFP project".into());}
        let mut comp=None;let mut root=None;let(mut edit,mut create,mut commit,mut text,mut generated)=(false,false,false,false,false);
        let mut existing_workflows=Vec::new();let mut iter=rest.iter();
        while let Some(arg)=iter.next(){
            let arg=arg.to_str().ok_or("Invalid operator launch flag")?;
            match arg {
                "--composition" if comp.is_none()=>{
                    let value=iter.next().and_then(|v|v.to_str()).ok_or("Exact active composition ID required")?;
                    if value.is_empty()||value.len()>128||value.starts_with("--")||value.chars().any(char::is_control){return Err("Invalid composition identity".into());}
                    comp=Some(value.to_owned());
                }
                "--connection-root" if root.is_none()=>root=Some(PathBuf::from(iter.next().ok_or("New private connection root required")?)),
                "--allow-edit-active" if !edit=>edit=true,
                "--allow-workflow"=>{let value=iter.next().and_then(|v|v.to_str()).ok_or("Exact existing workflow ID required")?;if value.is_empty()||value.len()>128||!value.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b))||existing_workflows.len()>=8||existing_workflows.iter().any(|v|v==value){return Err("Choose at most 8 distinct stable existing workflow IDs".into());}existing_workflows.push(value.to_owned());},
                "--allow-create-compositions" if !create=>create=true,
                "--allow-task-commit" if !commit=>commit=true,
                "--allow-text-fonts" if !text=>text=true,
                "--allow-generated-inbox" if !generated=>generated=true,
                _=>return Err("Unknown or duplicate operator launch flag; no local grant started".into()),
            }
        }
        let composition=comp.ok_or("Exact active composition ID required")?;
        let root=root.ok_or("New private connection root required")?;
        let temp=temp.canonicalize().map_err(|_|"Local temporary directory unavailable")?;
        #[cfg(windows)]
        let root=canonical_existing(root.parent().ok_or("Missing parent")?,"Connection parent")?
            .join(root.file_name().ok_or("Missing connection name")?);
        if root.parent()!=Some(temp.as_path())||root.symlink_metadata().is_ok()
            ||root.file_name().and_then(|n|n.to_str()).is_none_or(|n|!n.starts_with("aetherflow-mcp-")||n.len()<=15||n.len()>100)
        {return Err("Choose a new aetherflow-mcp-* directory directly under the canonical local temporary root".into());}
        if commit&&!edit&&!create{return Err("Bounded commits require an explicitly authorized edit or creation scope".into());}
        if text&&!edit&&!create{return Err("Text/font permission requires an explicit editable scope".into());}
        if generated&&(!edit||!commit){return Err("Generated inbox requires explicit active-composition edit and bounded commits".into());}
        if !existing_workflows.is_empty()&&!edit{return Err("Existing workflow authorization requires active-composition edit".into());}
        Ok(Some(Self{project,composition,root,edit,create,commit,text,generated,existing_workflows}))
    }
    /// Recheck actual owner identity only after the ordinary native project open
    /// succeeds. Failed/migrated/other project startup must never authorize the
    /// default document or a different composition.
    pub fn verify_open(&self,actual_path:&Path,active_comp:&str,new_session:bool,saved:bool)->Result<(),String>{
        if !new_session||!saved||canonical_existing(actual_path,"Opened project")?!=self.project||active_comp!=self.composition{
            return Err("Requested exact saved project and active composition were not opened; no local grant started".into());
        }
        Ok(())
    }
}
