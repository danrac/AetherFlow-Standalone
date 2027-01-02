use aetherflow_headless::{document::{Document,Time},editor,project_folders::{self,ProjectFolder,PROJECT_BROWSER_EXTENSION},session::Session,storage};
fn fixture()->Document{
    let mut d=editor::blank();editor::materialize_sources(&mut d).unwrap();
    let mut comp=d.compositions[0].clone();
    comp.id="second-comp".into();comp.name="Title Cards".into();
    for (i,l) in comp.layers.iter_mut().enumerate(){l.id=format!("second-layer-{i}");}
    comp.layer_order=comp.layers.iter().map(|l|l.id.clone()).collect();
    d.compositions.push(comp);
    editor::feature(&mut d,"composition-instances.v1");
    let mut f=project_folders::project_folders(&d).unwrap();
    f.folders.push(ProjectFolder{id:"folder-existing".into(),name:"Keep Existing".into(),parent:None});
    f.memberships.insert(d.compositions[1].id.clone(),"folder-existing".into());
    project_folders::store_project_folders(&mut d,&f).unwrap();
    d.validate().unwrap();d
}
#[test]
fn native_auto_organize_dense_project_preserves_custom_workflow_and_graph_metadata(){
    let mut original=fixture();
    let mut f=project_folders::project_folders(&original).unwrap();
    f.folders.extend([
        ProjectFolder{id:"folder-assets".into(),name:"Assets".into(),parent:None},
        ProjectFolder{id:"folder-workflows".into(),name:"Workflows".into(),parent:Some("folder-assets".into())},
        ProjectFolder{id:"folder-custom-images".into(),name:"Images".into(),parent:Some("folder-existing".into())},
    ]);
    let workflow_output=original.assets[0].id.clone();f.memberships.insert(workflow_output.clone(),"folder-workflows".into());
    let active=original.compositions[0].id.clone();
    let shortcut=original.compositions[0].layers[0].id.clone();f.layer_items.insert(shortcut.clone());f.memberships.insert(shortcut.clone(),"folder-assets".into());
    // Project item kinds are authoritative, including an offline imported
    // mesh with a misleading filename; no file access is performed.
    let add=|doc:&mut Document,id:String,kind:&str|{
        doc.assets.push(aetherflow_headless::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(format!("/offline/{id}.png")),duration:None,id,name:"Misleading Name".into(),kind:kind.into(),size:[1.,1.],color_linear:[1.;4]});
    };
    editor::feature(&mut original,"media-sources.v1");
    for i in 0..300{add(&mut original,format!("mesh-{i}"),"mesh");}
    add(&mut original,"sound-source".into(),"audio");add(&mut original,"image-source".into(),"image");
    project_folders::store_project_folders(&mut original,&f).unwrap();
    original.validate().unwrap();let mut s=Session::new(original.clone()).unwrap();
    let revision=s.revision();let (moved,skipped)=s.organize_project_folders(revision).unwrap();assert_eq!(skipped,1);assert!(moved>300);
    assert_eq!(s.revision(),revision+1);
    let f=project_folders::project_folders(s.document()).unwrap();
    let name=|id:&str|f.folders.iter().find(|folder|&folder.id==f.memberships.get(id).unwrap()).unwrap().name.as_str();
    assert_eq!(name("mesh-299"),"3D Objects");assert_eq!(name("sound-source"),"Audio");
    assert_eq!(name(&active),"Compositions");assert_eq!(name(&shortcut),"Solids");
    assert_eq!(f.memberships[&workflow_output],"folder-workflows");assert!(!f.memberships.contains_key("image-source"));
    assert_eq!(f.memberships[&original.compositions[1].id],"folder-existing");
    let mut stripped=s.document().clone();stripped.extensions.insert(PROJECT_BROWSER_EXTENSION.into(),original.extensions[PROJECT_BROWSER_EXTENSION].clone());
    assert_eq!(stripped,original);
    let after=s.document().clone();assert_eq!(storage::parse_project(&after.serialize().unwrap()).unwrap(),after);
    assert_eq!(s.organize_project_folders(s.revision()).unwrap(),(0,1));assert_eq!(s.revision(),revision+1);
    assert!(s.organize_project_folders(revision).is_err());let undone=s.undo(s.revision()).unwrap();assert_eq!(s.document(),&original);assert!(!s.can_undo());
    s.redo(undone).unwrap();assert_eq!(s.document(),&after);
}
#[test]
fn native_auto_organize_is_one_undo_and_cpu_pixels_unchanged(){
    let original=fixture();let mut s=Session::new(original.clone()).unwrap();
    s.organize_project_folders(s.revision()).unwrap();
    let t=Time::new(0,1).unwrap();
    assert_eq!(aetherflow_headless::render::at_time(&original,t).unwrap().pixels,aetherflow_headless::render::at_time(s.document(),t).unwrap().pixels);
    let organized=s.document().clone();let mut undo=organized.clone();
    undo.extensions.remove(PROJECT_BROWSER_EXTENSION);
    let mut stripped=original.clone();stripped.extensions.remove(PROJECT_BROWSER_EXTENSION);
    assert_eq!(undo,stripped);
    s.undo(s.revision()).unwrap();assert_eq!(s.document(),&original);assert!(!s.can_undo());
}
