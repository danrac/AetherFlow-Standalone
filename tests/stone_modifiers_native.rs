use aetherflow_headless::{document::{Document,ProjectItem,PathGeometryV1,Time},editor,geometry::{self,Geometry,Profile},stone_modifiers::{self as stone,Source,Stack,Step,Recess},lighting,primitives,render,workflows as wf,modeling_nodes::Settings,session::{Command,Session}};
use std::collections::BTreeMap;
fn t()->Time{Time::new(0,1).unwrap()}
fn fixture()->Document{let mut d=editor::blank();let c=d.composition_mut();c.width=640;c.height=400;c.layers.clear();c.layer_order.clear();let points=[[0.,0.],[220.,0.],[220.,150.],[0.,150.]];d.assets.push(ProjectItem{id:"stone-shape".into(),name:"Editable Stone Outline".into(),kind:"shape".into(),size:[220.,150.],color_linear:[1.;4],shape:None,primitive:None,path:None,duration:None,path_geometry:Some(PathGeometryV1{version:1,closed:true,points:points.into_iter().flat_map(|p|[p;3]).collect(),geometry_modifiers:vec![]})});for f in ["project-items.v1","path-strokes.v1","shape-contents.v1"]{editor::feature(&mut d,f);}d}
fn source()->Source{Source::Profile{shape:"stone-shape".into(),depth:65.}}
fn chip()->Step{Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:12.,scale:1.5,irregularity:0.65,front_only:true,focus:Some([1.,-1.]),bypass:false}}
fn bevel()->Step{Step::EdgeBevel{id:"bevel".into(),width:1.25,segments:1,profile:None,bypass:false}}
fn recess()->Step{Step::SurfaceDeform{id:"recess".into(),seed:23,depth:8.,scale:3.0,irregularity:0.3,subdivisions:2,recess:Some(Recess{focus:[0.,0.],radius:0.65}),bypass:false}}
fn bypass(mut s:Step)->Step{match &mut s{Step::FractureChip{bypass,..}|Step::EdgeBevel{bypass,..}|Step::SurfaceDeform{bypass,..}|Step::FissureGroove{bypass,..}|Step::DirectionalFacet{bypass,..}|Step::FractureShoulder{bypass,..}=>*bypass=true};s}
fn recipe(steps:Vec<Step>)->Geometry{Geometry::StoneModifiers(Stack{source:source(),steps})}
fn evaluate(d:&Document,steps:Vec<Step>)->std::sync::Arc<geometry::Evaluated>{geometry::evaluate(d,&recipe(steps),t()).unwrap()}
fn check(g:&geometry::Evaluated){let mut m=BTreeMap::<(usize,usize),(usize,i32)>::new();for f in &g.mesh.1{for i in 0..3{let a=f[i];let b=f[(i+1)%3];let e=m.entry((a.min(b),a.max(b))).or_default();e.0+=1;e.1+=if a<b{1}else{-1};}}assert!(m.values().all(|e|*e==(2,0)));assert_eq!(g.mesh.1.len(),g.uvs.len());assert_eq!(g.mesh.1.len(),g.normals.len());assert!(g.normals.iter().flatten().all(|n|(n.iter().map(|x|x*x).sum::<f64>()-1.).abs()<1e-8));}
fn volume(g:&geometry::Evaluated)->f64{g.mesh.1.iter().map(|f|{let[a,b,c]=f.map(|i|g.mesh.0[i].map(f64::from));(a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6.}).sum::<f64>().abs()}
#[test]
fn stone_real_facet_bevel_recess_two_orders_bypass_cache(){let d=fixture();let before=d.assets.clone();let base=geometry::evaluate(&d,&Geometry::Shape(Profile::extrusion("stone-shape".into(),65.)),t()).unwrap();let b=evaluate(&d,vec![bypass(chip()),bypass(bevel()),bypass(recess())]);assert_eq!(base.mesh,b.mesh);assert_eq!(base.uvs,b.uvs);assert_eq!(base.normals,b.normals);
    let c=evaluate(&d,vec![chip()]);check(&c);assert!(volume(&c)<volume(&base));assert!(c.normals.iter().any(|f|f[0][2]>0.2&&f[0][2]<0.99&&(f[0][0].abs()>0.1||f[0][1].abs()>0.1)),"actual cut planes");
    let chamfer=evaluate(&d,vec![chip(),bevel()]);check(&chamfer);assert!(volume(&chamfer)<volume(&c));assert!(chamfer.mesh.1.len()>c.mesh.1.len());
    let alternate=evaluate(&d,vec![bevel(),chip()]);check(&alternate);assert_ne!(chamfer.mesh.0,alternate.mesh.0);
    let sculpt=evaluate(&d,vec![chip(),bevel(),recess()]);check(&sculpt);assert!(sculpt.mesh.1.len()>chamfer.mesh.1.len());
    // Native source front lies exactly z=0. In the center of its surviving
    // front region actual mesh vertices are lower (not merely a shader normal).
    let interior=sculpt.mesh.0.iter().filter(|p|(p[0]-110.).abs()<32.&&(p[1]+75.).abs()<24.&&p[2]>-20.).collect::<Vec<_>>();
    assert!(interior.iter().any(|p|p[2]< -2.),"interior actual recess");assert!(sculpt.mesh.0.iter().any(|p|p[2].abs()<1e-6));
    let same=evaluate(&d,vec![chip(),bevel(),recess()]);assert!(std::sync::Arc::ptr_eq(&same,&sculpt));assert_eq!(d.assets,before);
    let (built,_)=geometry::add_recipe(&d,recipe(vec![chip(),bevel(),recess()])).unwrap();let reopened=Document::parse(&built.serialize().unwrap()).unwrap();let g=reopened.assets.iter().find_map(geometry::recipe).unwrap();assert_eq!(geometry::evaluate(&reopened,g,t()).unwrap().mesh,sculpt.mesh);
    let mut bad=reopened.clone();bad.required_features.retain(|f|f!=stone::FEATURE);assert!(bad.validate().is_err());let mut bad=chip();if let Step::FractureChip{depth,..}=&mut bad{*depth=60.;}assert!(geometry::evaluate(&d,&recipe(vec![bad]),t()).is_err());assert!(geometry::evaluate(&d,&recipe(vec![recess(),bevel()]),t()).is_err());
    println!("Native geometric volume {} -> {} -> {} -> {}; triangles {} -> {} -> {} -> {}",volume(&base),volume(&c),volume(&chamfer),volume(&sculpt),base.mesh.1.len(),c.mesh.1.len(),chamfer.mesh.1.len(),sculpt.mesh.1.len());
}
#[test]
fn stone_native_cube_preserves_bypass_and_rejects_unsupported_base(){
    let d=fixture();let (mut d,id)=primitives::add(&d,"cube").unwrap();let source=d.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();let raw=primitives::source_geometry(d.assets.iter().find(|a|a.id==source).unwrap()).unwrap();let g=|steps|Geometry::StoneModifiers(Stack{source:Source::Cube{source:source.clone()},steps});
    let b=geometry::evaluate(&d,&g(vec![bypass(chip()),bypass(bevel())]),t()).unwrap();assert_eq!(b.mesh.1,raw.1);assert!(b.mesh.0.iter().zip(&raw.0).all(|(a,b)|(0..3).all(|k|(f64::from(a[k])-f64::from(b[k])*102.4).abs()<1e-5)));
    let geom=geometry::evaluate(&d,&g(vec![chip(),bevel(),recess()]),t()).unwrap();check(&geom);assert!(volume(&geom)<volume(&b));
    let(d,sphere)=primitives::add(&d,"sphere").unwrap();let source=d.composition().layers.iter().find(|l|l.id==sphere).unwrap().source.clone().unwrap();assert!(geometry::evaluate(&d,&Geometry::StoneModifiers(Stack{source:Source::Cube{source},steps:vec![chip()]}),t()).is_err());
}
#[test]
fn stone_actual_typed_graph_source_and_editable_stack(){let d=fixture();let mut w=wf::new_workflow("stone-modifiers","Stone Modifiers");let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,"stone-shape").unwrap();w.nodes.push(n);let mut n=wf::new_node(&w,"profile_extrude");n.inputs[0]=Some(wf::Link{node:w.nodes.last().unwrap().id.clone(),port:"Profile".into()});n.modeling=Some(Settings::ProfileExtrude{depth:65.,animation:None,side_tint:[1.;3]});w.nodes.push(n);
    for(k,s)in[("fracture_chip",chip()),("edge_bevel",bevel()),("surface_deform",recess())]{let mut n=wf::new_node(&w,k);n.inputs[0]=Some(wf::Link{node:w.nodes.last().unwrap().id.clone(),port:"Geometry".into()});n.modeling=Some(Settings::StoneModifier{step:s});w.nodes.push(n);}let mut n=wf::new_node(&w,"geometry_output");n.inputs[0]=Some(wf::Link{node:w.nodes.last().unwrap().id.clone(),port:"Geometry".into()});let sink=n.id.clone();w.nodes.push(n);
    let (mut built,_)=wf::build(&d,&w,&sink).unwrap();let g=built.assets.iter().find_map(geometry::recipe).unwrap();let Geometry::StoneModifiers(stack)=g else{panic!()};assert_eq!(stack.steps.len(),3);assert_eq!(geometry::evaluate(&built,g,t()).unwrap().mesh,evaluate(&d,vec![chip(),bevel(),recess()]).mesh);let mut book=wf::read(&d).unwrap();book.workflows.push(w);wf::store(&mut built,&book).unwrap();assert!(built.required_features.iter().any(|f|f==stone::FEATURE));assert_eq!(Document::parse(&built.serialize().unwrap()).unwrap(),built);
}
fn scene(d:&Document,steps:Vec<Step>)->(Document,String){let (mut scene,layer)=geometry::add_recipe(d,recipe(steps)).unwrap();let l=scene.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[320.,200.,0.];tr.rotation=[20.,31.,-8.];tr.scale=[1.5;3];let mut s=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.38,0.36,0.32],roughness:0.88,smooth:true,..Default::default()};if scene.assets.iter().any(|a|a.id=="stone-albedo"){s.texture=Some("stone-albedo".into());s.mapping.projection=aetherflow_headless::mesh_texture::Projection::Triplanar;s.mapping.scale=[1.;2];}lighting::set(&mut scene,&layer,s,lighting::Light{ambient:0.26,intensity:1.8,direction:[0.85,-0.3,0.52],..Default::default()}).unwrap();editor::feature(&mut scene,"render-engine-properties.v1");scene.composition_mut().render_engine.final_render.geometry_ao=true;(scene,layer)}
fn draw(scene:&Document)->render::Image{render::at_time_gpu_cancelable(scene,t(),&||false).unwrap().readback_image().unwrap()}
fn save(scene:&Document,im:&render::Image,name:&str){if let Some(dir)=std::env::var_os("AF_STONE_PROOFS"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();let path=dir.join(format!("{name}.afp"));aetherflow_headless::storage::SaveTarget::new(path.clone()).unwrap().save(scene,aetherflow_headless::storage::Fault::None).unwrap();let d=aetherflow_headless::storage::open(&path).unwrap();assert_eq!(draw(&d).pixels,im.pixels);std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(im).unwrap()).unwrap();}}
#[test]
#[ignore="actual native GPU silhouette, cut faces, localized recess and caster/secondary coverage"]
fn stone_native_gpu_silhouette_real_recess_and_shadow(){let mut d=fixture();if let(Some(src),Some(root))=(std::env::var_os("AF_STONE_ALBEDO"),std::env::var_os("AF_STONE_PROOFS")){let root=std::path::PathBuf::from(root).join("Media");std::fs::create_dir_all(&root).unwrap();d.assets.push(aetherflow_headless::media::import(std::path::Path::new(&src),&root,"stone-albedo".into()).unwrap());editor::feature(&mut d,"media-sources.v1");}
    let mut result=vec![];for(name,steps)in[("base",vec![bypass(chip()),bypass(bevel()),bypass(recess())]),("chipped",vec![chip()]),("beveled",vec![chip(),bevel()]),("recessed",vec![chip(),bevel(),recess()])]{let (mut scene,layer)=scene(&d,steps);scene.composition_mut().render_engine.final_render.scene_reflections=true;let capture=aetherflow_headless::profile_capture::begin();let im=draw(&scene);let report=capture.finish_report();assert!(report.counters.iter().any(|c|c.label=="3D opaque shadow/AO faces"&&c.sum>0));assert!(report.counters.iter().any(|c|c.label=="3D reflection and refraction faces"&&c.sum>0));save(&scene,&im,name);result.push((scene,layer,im));}
    let changed=result[0].2.pixels.iter().zip(&result[1].2.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();assert!(changed>50,"actual altered cut silhouette {changed}");let inside=result[2].2.pixels.iter().zip(&result[3].2.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.01)).count();assert!(inside>200,"actual local interior recess {inside}");
    let (mut caster,_,_)=result.remove(3);let (mut caster,recv)=primitives::add(&caster,"cube").unwrap();let l=caster.composition_mut().layers.iter_mut().find(|x|x.id==recv).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[320.,200.,-120.];tr.rotation=[0.;3];tr.scale=[3.2,2.0,0.01];lighting::set(&mut caster,&recv,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.68;3],roughness:0.9,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();let (mut caster,light)=aetherflow_headless::scene_lights::create(&caster,aetherflow_headless::scene_lights::Kind::Point).unwrap();let l=caster.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().position=[120.,115.,180.];l.light.as_mut().unwrap().distance=800.;l.light.as_mut().unwrap().intensity=1.;l.light.as_mut().unwrap().shadows=true;
    let actual=draw(&caster);save(&caster,&actual,"recessed-receiver-shadow");let (plain,_,primary)=&result[0];let mut control=caster.clone();let id=control.assets.iter().find(|a|matches!(geometry::recipe(a),Some(Geometry::StoneModifiers(_)))).unwrap().id.clone();let prior=plain.assets.iter().find_map(geometry::recipe).unwrap().clone();let asset=control.assets.iter().find(|a|a.id==id).unwrap().clone();let mut p=asset.primitive.unwrap();p.geometry=Some(prior);control=primitives::edit_source(&control,&id,asset.name,p).unwrap();let baseline=draw(&control);save(&control,&baseline,"base-receiver-shadow");let touched=baseline.pixels.iter().zip(&actual.pixels).enumerate().filter(|(i,(a,b))|primary.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.004).count();assert!(touched>20);println!("Native changed cut silhouette {changed}, recessed interior {inside}, external shadow receiver {touched}");
    let mut session=Session::new(d.clone()).unwrap();let rev=session.apply(session.revision(),&[Command::ReplaceDocument{document:caster.clone()}]).unwrap();let rev=session.undo(rev).unwrap();assert_eq!(session.snapshot().document,d);session.redo(rev).unwrap();assert_eq!(session.snapshot().document,caster);
}
#[test]
#[ignore="native GPU raking-light comparison of localized actual cap depression, not a stylized art render"]
fn stone_native_grazing_recess_proof(){
    let d=fixture();let mut cut=chip();if let Step::FractureChip{count,depth,scale,..}=&mut cut{*count=1;*depth=18.;*scale=2.1;}
    let mut dent=recess();if let Step::SurfaceDeform{depth,subdivisions,recess,..}=&mut dent{*depth=12.;*subdivisions=3;*recess=Some(Recess{focus:[0.,0.],radius:0.55});}
    let mut images=vec![];
    for(name,steps)in[("grazing-before",vec![cut.clone(),bevel(),bypass(dent.clone())]),("grazing-recess",vec![cut.clone(),bevel(),dent.clone()])]{
        let (mut d,id)=scene(&d,steps);let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.rotation=[8.,18.,-7.];tr.scale=[1.6;3];
        lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72,0.68,0.6],roughness:0.86,smooth:false,..Default::default()},lighting::Light{ambient:0.06,intensity:0.,..Default::default()}).unwrap();
        let (mut d,light)=aetherflow_headless::scene_lights::create(&d,aetherflow_headless::scene_lights::Kind::Point).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().position=[520.,135.,100.];let ls=l.light.as_mut().unwrap();ls.distance=520.;ls.intensity=0.65;ls.shadows=true;
        let im=draw(&d);save(&d,&im,name);images.push(im);}
    let n=images[0].pixels.iter().zip(&images[1].pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|k|(a[k]-b[k]).abs()>0.02)).count();assert!(n>300);println!("Raking-light actual local recess changed {n} pixels");
}
fn fissure_step()->Step{
    use stone::{GrooveKnot as K,GroovePath as P};
    Step::FissureGroove{id:"fracture-line".into(),paths:vec![P{knots:vec![
        K::new([-0.96,-0.60],12.,2.),K::new([-0.55,-0.38],16.,4.),K::new([-0.22,-0.6],12.,5.),K::new([0.2,-0.2],13.,5.),K::new([0.72,-0.4],12.,3.5),K::new([1.,-0.22],10.,3.)]},P{knots:vec![K::new([0.2,-0.2],11.,4.),K::new([0.02,0.04],10.,3.),K::new([-0.1,0.4],9.,1.5)]}],seed:419,irregularity:0.32,profile:1.0,planar_cap:false,bypass:false}
}
#[test]
fn stone_fissure_actual_branched_mesh_and_bypass_reopen(){
    let d=fixture();let original=d.assets.clone();let before=evaluate(&d,vec![chip(),bevel()]);let bypassed=evaluate(&d,vec![chip(),bevel(),bypass(fissure_step())]);assert_eq!(before.mesh,bypassed.mesh);assert_eq!(before.uvs,bypassed.uvs);assert_eq!(before.normals,bypassed.normals);
    let actual=evaluate(&d,vec![chip(),bevel(),fissure_step()]);check(&actual);assert!(actual.mesh.1.len()>before.mesh.1.len()*2&&actual.mesh.1.len()<=8192);assert!(volume(&actual)<volume(&before));
    // Actual depressions follow a long local path plus upper branch, while
    // intact front witnesses far from the groove remain geometrically flat.
    let near=|x:f32,y:f32|actual.mesh.0.iter().any(|v|(v[0]-x).abs()<8.&&(v[1]-y).abs()<8.&&v[2]< -0.7&&v[2]>-12.);
    assert!(near(132.,-90.));assert!(near(112.,-72.));assert!(near(99.,-45.));assert!(actual.mesh.0.iter().any(|p|p[2].abs()<1e-7&&p[1]>-30.));
    let same=evaluate(&d,vec![chip(),bevel(),fissure_step()]);assert!(std::sync::Arc::ptr_eq(&same,&actual));assert_eq!(d.assets,original);
    let mut edit=fissure_step();if let Step::FissureGroove{paths,..}=&mut edit{paths[1].knots[1].point=[0.18,0.19];paths[1].knots[1].depth=3.5;}
    let edited=evaluate(&d,vec![chip(),bevel(),edit]);check(&edited);assert_ne!(edited.mesh.0,actual.mesh.0);
    let(built,_)=geometry::add_recipe(&d,recipe(vec![chip(),bevel(),fissure_step()])).unwrap();let reopened=Document::parse(&built.serialize().unwrap()).unwrap();let g=reopened.assets.iter().find_map(geometry::recipe).unwrap();assert_eq!(geometry::evaluate(&reopened,g,t()).unwrap().mesh,actual.mesh);assert!(built.required_features.iter().any(|f|f==stone::FISSURE_FEATURE));
    let mut missing=built.clone();missing.required_features.retain(|f|f!=stone::FISSURE_FEATURE);assert!(missing.validate().is_err());
    let mut invalid=fissure_step();if let Step::FissureGroove{paths,..}=&mut invalid{paths[0].knots[0].depth=100.;}assert!(geometry::evaluate(&d,&recipe(vec![invalid]),t()).is_err());
    let mut invalid=fissure_step();if let Step::FissureGroove{paths,..}=&mut invalid{paths[0].knots[1].point=paths[0].knots[0].point;}assert!(geometry::evaluate(&d,&recipe(vec![invalid]),t()).is_err());
    assert!(geometry::evaluate(&d,&recipe(vec![recess(),fissure_step()]),t()).is_err());
    println!("Actual fissure mesh {} triangles; volume {} → {}",actual.mesh.1.len(),volume(&before),volume(&actual));
}
#[test]
fn stone_fissure_native_graph_modeling_and_project_undo(){
    let d=fixture();let mut w=wf::new_workflow("fissure-model","Branched Stone");let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,"stone-shape").unwrap();w.nodes.push(n);let mut n=wf::new_node(&w,"profile_extrude");n.inputs[0]=Some(wf::Link{node:w.nodes.last().unwrap().id.clone(),port:"Profile".into()});n.modeling=Some(Settings::ProfileExtrude{depth:65.,animation:None,side_tint:[1.;3]});w.nodes.push(n);
    for(k,s)in[("fracture_chip",chip()),("edge_bevel",bevel()),("fissure_groove",fissure_step())]{let mut n=wf::new_node(&w,k);n.inputs[0]=Some(wf::Link{node:w.nodes.last().unwrap().id.clone(),port:"Geometry".into()});n.modeling=Some(Settings::StoneModifier{step:s});w.nodes.push(n);}let mut n=wf::new_node(&w,"geometry_output");n.inputs[0]=Some(wf::Link{node:w.nodes.last().unwrap().id.clone(),port:"Geometry".into()});let sink=n.id.clone();w.nodes.push(n);
    let(mut built,_)=wf::build(&d,&w,&sink).unwrap();let g=built.assets.iter().find_map(geometry::recipe).unwrap();assert_eq!(geometry::evaluate(&built,g,t()).unwrap().mesh,evaluate(&d,vec![chip(),bevel(),fissure_step()]).mesh);let mut book=wf::read(&d).unwrap();book.workflows.push(w);wf::store(&mut built,&book).unwrap();assert!(built.required_features.iter().any(|f|f==stone::FISSURE_FEATURE));assert_eq!(Document::parse(&built.serialize().unwrap()).unwrap(),built);
    let mut s=Session::new(d.clone()).unwrap();let rev=s.apply(s.revision(),&[Command::ReplaceDocument{document:built.clone()}]).unwrap();let rev=s.undo(rev).unwrap();assert_eq!(s.snapshot().document,d);s.redo(rev).unwrap();let mut expected=built.clone();expected.active_composition=Some(d.composition().id.clone());assert_eq!(s.snapshot().document,expected);
}
fn fissure_scene(base:&Document,active:bool)->(Document,String){
    let(mut scene,id)=scene(base,vec![chip(),bevel(),if active{fissure_step()}else{bypass(fissure_step())}]);let l=scene.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.rotation=[7.,20.,-5.];tr.scale=[1.55;3];
    let mut s=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72,0.68,0.6],roughness:0.54,smooth:true,..Default::default()};if scene.assets.iter().any(|a|a.id=="stone-albedo"){s.texture=Some("stone-albedo".into());s.mapping.projection=aetherflow_headless::mesh_texture::Projection::Triplanar;s.mapping.scale=[1.;2];}
    lighting::set(&mut scene,&id,s,lighting::Light{ambient:0.10,intensity:0.,..Default::default()}).unwrap();let (mut scene,light)=aetherflow_headless::scene_lights::create(&scene,aetherflow_headless::scene_lights::Kind::Point).unwrap();let l=scene.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().position=[510.,115.,100.];let ls=l.light.as_mut().unwrap();ls.distance=520.;ls.intensity=0.65;ls.shadows=true;
    (scene,id)
}
#[test]
#[ignore="actual GPU branched geometry fissure, silhouette, depth/shadow, motion proxy and exact parked frame"]
fn stone_fissure_native_gpu_adaptive_and_shadow(){
    let mut base=fixture();if let(Some(src),Some(root))=(std::env::var_os("AF_STONE_ALBEDO"),std::env::var_os("AF_STONE_PROOFS")){let root=std::path::PathBuf::from(root).join("Media");std::fs::create_dir_all(&root).unwrap();base.assets.push(aetherflow_headless::media::import(std::path::Path::new(&src),&root,"stone-albedo".into()).unwrap());editor::feature(&mut base,"media-sources.v1");}
    let (before,_)=fissure_scene(&base,false);let (after,_)=fissure_scene(&base,true);let flat=draw(&before);save(&before,&flat,"fissure-before");
    let capture=aetherflow_headless::profile_capture::begin();let im=draw(&after);let report=capture.finish_report();save(&after,&im,"fissure-after");let faces=report.counters.iter().find(|c|c.label=="3D world faces / visible").unwrap().sum;
    let changed=flat.pixels.iter().zip(&im.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.012)).count();let silhouette=flat.pixels.iter().zip(&im.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();assert!(changed>500);assert!(silhouette>0);
    let mut moving=after.clone();render::request_cpu_projected_preview(&mut moving);aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut moving);
    let capture=aetherflow_headless::profile_capture::begin();let proxy=render::at_time_gpu_preview_cancelable(&moving,t(),4,&||false).unwrap().readback_image().unwrap();let report=capture.finish_report();let motion=report.counters.iter().find(|c|c.label=="3D world faces / visible").unwrap().sum;assert!(motion<faces,"motion {motion}, final {faces}");assert!(!report.counters.iter().any(|v|v.label=="3D fissure motion full-detail fallback"&&v.sum>0));
    let mut plain=before.clone();render::request_cpu_projected_preview(&mut plain);let flat_proxy=render::at_time_gpu_preview_cancelable(&plain,t(),4,&||false).unwrap().readback_image().unwrap();assert!(proxy.pixels.iter().zip(&flat_proxy.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.006)).count()>20);
    let capture=aetherflow_headless::profile_capture::begin();let parked=draw(&after);let report=capture.finish_report();assert_eq!(parked.pixels,im.pixels);assert!(report.counters.iter().any(|c|c.label=="3D fissure local geometry cache hit"&&c.sum>0));
    let cpu=render::at_time(&after,t()).unwrap();let alpha=cpu.pixels.iter().zip(&im.pixels).map(|(a,b)|(a[3]-b[3]).abs()).sum::<f32>()/cpu.pixels.len()as f32;assert!(alpha<0.02);
    let mut with_receiver=vec![];for (name,mut d)in [("fissure-shadow-before",before),("fissure-shadow-after",after)]{let l=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();l.object_transform.as_mut().unwrap().position=[120.,150.,300.];let ls=l.light.as_mut().unwrap();ls.distance=800.;ls.intensity=0.8;ls.shadows=true;let (mut d,recv)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==recv).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[320.,200.,-135.];tr.rotation=[0.;3];tr.scale=[3.2,2.1,0.01];lighting::set(&mut d,&recv,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.62;3],roughness:0.9,..Default::default()},lighting::Light{ambient:0.0,intensity:0.,..Default::default()}).unwrap();let rx=draw(&d);save(&d,&rx,name);with_receiver.push(rx);}
    let shadow=with_receiver[0].pixels.iter().zip(&with_receiver[1].pixels).enumerate().filter(|(i,(a,b))|flat.pixels[*i][3]<0.01&&im.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.003).count();println!("Actual fissure final {faces} motion {motion}, {changed} shaded interior, {silhouette} silhouette, {shadow} external shadow pixels, CPU/GPU alpha MAE {alpha}");assert!(shadow>0);
}

