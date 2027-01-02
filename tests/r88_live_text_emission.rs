use aetherflow_headless as af;
use af::{editor,document::{Time,Track,Key},creative::{self,workflow::{self,Edit}},workflows as wf,session::{Session,Command}};
use serde_json::{json,Value};
fn t(n:i64)->Time{Time::new(n,1).unwrap()}
fn mk(id:&str)->af::document::Composition{
 let mut c=editor::blank().compositions.remove(0);c.id=id.into();c.name=id.into();c.width=96;c.height=64;c.duration=t(4);c.layers.clear();c.layer_order.clear();c
}
fn put(c:&mut af::document::Composition,l:af::document::Layer){c.layer_order.push(l.id.clone());c.layers.push(l);}
fn add(id:&str,kind:&str)->Value{json!({"action":"addNode","nodeId":id,"nodeKind":kind,"position":[0,0]})}
fn bind(id:&str,comp:&str)->Value{json!({"action":"bindComposition","nodeId":id,"compositionId":comp})}
fn wire(a:&str,p:&str,b:&str,q:&str)->Value{json!({"action":"connect","fromNode":a,"fromPort":p,"toNode":b,"toInput":q})}
fn material(emission:f64)->Value{json!({"action":"configure","nodeId":"mat","material":{"color":[1,1,1],"metallic":0,"roughness":0.5,"emission":emission}})}
fn edit(emission:f64)->Edit{serde_json::from_value(json!({"workflowId":"scrolling-screen","createName":"Native scrolling billboard","resolution":[96,64],"actions":[
 add("cube","primitive_source"),add("screen","composition"),bind("screen","screen-base"),add("mask","composition"),bind("mask","screen-mask"),add("mat","material"),material(emission),
 wire("screen","Layer","mat","Image"),wire("mask","Layer","mat","Emission Mask"),add("set","set_material"),wire("cube","Geometry","set","Geometry"),wire("mat","Material","set","Material"),add("out","geometry_output"),wire("set","Geometry","out","Geometry"),json!({"action":"createOutput","nodeId":"out"})]})).unwrap()}
