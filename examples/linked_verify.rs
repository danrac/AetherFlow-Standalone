use aetherflow_headless::{capabilities::dispatch::*, creative::Resources, document::{Document,Time}, render, session::Session, storage,volume_instance};
use std::{path::Path,fs,sync::atomic::AtomicBool};
type R<T>=Result<T,Box<dyn std::error::Error>>;
fn image(s:&Session,grant:&Grant,id:&str)->R<render::Image>{
 let flag=AtomicBool::new(false);
 Ok(preview_current(s,grant,id,36,1,&flag)?.render(&flag)?.readback_image()?)
}
fn link(d:&Document)->&aetherflow_headless::document::Layer{d.composition().layers.iter().find(|l|l.id=="Behind").unwrap()}
fn main()->R<()>{
 let document=storage::open(Path::new("review/Shared-Mist.afp"))?;
 for change in 0..4{
  let mut invalid=document.clone();
  match change{
   0=>invalid.compositions[2].width=480,
   1=>invalid.compositions[2].layers[0].effects.clear(),
   2=>invalid.compositions[2].layers[0].effects[0].kind="invert".into(),
   _=>invalid.composition_mut().layers.iter_mut().find(|l|l.id=="Behind").unwrap().transform.rotation=15.,
  }
  assert!(volume_instance::resolve(&invalid,link(&invalid),Time::new(0,1)?).is_err());
 }
 let mut invalid=document.clone();
 invalid.composition_mut().layers.iter_mut().find(|l|l.id=="Behind").unwrap().effects[0].params.insert("scale".into(),-1.);
 assert!(invalid.validate().is_err());
 println!("Refused mismatched source, empty stack, wrong generator, 2D rotation and negative scale");
 let mut s=Session::new(document)?;
 let comps=["field".into(),"title".into(),"alternate".into()];
 let mut grant=Grant::read_only(&s,&comps)?;
 grant.allow_creative(&s,&comps,Resources::new(&std::env::current_dir()?,Default::default())?,false)?;
 let a=image(&s,&grant,"title")?;let b=image(&s,&grant,"alternate")?;
 for (im,name) in [(&a,"linked"),(&b,"alternate")]{
  let data=render::png_bytes(im)?;
  assert_eq!(data,fs::read(format!("review/{name}.png"))?);
 }
 let cancel=AtomicBool::new(false);
 let mut e=s.document().compositions[2].layers[0].effects[0].clone();
 e.params.insert("seed".into(),248.);
 let request=Invocation{version:1,session_id:s.session_id(),expected_revision:s.revision(),capability:"creative.edit".into(),arguments:serde_json::json!({"compositionId":"field","operation":{"kind":"effects","layer":"nozzle","effects":[e]}})};
 let Outcome::Prepared(edit)=invoke(&s,&grant,&request,&cancel)? else{panic!()};
 let mut previews=vec![];
 for (name,old) in [("title",&a),("alternate",&b)]{
   let frame=edit.preview(&s,&grant,name,36,1,&cancel)?.render(&cancel)?.readback_image()?;
   assert_ne!(old.pixels,frame.pixels);
   assert_eq!(image(&s,&grant,name)?.pixels,old.pixels);
   previews.push(frame);
 }
 commit(&mut s,&grant,edit,"Reseed shared field",&cancel)?;
 for (id,im) in ["title","alternate"].into_iter().zip(previews){assert_eq!(image(&s,&grant,id)?.pixels,im.pixels);}
 s.undo(s.revision())?;
 assert_eq!(image(&s,&grant,"title")?.pixels,a.pixels);
 assert_eq!(image(&s,&grant,"alternate")?.pixels,b.pixels);
 println!("Both native assistant previews match Studio GPU output. Scratch source edit reaches both before commit without touching live comps. Commit matches preview. Undo restores both.");
 Ok(())
}