#[test]
fn linked_stone_graph_shared_identity_edit_undo_reopen_and_refusal(){
    use aetherflow_headless::modeling_nodes as mn;
    let (mut d,layer)=fissure_scene(&fixture(),true);
    let asset=d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let mut copy=d.composition().layers.iter().find(|l|l.id==layer).unwrap().clone();
    copy.id="shared-stone-instance".into();copy.name="Shared instance".into();
    copy.object_transform.as_mut().unwrap().position[0]+=160.;
    d.composition_mut().layer_order.push(copy.id.clone());d.composition_mut().layers.push(copy);
    d.validate().unwrap();
    let g=geometry::recipe(d.assets.iter().find(|a|a.id==asset).unwrap()).unwrap().clone();
    let original=geometry::evaluate(&d,&g,t()).unwrap();
    let (linked,id)=mn::attach_source_graph(&d,&asset).unwrap();
    assert_eq!(linked.assets,d.assets);assert_eq!(linked.compositions,d.compositions);
    assert_eq!(mn::source_workflow(&linked,&asset).as_deref(),Some(id.as_str()));
    assert_eq!(mn::attach_source_graph(&linked,&asset).unwrap(),(linked.clone(),id.clone()));
    let mut b=wf::read(&linked).unwrap();
    let w=b.workflows.iter_mut().find(|w|w.id==id).unwrap();
    assert_eq!(w.nodes.iter().map(|n|n.kind.as_str()).collect::<Vec<_>>(),vec!["object","profile_extrude","fracture_chip","edge_bevel","fissure_groove","geometry_output"]);
    let n=w.nodes.iter_mut().find(|n|n.kind=="fissure_groove").unwrap();
    let Some(Settings::StoneModifier{step:Step::FissureGroove{bypass,..}})=&mut n.modeling else{panic!()};*bypass=true;
    let mut edited=linked.clone();wf::store(&mut edited,&b).unwrap();edited.validate().unwrap();
    assert_eq!(edited.compositions,linked.compositions);assert_ne!(geometry::recipe(edited.assets.iter().find(|a|a.id==asset).unwrap()).unwrap(),&g);
    let new=geometry::evaluate(&edited,geometry::recipe(edited.assets.iter().find(|a|a.id==asset).unwrap()).unwrap(),t()).unwrap();assert_ne!(new.mesh,original.mesh);
    assert_eq!(edited.assets.iter().find(|a|a.id=="stone-shape"),d.assets.iter().find(|a|a.id=="stone-shape"));
    assert_eq!(edited,Document::parse(&edited.serialize().unwrap()).unwrap());
    // A raw edit to the cached source cannot silently bypass graph authority.
    let mut stale=edited.clone();stale.assets.iter_mut().find(|a|a.id==asset).unwrap().primitive.as_mut().unwrap().geometry=Some(g);assert!(stale.validate().is_err());
    let mut bad=b.clone();bad.workflows.retain(|w|w.id!=id);let mut refused=edited.clone();assert!(wf::store(&mut refused,&bad).is_err());assert_eq!(refused,edited);
    let mut bad=b.clone();let w=bad.workflows.iter_mut().find(|w|w.id==id).unwrap();w.nodes.last_mut().unwrap().inputs[0]=None;assert!(wf::store(&mut refused,&bad).is_err());assert_eq!(refused,edited);
    let mut session=Session::new(linked.clone()).unwrap();let rev=session.apply(session.revision(),&[Command::ReplaceDocument{document:edited.clone()}]).unwrap();let rev=session.undo(rev).unwrap();assert_eq!(session.document(),&linked);session.redo(rev).unwrap();assert_eq!(session.document(),&edited);
}