#[test]
fn actual_scrolling_text_alpha_mask_emission_seek(){
 let dir=std::path::PathBuf::from(std::env::var_os("AF_TEXT_TEXTURE_PROOF").unwrap());std::fs::create_dir_all(&dir).unwrap();
 let mut d=editor::blank();d.composition_mut().width=192;d.composition_mut().height=144;d.composition_mut().duration=t(4);d.composition_mut().layers.clear();d.composition_mut().layer_order.clear();
 let style=af::text::TextSource{content:"N".into(),size:22.,..Default::default()};
 let (svg,size)=af::text::outlined_text_with_size(&style,96,64).unwrap();let path=dir.join("native-outline.svg");std::fs::write(&path,svg).unwrap();let mut item=af::media::import(&path,&dir,"glyph-asset".into()).unwrap();item.kind="text".into();item.size=size;d.assets.push(item);d.extensions.insert(af::text::EXT.into(),json!({"glyph-asset":style}));
 let mut txt=mk("scroll-source");let mut glyph=creative::solid("scroll-glyph".into(),"Editable sign".into(),size,[2.,20.],[1.;4],None);glyph.source=Some("glyph-asset".into());glyph.tracks=vec![Track{property:"sourceText".into(),interpolation:"hold".into(),keys:["N","A","B","N"].into_iter().enumerate().map(|(i,s)|Key{time:t(i as i64),value:json!(s),tangents:None}).collect()},Track{property:"position".into(),interpolation:"linear".into(),keys:[[2.,20.],[28.,20.],[58.,20.],[2.,20.]].into_iter().enumerate().map(|(i,v)|Key{time:t(i as i64),value:json!(v),tangents:None}).collect()}];put(&mut txt,glyph);
 let mut mask=mk("screen-mask");put(&mut mask,creative::solid("black".into(),"Opaque black emission-mask base".into(),[96.,64.],[0.,0.],[0.,0.,0.,1.],None));let mut instance=creative::solid("glyph-copy".into(),"Live transparent source comp".into(),[96.,64.],[0.,0.],[1.;4],None);instance.source=Some("scroll-source".into());put(&mut mask,instance);
 let mut screen=mk("screen-base");put(&mut screen,creative::solid("dark-screen".into(),"Opaque screen substrate".into(),[96.,64.],[0.,0.],[0.03,0.07,0.10,1.],None));d.compositions.extend([txt,mask,screen]);
 for f in ["project-items.v1","media-sources.v1","live-text.v1","source-text-keys.v1","eased-tracks.v1","composition-instances.v1","transform-2d.v1","blend-mattes.v1"]{editor::feature(&mut d,f);}
 d.validate().unwrap();let comp=d.composition().id.clone();
 let op=edit(5.);assert!(workflow::check_scope(&d,&comp,&op,&|id|id!="glyph-asset").is_err(),"transitive native text project asset must be authorized");
 let scope=workflow::check_scope(&d,&comp,&op,&|_|true);
 if std::env::var_os("AF_EXPECT_LEGACY_TEXT_REFUSAL").is_some(){assert!(scope.is_err());println!("Frozen legacy source correctly refuses the editable text comp, not baked");return;}
 scope.unwrap();let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(op)}]).unwrap();
 let mut authored=s.document().clone();let owner=af::live_geometry_output::owner(&authored,"scrolling-screen","out").unwrap();let obj=authored.composition_mut().layers.iter_mut().find(|x|x.id==owner.layer).unwrap().object_transform.as_mut().unwrap();obj.position=[96.,72.,0.];obj.scale=[0.5;3];obj.rotation=[0.,0.,0.];authored.validate().unwrap();
 assert!(af::lighting::surface(&authored,&owner.layer).unwrap().maps.workflow.contains_key("Emission Mask"));
 let book=wf::read(&authored).unwrap();let w=book.workflows.iter().find(|w|w.id=="scrolling-screen").unwrap();
 let mask=|time|wf::evaluate_image_branch_gpu_cancelable(&authored,w,"mask","Image",t(time),&||false).unwrap().readback_image().unwrap();
 let raw=|doc:&af::document::Document,time|af::render::at_time_gpu_preview_cancelable(doc,t(time),1,&||false).unwrap().readback_image().unwrap();
 let mut text_doc=authored.clone();text_doc.active_composition=Some("scroll-source".into());let transparent=raw(&text_doc,1);assert!(transparent.pixels.iter().any(|p|p[3]==0.)&&transparent.pixels.iter().any(|p|p[3]>0.&&p[3]<1.));
 let masks:Vec<_>=(0..4).map(mask).collect();for m in &masks{assert!(m.pixels.iter().all(|p|p[3]>=0.999));assert!(m.pixels.iter().any(|p|p[0]==0.));assert!(m.pixels.iter().any(|p|p[0]>0.&&p[0]<1.));}
 assert_ne!(masks[0].pixels,masks[1].pixels);assert_ne!(masks[1].pixels,masks[2].pixels);assert_eq!(masks[0].pixels,masks[3].pixels);
 let frames:Vec<_>=(0..4).map(|i|raw(&authored,i)).collect();assert_ne!(frames[0].pixels,frames[1].pixels);assert_ne!(frames[1].pixels,frames[2].pixels);assert_eq!(frames[0].pixels,frames[3].pixels);
 let mut off=Session::new(authored.clone()).unwrap();off.apply(off.revision(),&[Command::CreativeWorkflowEdit{composition:comp,edit:Box::new(serde_json::from_value(json!({"workflowId":"scrolling-screen","actions":[material(0.)]})).unwrap())}]).unwrap();assert_ne!(raw(off.document(),1).pixels,frames[1].pixels);assert_eq!(raw(off.document(),0).pixels,raw(off.document(),1).pixels);
 for i in [2,1,3,0]{assert_eq!(raw(&authored,i).pixels,frames[i as usize].pixels);}
 let save=dir.join("billboard.afp");af::storage::SaveTarget::new(save.clone()).unwrap().save(&authored,af::storage::Fault::None).unwrap();let reopen=af::storage::open(&save).unwrap();for i in [0,2,1,3]{assert_eq!(raw(&reopen,i).pixels,frames[i as usize].pixels);}
 for (i,img) in frames.iter().enumerate(){std::fs::write(dir.join(format!("billboard-{i}.png")),af::render::png_bytes(img).unwrap()).unwrap();}
 println!("Actual native editable text source alpha, opaque black emission composite fractional edge coverage, distinct live native emission, loop return and seek/reopen exact");
}
