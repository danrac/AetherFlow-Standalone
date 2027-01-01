use aetherflow_headless as af;
use af::capabilities::dispatch::{self,Grant,Invocation,Outcome};
use serde_json::json;
use std::sync::atomic::AtomicBool;
#[test]
fn exact_scoped_composition_vision_candidates_and_rect_refusal(){
    let base=af::editor::blank();
    let (doc,center)=af::primitives::add(&base,"cube").unwrap();
    let (doc,far)=af::primitives::add(&doc,"cube").unwrap();
    let (mut doc,light)=af::scene_lights::create(&doc,af::scene_lights::Kind::Spot).unwrap();
    let c=doc.composition(); let(w,h)=(c.width as f64,c.height as f64);let comp=c.id.clone();
    doc.composition_mut().layers.iter_mut().find(|l|l.id==far).unwrap().object_transform.as_mut().unwrap().position=[w*3.,h*0.5,0.];
    let p=[w*0.4,h*0.1,230.];doc.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap().object_transform.as_mut().unwrap().position=p;
    let session=af::session::Session::new(doc.clone()).unwrap();
    let grant=Grant::read_only(&session,&[comp.clone()]).unwrap();let cancel=AtomicBool::new(false);
    let request=|composition:&str,rect:[f64;4]|Invocation{version:1,session_id:session.session_id(),expected_revision:0,capability:"composition.inspect".into(),arguments:json!({"compositionId":composition,"visionCandidates":{"frame":0,"rect":rect,"layerIds":[center,far]}})};
    let Outcome::Inspected(value)=dispatch::invoke(&session,&grant,&request(&comp,[w*0.25,h*0.25,w*0.75,h*0.75]),&cancel).unwrap()else{panic!("native read only")};
    let r=&value["visionCandidates"];
    assert_eq!(r["objects"][0]["layerId"],center);assert_eq!(r["objects"][0]["candidateStatus"],"projectedCageOverlap");
    assert_eq!(r["objects"][1]["layerId"],far);assert_eq!(r["objects"][1]["candidateStatus"],"projectedCageOutside");
    assert_eq!(r["activeNativeLights"][0]["layerId"],light);assert_eq!(r["activeNativeLights"][0]["worldPosition"],json!(p));assert!(r["attribution"].as_str().unwrap().contains("no per-pixel"));
    assert!(dispatch::invoke(&session,&grant,&request("other",[0.,0.,w,h]),&cancel).is_err());
    assert!(dispatch::invoke(&session,&grant,&request(&comp,[0.,0.,w+1.,h]),&cancel).is_err());
    assert!(dispatch::invoke(&session,&grant,&request(&comp,[0.,0.,w,h]),&AtomicBool::new(true)).is_err());
    assert_eq!(session.document(),&doc);assert_eq!(session.revision(),0);
}
#[test]
fn matched_crop_helper_exact_current_pixels_and_reference_alignment(){
    use image::{Rgba,RgbaImage};use af::capabilities::vision_review::matched_crop;
    let current=RgbaImage::from_fn(8,6,|x,y|Rgba([x as u8*16,y as u8*24,0,255]));
    let reference=RgbaImage::from_fn(8,4,|x,y|Rgba([0,x as u8*16,y as u8*24,255]));
    let pair=matched_crop(&current,&reference,[2,1,6,5]).unwrap();
    assert_eq!(pair.fit.scale,1.);assert_eq!(pair.fit.offset,[0.,1.]);
    assert_eq!(pair.current.get_pixel(0,0),current.get_pixel(2,1));assert_eq!(pair.reference.get_pixel(0,0),reference.get_pixel(2,0));
    assert!(matched_crop(&current,&reference,[0,0,3,3]).is_err());
}

#[test]
fn native_roi_matched_reference_uses_full_placement_not_stretched_roi(){
    use image::{Rgba,RgbaImage};use af::capabilities::vision_review::{matched_crop,matched_crop_on_lattice};
    let current=RgbaImage::from_fn(12,8,|x,y|Rgba([x as u8*12,y as u8*24,0,255]));
    let reference=RgbaImage::from_fn(12,6,|x,y|Rgba([0,x as u8*12,y as u8*24,255]));
    let roi=image::imageops::crop_imm(&current,3,2,6,4).to_image();
    let full=matched_crop(&current,&reference,[4,3,8,6]).unwrap();
    let regional=matched_crop_on_lattice(&roi,&reference,[1,1,5,4],[12,8],[3,2]).unwrap();
    assert_eq!(regional.current_rect,[4,3,8,6]);assert_eq!(regional.fit,full.fit);assert_eq!(regional.current,full.current);assert_eq!(regional.reference,full.reference);
    assert!(matched_crop_on_lattice(&roi,&reference,[0,0,6,4],[12,8],[10,2]).is_err());
}

#[test]
fn actual_large_normalized_png_decode_and_matched_crop_above_pdf_limit(){
    use af::capabilities::{external_prompts::ImageAttachment,vision_review::{presentation_png,matched_crop}};
    let mut state=0x61b5_f20du32;
    let rgb=(0..512*512*3).map(|_|{state^=state<<13;state^=state>>17;state^=state<<5;state as u8}).collect::<Vec<_>>();
    let mut png=vec![];
    {let mut encoder=png::Encoder::new(&mut png,512,512);encoder.set_color(png::ColorType::Rgb);encoder.set_depth(png::BitDepth::Eight);let mut writer=encoder.write_header().unwrap();writer.write_image_data(&rgb).unwrap();}
    let (attachment,_)=ImageAttachment::from_bytes(&png).unwrap();
    let value=serde_json::to_value(&attachment).unwrap();let encoded=value["dataBase64"].as_str().unwrap();
    assert!(encoded.len()>700_000&&attachment.byte_len()<4*1024*1024);
    let decoded=presentation_png(encoded,4*1024*1024).unwrap();
    let expected=image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!(decoded,expected);
    let pair=matched_crop(&decoded,&expected,[100,120,220,230]).unwrap();
    assert_eq!(pair.current,pair.reference);
    assert_eq!(pair.current,image::imageops::crop_imm(&expected,100,120,120,110).to_image());
    assert!(presentation_png(encoded,attachment.byte_len()-1).is_err());
    for invalid in ["AA=A","AB==","AA==AAAA","AAAA=","AA E"]{assert!(presentation_png(invalid,4*1024*1024).is_err());}
    assert!(presentation_png(encoded,4*1024*1024+1).is_err());
    eprintln!("actual native normalized PNG {} bytes, base64 {} bytes, exact matched crop",attachment.byte_len(),encoded.len());
}
