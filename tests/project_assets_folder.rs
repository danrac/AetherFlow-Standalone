use aetherflow_headless::{editor,media,storage,media_relink};
use std::{fs,path::{Path,PathBuf},sync::atomic::{AtomicBool,AtomicU64,Ordering}};
struct Scratch(PathBuf);
impl Scratch {
    fn new()->Self { static NEXT:AtomicU64=AtomicU64::new(0); let p=std::env::temp_dir().join(format!("af-managed-assets-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));fs::create_dir(&p).unwrap();Self(p.canonicalize().unwrap()) }
}
impl Drop for Scratch { fn drop(&mut self){let _=fs::remove_dir_all(&self.0);} }
fn png(path:&Path,color:[u8;4]) { image::RgbaImage::from_pixel(3,2,image::Rgba(color)).save(path).unwrap(); }
fn save(d:&aetherflow_headless::document::Document,p:&Path){ storage::SaveTarget::new(p.to_path_buf()).unwrap().save(d,storage::Fault::None).unwrap(); }
fn path(d:&aetherflow_headless::document::Document,i:usize)->PathBuf{ PathBuf::from(d.assets[i].path.as_ref().unwrap()) }
fn add(d:&mut aetherflow_headless::document::Document,item:aetherflow_headless::document::ProjectItem){ d.assets.push(item);editor::feature(d,"project-items.v1");editor::feature(d,"media-sources.v1"); }
#[test]
fn versions_share_assets_move_whole_folder_and_collect_explicitly(){
    let root=Scratch::new();let folder=root.0.join("work");fs::create_dir(&folder).unwrap();
    let one=folder.join("shot-v001.afp");let two=folder.join("shot-v002.afp");
    let source=root.0.join("source.png");png(&source,[20,40,60,255]);
    let managed=media::media_directory(one.to_str().unwrap());assert_eq!(managed,folder.join("AetherFlow Assets"));
    assert_eq!(managed,media::media_directory(two.to_str().unwrap()));
    let mut d=editor::blank();let item=media::import(&source,&managed,"new-source".into()).unwrap();let bytes=fs::read(item.path.as_ref().unwrap()).unwrap();
    assert!(item.path.as_ref().unwrap().contains("-sha256-"));let asset_id=item.id.clone();add(&mut d,item);
    save(&d,&one);save(&storage::open(&one).unwrap(),&two);
    let saved=storage::parse_project(&fs::read(&two).unwrap()).unwrap();assert!(path(&saved,0).starts_with("AetherFlow Assets"));
    assert_eq!(fs::read_dir(&managed).unwrap().count(),1);
    let moved=root.0.join("moved");fs::rename(&folder,&moved).unwrap();
    for name in ["shot-v001.afp","shot-v002.afp"]{let reopened=storage::open(&moved.join(name)).unwrap();assert_eq!(reopened.assets[0].id,asset_id);assert_eq!(fs::read(path(&reopened,0)).unwrap(),bytes);assert!(media_relink::offline_items(&reopened).is_empty());}
    let reopened=storage::open(&moved.join("shot-v002.afp")).unwrap();
    let collect=root.0.join("collected");fs::create_dir(&collect).unwrap();let copied=storage::stage_media(&reopened,&collect,&AtomicBool::new(false)).unwrap();
    assert!(path(&copied,0).starts_with(collect.join("Media")));assert_eq!(fs::read(path(&copied,0)).unwrap(),bytes);
}
#[test]
fn save_as_links_and_exact_digest_relocation_never_guesses(){
    let root=Scratch::new();let a=root.0.join("old");let b=root.0.join("new");fs::create_dir(&a).unwrap();fs::create_dir(&b).unwrap();
    let original=a.join("shot.afp");let alternate=b.join("shot.afp");
    let source=root.0.join("source.png");png(&source,[10,20,30,255]);let mut d=editor::blank();add(&mut d,media::import(&source,&media::media_directory(original.to_str().unwrap()),"source".into()).unwrap());
    let original_file=path(&d,0);let bytes=fs::read(&original_file).unwrap();save(&d,&original);save(&d,&alternate);
    assert_eq!(path(&storage::open(&alternate).unwrap(),0),original_file);
    assert!(!media::media_directory(alternate.to_str().unwrap()).exists());
    let dest=media::media_directory(alternate.to_str().unwrap());fs::create_dir(&dest).unwrap();
    let expected=dest.join(original_file.file_name().unwrap());fs::rename(&original_file,&expected).unwrap();
    assert_eq!(path(&storage::open(&alternate).unwrap(),0),expected);
    // Even another exact-content file with unrelated name is not a candidate.
    fs::rename(&expected,dest.join("unrelated.png")).unwrap();
    let missing=storage::open(&alternate).unwrap();assert_eq!(path(&missing,0),original_file);assert_eq!(media_relink::offline_items(&missing).len(),1);
    png(&expected,[255,0,0,255]);let wrong=storage::open(&alternate).unwrap();assert_eq!(path(&wrong,0),original_file);
    fs::write(&expected,bytes).unwrap();assert_eq!(path(&storage::open(&alternate).unwrap(),0),expected);
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        let mode=fs::metadata(&expected).unwrap().permissions();
        fs::set_permissions(&expected,fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&expected).is_err() {
            assert_eq!(path(&storage::open(&alternate).unwrap(),0),original_file);
        }
        fs::set_permissions(&expected,mode).unwrap();
    }
}
#[test]
fn legacy_collect_and_external_paths_open_without_implicit_relocation(){
    let root=Scratch::new();let folder=root.0.join("project");fs::create_dir(&folder).unwrap();let project=folder.join("old.afp");
    let source=root.0.join("source.png");png(&source,[10,220,30,255]);let mut d=editor::blank();
    for (i,name) in ["AetherFlow Media","Media"].iter().enumerate(){add(&mut d,media::import(&source,&folder.join(name),format!("legacy-{i}")).unwrap());}
    let linked=media::inspect_file_source(&source,"external".into()).unwrap().item; add(&mut d,linked);
    save(&d,&project);let reopened=storage::open(&project).unwrap();assert_eq!(reopened.assets,d.assets);
    let renamed=root.0.join("renamed");fs::rename(&folder,&renamed).unwrap();let reopened=storage::open(&renamed.join("old.afp")).unwrap();
    assert!(path(&reopened,0).starts_with(renamed.join("AetherFlow Media")));assert!(path(&reopened,1).starts_with(renamed.join("Media")));assert_eq!(path(&reopened,2),source);
}
#[cfg(unix)]
#[test]
fn managed_symlink_and_traversal_are_rejected_and_legacy_links_untouched(){
    let root=Scratch::new();let folder=root.0.join("project");fs::create_dir(&folder).unwrap();let project=folder.join("shot.afp");
    let outside=root.0.join("outside");fs::create_dir(&outside).unwrap();let png_path=outside.join("source.png");png(&png_path,[10,20,30,255]);
    let dest=media::media_directory(project.to_str().unwrap());std::os::unix::fs::symlink(&outside,&dest).unwrap();
    assert!(media::import(&png_path,&dest,"image".into()).is_err());assert_eq!(fs::read_dir(&outside).unwrap().count(),1);
    let mut d=editor::blank();let mut item=media::inspect_file_source(&png_path,"image".into()).unwrap().item;
    item.path=Some("AetherFlow Assets/source.png".into());add(&mut d,item);save(&d,&project);assert!(storage::open(&project).is_err());
    fs::remove_file(&dest).unwrap();fs::create_dir(&dest).unwrap();
    d.assets[0].path=Some("AetherFlow Assets/../source.png".into());save(&d,&project);assert!(storage::open(&project).is_err());
}