#[test]
#[ignore="Native GPU primary, silhouette and shadow with actual attached graph edit, exact native legacy oracle"]
fn linked_stone_graph_gpu_primary_shadow_reopen(){
    use aetherflow_headless::modeling_nodes as mn;
    let (before,layer)=fissure_scene(&fixture(),false);let asset=before.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let (linked,id)=mn::attach_source_graph(&before,&asset).unwrap();assert_eq!(draw(&linked).pixels,draw(&before).pixels);
    let mut b=wf::read(&linked).unwrap();let w=b.workflows.iter_mut().find(|w|w.id==id).unwrap();
    let Some(Settings::StoneModifier{step:Step::FissureGroove{bypass,..}})=&mut w.nodes.iter_mut().find(|n|n.kind=="fissure_groove").unwrap().modeling else{panic!()};*bypass=false;
    let mut edited=linked.clone();wf::store(&mut edited,&b).unwrap();let direct=draw(&edited);
    let (expected,_)=fissure_scene(&fixture(),true);assert_eq!(direct.pixels,draw(&expected).pixels);
    assert!(direct.pixels.iter().zip(draw(&linked).pixels.iter()).filter(|(a,b)|a!=b).count()>500);
    save(&edited,&direct,"linked-geometry-fissure-after");
    let orig=draw(&linked);save(&linked,&orig,"linked-geometry-fissure-before");
    let receiver=|mut d:Document|{let l=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();l.object_transform.as_mut().unwrap().position=[120.,150.,300.];let ls=l.light.as_mut().unwrap();ls.distance=800.;ls.intensity=0.8;ls.shadows=true;let (mut d,recv)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==recv).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[320.,200.,-135.];tr.rotation=[0.;3];tr.scale=[3.2,2.1,0.01];lighting::set(&mut d,&recv,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.62;3],roughness:0.9,..Default::default()},lighting::Light{ambient:0.0,intensity:0.,..Default::default()}).unwrap();d};
    let a=receiver(linked);let aa=draw(&a);let z=receiver(edited);let zz=draw(&z);
    let shadow=aa.pixels.iter().zip(&zz.pixels).enumerate().filter(|(i,(a,b))|orig.pixels[*i][3]<0.01&&direct.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.003).count();
    assert!(shadow>0);assert_eq!(zz.pixels,draw(&receiver(expected)).pixels);println!("Linked native graph external caster changes {shadow}");
    save(&a,&aa,"linked-geometry-shadow-before");save(&z,&zz,"linked-geometry-shadow-after");
}

