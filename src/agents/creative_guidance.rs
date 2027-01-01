//! Optional bounded wording for the signed, isolated creative workbench.
//! No project facts, tool declarations, schema, policy, or loader paths come from these files.
use super::creative_workflow::Stage;
use std::{io::Read,path::Path};

const MAX_BYTES: u64 = 1200;
#[derive(Default)]
pub(super) struct Guidance([Option<String>; 4]);

impl Guidance {
    pub(super) fn read(root: &Path) -> Self {
        if root.canonicalize().ok().as_deref()!=Some(root) {
            return Self::default();
        }
        Self(["designer.md","animator.md","reviewer.md","repair.md"].map(|name| {
            let path=root.join(name);
            #[cfg(unix)]
            let f = {
                use std::os::unix::fs::OpenOptionsExt;
                std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).ok()?
            };
            #[cfg(not(unix))]
            let f = {
                if !std::fs::symlink_metadata(&path).ok()?.is_file() {return None;}
                std::fs::File::open(path).ok()?
            };
            if !f.metadata().ok()?.is_file() {return None;}
            let mut text=String::new();
            f.take(MAX_BYTES+1).read_to_string(&mut text).ok()?;
            let text=text.trim();
            (!text.is_empty() && text.len() as u64<=MAX_BYTES && !text.chars().any(|c| c.is_control() && !matches!(c,'\n'|'\t'|'\r')))
                .then(||text.to_owned())
        }))
    }
    pub(super) fn note(&self,stage:Stage)->Option<&str>{
        self.0[match stage {Stage::Designer=>0,Stage::Animator=>1,Stage::Reviewer=>2,Stage::Repair=>3}].as_deref()
    }
}

#[cfg(test)]
#[test]
fn reloads_next_run_without_reading_links_or_unbounded_files(){
    use std::fs;
    let temp=std::env::temp_dir().join(format!("aetherflow-guidance-test-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&temp).unwrap();
    let root=temp.canonicalize().unwrap();
    fs::write(root.join("designer.md"),"First pass").unwrap();
    let a=Guidance::read(&root);
    fs::write(root.join("designer.md"),"New wording").unwrap();
    fs::write(root.join("reviewer.md"),vec![b'x';1201]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("designer.md"),root.join("repair.md")).unwrap();
    let b=Guidance::read(&root);
    assert_eq!(a.note(Stage::Designer),Some("First pass"));
    assert_eq!(b.note(Stage::Designer),Some("New wording"));
    assert_eq!(b.note(Stage::Reviewer),None);
    assert_eq!(b.note(Stage::Repair),None);
    fs::remove_dir_all(root).unwrap();
}