// Exact artist target outline (R46 one-stone close-up), untextured
// so actual geometry and directional illumination can be inspected.
fn directed_fixture()->Document{
    let mut d=fixture();
    let a=d.assets.iter_mut().find(|a|a.id=="stone-shape").unwrap();a.size=[167.71509433962257,260.1372641509434];
    a.path_geometry.as_mut().unwrap().points=[[-4.,6.6],[162.11509433962257,-1.2],[171.71509433962257,258.8372641509434],[5.4,252.33726415094338]].into_iter().flat_map(|p|[p;3]).collect();
    d
}
fn directional_step()->Step{
    use stone::{GrooveKnot as K,GroovePath as P};
    Step::DirectionalFacet{id:"sheared-ledge".into(),paths:vec![
        P{knots:vec![K::new([0.31,-0.61],32.,6.),K::new([0.26,-0.68],40.,9.),K::new([0.31,-0.75],42.,9.),K::new([0.40,-0.81],36.,8.),K::new([0.54,-0.85],30.,5.)]}
    ],section:vec![[-1.,0.],[-0.72,0.2],[-0.20,1.],[0.12,0.88],[0.40,-0.38],[0.64,-0.18],[1.,0.]],taper:0.12,bypass:false}
}
fn directional_recipe(active:bool)->Geometry{
    Geometry::StoneModifiers(Stack{source:Source::Profile{shape:"stone-shape".into(),depth:70.},steps:vec![
        Step::FractureChip{id:"chip".into(),seed:1432,count:1,depth:18.,scale:1.8,irregularity:0.8,front_only:true,focus:Some([0.8,-0.85]),bypass:false},
        Step::EdgeBevel{id:"bevel".into(),width:0.8,segments:1,profile:None,bypass:false},
        if active{directional_step()}else{bypass(directional_step())}
    ]})
}
#[test]
fn directional_facet_exact_artist_outline_signed_height_welded_and_linked(){
    let d=directed_fixture();let a=geometry::evaluate(&d,&directional_recipe(false),t()).unwrap();let b=geometry::evaluate(&d,&directional_recipe(true),t()).unwrap();check(&b);
    assert!(b.mesh.1.len()<8192&&b.mesh.1.len()>a.mesh.1.len());
    let front=a.mesh.0.iter().map(|p|p[2]).fold(f32::NEG_INFINITY,f32::max);
    let vertices=b.mesh.1.iter().zip(&b.regions).filter(|(_,r)|**r==aetherflow_headless::procedural_geometry::Region::Front).flat_map(|(f,_)|f).map(|&i|b.mesh.0[i]).collect::<Vec<_>>();
    let hi=vertices.iter().map(|p|p[2]-front).fold(0.,f32::max);let lo=vertices.iter().map(|p|p[2]-front).fold(0.,f32::min);
    println!("actual signed front height {lo:.2} to {hi:.2}px, {} faces",b.mesh.1.len());assert!(hi>5.&&lo< -2.);
    assert!(b.mesh.0.iter().any(|p|p[2]>front+4.));assert!(b.mesh.0.iter().any(|p|p[2]==front));
    let (built,layer)=geometry::add_recipe(&d,directional_recipe(true)).unwrap();let asset=built.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let (linked,id)=aetherflow_headless::modeling_nodes::attach_source_graph(&built,&asset).unwrap();
    assert_eq!(built.assets,linked.assets);
    let mut book=wf::read(&linked).unwrap();
    let f=book.workflows.iter_mut().find(|w|w.id==id).unwrap().nodes.iter_mut().find(|n|n.kind=="directional_facet").unwrap();
    let Some(Settings::StoneModifier{step:Step::DirectionalFacet{bypass,..}})=&mut f.modeling else{panic!()};*bypass=true;
    let mut edit=linked.clone();wf::store(&mut edit,&book).unwrap();edit.validate().unwrap();let g=geometry::recipe(edit.assets.iter().find(|a|a.id==asset).unwrap()).unwrap();
    assert_eq!(geometry::evaluate(&edit,g,t()).unwrap().mesh,a.mesh);
    assert_eq!(Document::parse(&linked.serialize().unwrap()).unwrap(),linked);
    let mut invalid=directional_recipe(true);let Geometry::StoneModifiers(s)=&mut invalid else{panic!()};let Step::DirectionalFacet{paths,..}=s.steps.last_mut().unwrap()else{panic!()};paths[0].knots[0].depth=100.;assert!(geometry::evaluate(&d,&invalid,t()).is_err());
}
fn directed_scene(active:bool)->(Document,String){
    let (mut d,id)=geometry::add_recipe(&directed_fixture(),directional_recipe(active)).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[320.,200.,0.];tr.rotation=[0.65,0.8,-1.44];tr.scale=[1.4;3];
    let s=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.38,0.42,0.47],roughness:0.47,smooth:true,..Default::default()};
    lighting::set(&mut d,&id,s,lighting::Light{ambient:0.08,intensity:0.,..Default::default()}).unwrap();
    let(mut d,light)=aetherflow_headless::scene_lights::create(&d,aetherflow_headless::scene_lights::Kind::Point).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().position=[125.,120.,85.];let ls=l.light.as_mut().unwrap();ls.distance=500.;ls.intensity=0.92;ls.shadows=true;editor::feature(&mut d,"render-engine-properties.v1");(d,id)
}
#[test]
#[ignore="Actual GPU front-normal directional facet, grazing-light highlight, motion and linked native source"]
fn directional_facet_native_grazing_shadow_and_preview(){
    let (before,_)=directed_scene(false);let (after,id)=directed_scene(true);let asset=after.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
    let (after,_)=aetherflow_headless::modeling_nodes::attach_source_graph(&after,&asset).unwrap();
    let a=draw(&before);let capture=aetherflow_headless::profile_capture::begin();let b=draw(&after);let report=capture.finish_report();let faces=report.counters.iter().find(|c|c.label=="3D world faces / visible").unwrap().sum;
    let bright=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&b[0]>a[0]+0.035).count();
    let darker=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&b[0]<a[0]-0.015).count();
    println!("Actual directional facet brightened {bright}, darker {darker}");assert!(bright>20&&darker>20);
    save(&before,&a,"directional-facet-before");save(&after,&b,"directional-facet-after");
    let mut motion=after.clone();render::request_cpu_projected_preview(&mut motion);aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut motion);
    let capture=aetherflow_headless::profile_capture::begin();let _=render::at_time_gpu_preview_cancelable(&motion,t(),4,&||false).unwrap().readback_image().unwrap();let report=capture.finish_report();let mf=report.counters.iter().find(|c|c.label=="3D world faces / visible").unwrap().sum;assert!(mf<faces,"motion {mf} vs parked {faces}");assert_eq!(draw(&after).pixels,b.pixels);
    // Separate oblique camera / receiver for true cast silhouette and height.
    fn receiver(mut d:Document)->Document{
        let l=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();l.object_transform.as_mut().unwrap().position=[120.,150.,300.];let ls=l.light.as_mut().unwrap();ls.distance=800.;ls.intensity=0.8;ls.shadows=true;
        let l=d.composition_mut().layers.iter_mut().find(|l|l.scene_3d&&l.light.is_none()).unwrap();l.object_transform.as_mut().unwrap().rotation=[28.,40.,-10.];
        let (mut d,recv)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==recv).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[320.,200.,-135.];tr.scale=[3.2,2.1,0.01];lighting::set(&mut d,&recv,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.62;3],roughness:0.9,..Default::default()},lighting::Light{ambient:0.0,intensity:0.,..Default::default()}).unwrap();d
    }
    let a=receiver(before);let b=receiver(after);let ar=draw(&a);let br=draw(&b);
    save(&a,&ar,"directional-facet-receiver-before");save(&b,&br,"directional-facet-receiver-after");assert!(ar.pixels.iter().zip(&br.pixels).filter(|(a,b)|a!=b).count()>100);
    // Compare actual on/off cast shadows on an independent receiver outside
    // the projected opaque stone. Shadow changes on shared transparent
    // object-only pixels cannot arise from the primary material normal.
    let object_only=|mut d:Document|{let id=d.composition().layer_order.last().unwrap().clone();d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().visible=false;draw(&d)};
    let oa=object_only(a.clone());let ob=object_only(b.clone());
    let external=ar.pixels.iter().zip(&br.pixels).enumerate().filter(|(i,(a,b))|oa.pixels[*i][3]<0.01&&ob.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.001).count();
    let mut ash=a.clone();let mut bsh=b.clone();ash.composition_mut().render_engine.final_render.direct_shadows=false;bsh.composition_mut().render_engine.final_render.direct_shadows=false;
    let ash=draw(&ash);let bsh=draw(&bsh);
    let direct=ar.pixels.iter().zip(&br.pixels).enumerate().filter(|(i,(a,b))|((a[0]-b[0])-(ash.pixels[*i][0]-bsh.pixels[*i][0])).abs()>0.003).count();
    println!("Directional facet actual shadow differences {direct}; external receiver {external}");assert!(direct>20);
    if external>0{assert!(ash.pixels.iter().zip(&bsh.pixels).enumerate().filter(|(i,(a,b))|oa.pixels[*i][3]<0.01&&ob.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.001).count()==0);}

}

fn shoulder_step()->Step{
    let data=[([0.465,-0.49],0.),([0.45,-0.56],1.7),([0.468,-0.627],2.5),([0.525,-0.685],2.4),([0.61,-0.733],2.1),([0.69,-0.735],0.)];
    Step::FractureShoulder{id:"native-shoulder".into(),smooth_seams:vec![],rows:data.into_iter().map(|(point,h)|stone::ShoulderRow{point,section:vec![[-7.,0.],[-4.,-0.15*h],[-1.5,0.1*h],[0.,h],[1.8,0.75*h],[4.,0.55*h],[8.,0.]]}).collect(),bypass:false}
}
fn shoulder_recipe(active:bool)->Geometry{
    let mut r=directional_recipe(false);let Geometry::StoneModifiers(s)=&mut r else{panic!()};*s.steps.last_mut().unwrap()=if active{shoulder_step()}else{bypass(shoulder_step())};r
}
#[test]
fn native_fracture_shoulder_conforming_artist_profile_and_graph(){
    let d=directed_fixture();let a=geometry::evaluate(&d,&shoulder_recipe(false),t()).unwrap();let b=geometry::evaluate(&d,&shoulder_recipe(true),t()).unwrap();check(&b);
    println!("actual shoulder {} triangles, base {}",b.mesh.1.len(),a.mesh.1.len());assert!(b.mesh.1.len()<512&&b.mesh.1.len()>a.mesh.1.len());
    let front=a.mesh.0.iter().map(|p|p[2]).fold(f32::NEG_INFINITY,f32::max);assert!(b.mesh.0.iter().any(|p|p[2]>front+2.));assert!(b.mesh.0.iter().any(|p|p[2]<front-0.3&&p[2]>front-0.5));
    // Same actual authored crease topology: selectively smooth only two
    // internal section seams. Geometry/UVs/face count stay exact, while
    // the narrow shoulder shading normals genuinely share those bands.
    let mut rounded=shoulder_recipe(true);let Geometry::StoneModifiers(stack)=&mut rounded else{panic!()};
    let Step::FractureShoulder{smooth_seams,..}=stack.steps.last_mut().unwrap() else{panic!()};*smooth_seams=vec![3,4];
    let smooth=geometry::evaluate(&d,&rounded,t()).unwrap();check(&smooth);
    assert_eq!(*smooth.mesh,*b.mesh);assert_eq!(*smooth.uvs,*b.uvs);
    assert!(smooth.normals.iter().zip(&b.normals).any(|(a,b)|a!=b));
    let used=b.mesh.1.iter().flat_map(|f|*f).collect::<std::collections::BTreeSet<_>>();assert_eq!(used.len(),b.mesh.0.len());

    let (built,layer)=geometry::add_recipe(&d,shoulder_recipe(true)).unwrap();let asset=built.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();let (linked,id)=aetherflow_headless::modeling_nodes::attach_source_graph(&built,&asset).unwrap();
    let mut b=wf::read(&linked).unwrap();let n=b.workflows.iter_mut().find(|w|w.id==id).unwrap().nodes.iter_mut().find(|n|n.kind=="fracture_shoulder").unwrap();
    let Some(Settings::StoneModifier{step:Step::FractureShoulder{bypass,..}})=&mut n.modeling else{panic!()};*bypass=true;
    let mut changed=linked.clone();wf::store(&mut changed,&b).unwrap();assert_eq!(geometry::evaluate(&changed,geometry::recipe(changed.assets.iter().find(|a|a.id==asset).unwrap()).unwrap(),t()).unwrap().mesh,a.mesh);
    let mut bad=shoulder_recipe(true);let Geometry::StoneModifiers(s)=&mut bad else{panic!()};let Step::FractureShoulder{rows,..}=s.steps.last_mut().unwrap()else{panic!()};rows[2].section[3][1]=100.;assert!(geometry::evaluate(&d,&bad,t()).is_err());
    assert_eq!(Document::parse(&linked.serialize().unwrap()).unwrap(),linked);
}
#[test]
#[ignore="actual native GPU conforming shoulder with linked source, exact warm viewport, and geometric light A/B"]
fn native_fracture_shoulder_grazing_light_preview(){
    let (mut before,id)=directed_scene(false);let asset=before.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
    // Controlled fixture uses same native evaluated source and shared
    // primitive path as actual user graph; only the recipe differs.
    before.assets.iter_mut().find(|a|a.id==asset).unwrap().primitive.as_mut().unwrap().geometry=Some(shoulder_recipe(false));editor::feature(&mut before,stone::SHOULDER_FEATURE);
    let mut after=before.clone();after.assets.iter_mut().find(|a|a.id==asset).unwrap().primitive.as_mut().unwrap().geometry=Some(shoulder_recipe(true));after.validate().unwrap();
    let (after,_)=aetherflow_headless::modeling_nodes::attach_source_graph(&after,&asset).unwrap();
    let a=draw(&before);let b=draw(&after);let bright=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&b[0]>a[0]+0.045).count();let dark=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&b[0]<a[0]-0.02).count();println!("Shoulder native geometry light bright {bright}, dark {dark}");assert!(bright>10&&dark>10);
    save(&before,&a,"shoulder-before");save(&after,&b,"shoulder-after");
    let mut view=after.clone();render::request_cpu_projected_preview(&mut view);aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut view);
    let _=render::at_time_gpu_preview_cancelable(&view,t(),4,&||false).unwrap().readback_image().unwrap();assert_eq!(draw(&after).pixels,b.pixels);
    let receiver=|mut d:Document|{let l=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();l.object_transform.as_mut().unwrap().position=[120.,150.,300.];let ls=l.light.as_mut().unwrap();ls.distance=800.;ls.intensity=0.8;ls.shadows=true;let l=d.composition_mut().layers.iter_mut().find(|l|l.scene_3d&&l.light.is_none()).unwrap();l.object_transform.as_mut().unwrap().rotation=[28.,40.,-10.];
        let (mut d,id)=primitives::add(&d,"cube").unwrap();let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[320.,200.,-135.];tr.scale=[3.2,2.1,0.01];lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.62;3],roughness:0.9,..Default::default()},lighting::Light{ambient:0.0,intensity:0.,..Default::default()}).unwrap();d};
    let da=receiver(before);let db=receiver(after);let ar=draw(&da);let br=draw(&db);save(&da,&ar,"shoulder-receiver-before");save(&db,&br,"shoulder-receiver-after");
    let object_only=|mut d:Document|{let id=d.composition().layer_order.last().unwrap().clone();d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().visible=false;draw(&d)};let oa=object_only(da.clone());let ob=object_only(db.clone());
    let external=ar.pixels.iter().zip(&br.pixels).enumerate().filter(|(i,(a,b))|oa.pixels[*i][3]<0.01&&ob.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.001).count();
    let mut ash=da.clone();let mut bsh=db.clone();ash.composition_mut().render_engine.final_render.direct_shadows=false;bsh.composition_mut().render_engine.final_render.direct_shadows=false;let ash=draw(&ash);let bsh=draw(&bsh);
    let diff=ar.pixels.iter().zip(&br.pixels).enumerate().filter(|(i,(a,b))|((a[0]-b[0])-(ash.pixels[*i][0]-bsh.pixels[*i][0])).abs()>0.003).count();println!("Shoulder actual shadow diffs {diff}; external receiver {external}");assert!(diff>10);if external>0{assert!(ash.pixels.iter().zip(&bsh.pixels).enumerate().filter(|(i,(a,b))|oa.pixels[*i][3]<0.01&&ob.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.001).count()==0);}
}

#[test]
fn native_two_disjoint_fracture_shoulders_welded_and_independently_bypassed(){
 let d=directed_fixture();let mut r=shoulder_recipe(true);let Geometry::StoneModifiers(s)=&mut r else{panic!()};
 let second=Step::FractureShoulder{id:"opposite-long-seam".into(),smooth_seams:vec![1,4],rows:vec![([-0.64,0.45],0.),([-0.56,0.22],5.),([-0.48,-0.02],10.),([-0.40,-0.25],13.),([-0.38,-0.43],0.)].into_iter().map(|(point,h)|stone::ShoulderRow{point,section:vec![[-7.,0.],[-5.,-0.1*h],[-2.,-0.4*h],[0.,-h],[3.,-0.85*h],[6.,-0.3*h],[9.,0.]]}).collect(),bypass:false};s.steps.push(second);let both=geometry::evaluate(&d,&r,t()).unwrap();check(&both);
 let single=geometry::evaluate(&d,&shoulder_recipe(true),t()).unwrap();assert!(both.mesh.1.len()>single.mesh.1.len());
 let mut disabled=r.clone();let Geometry::StoneModifiers(s)=&mut disabled else{panic!()};*s.steps.last_mut().unwrap()=bypass(s.steps.last().unwrap().clone());let one=geometry::evaluate(&d,&disabled,t()).unwrap();assert_eq!(one.mesh,single.mesh);assert_eq!(one.uvs,single.uvs);
 let (built,l)=geometry::add_recipe(&d,r.clone()).unwrap();let src=built.composition().layers.iter().find(|l0|l0.id==l).unwrap().source.clone().unwrap();assert!(built.required_features.iter().any(|f|f==stone::MULTI_SHOULDER_FEATURE));let (linked,id)=aetherflow_headless::modeling_nodes::attach_source_graph(&built,&src).unwrap();let b=wf::read(&linked).unwrap();assert_eq!(b.workflows.iter().find(|w|w.id==id).unwrap().nodes.iter().filter(|n|n.kind=="fracture_shoulder").count(),2);assert_eq!(Document::parse(&linked.serialize().unwrap()).unwrap(),linked);
 let mut bad=r.clone();let Geometry::StoneModifiers(s)=&mut bad else{panic!()};let mut duplicate=s.steps[s.steps.len()-2].clone();duplicate.set_id("second overlapping".into());*s.steps.last_mut().unwrap()=duplicate;assert!(geometry::evaluate(&d,&bad,t()).is_err(),"duplicate overlap must refuse rather than merge");
 let mut rejected=linked.clone();rejected.required_features.retain(|f|f!=stone::MULTI_SHOULDER_FEATURE);assert!(rejected.validate().is_err());
 println!("two independently authored shoulders {} triangles single {} triangles; weld, alternate bypass, explicit required feature and overlapping patch refusal verified",both.mesh.1.len(),single.mesh.1.len());
}
