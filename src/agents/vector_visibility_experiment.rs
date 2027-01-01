//! Controlled scratch-preview attribution for the simple-solid subset. This
//! is not a production renderer or a proposed visual quality classifier.
use super::{Design, Host, Proposals, Session};
use crate::{document::{Composition, Layer, Time, Transform}, evaluate};
use serde_json::json;

const PER_SAMPLE_DELTA: f64 = 0.08;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Witness { Visible, Missing, NoPaint, OccludedOrLowSeparation, Unknown }
struct Slice<'a> {
    layer: &'a Layer,
    pos: [f64;2],
    transform: Transform,
    opacity: f64,
}
impl Slice<'_> {
    fn includes(&self, world: [f64; 2]) -> bool {
        let point=evaluate::local(world,self.pos,&self.transform);
        let [w,h]=self.layer.size;
        let [x,y]=point;
        if x<0.||x>=w||y<0.||y>=h { return false; }
        self.layer.shape.as_ref().is_none_or(|shape|shape.kind=="rectangle"
            || ((x/w-0.5)*2.).powi(2)+((y/h-0.5)*2.).powi(2)<1.)
    }
}
fn scene(comp:&Composition, frame:i64)->Option<Vec<Slice<'_>>> {
    let time=Time::new(frame,30).ok()?;
    comp.layer_order.iter().map(|id|{
        let l=comp.layers.iter().find(|l|l.id==*id)?;
        if l.source.is_some() || !l.effects.is_empty() || l.blend!="normal" || l.kind!="solid"
           || !l.visible || !l.masks.is_empty() || l.matte.is_some() || l.scene_3d || l.object_transform.is_some() || l.timing.is_some()
           || !l.modifiers.is_empty() || !l.expressions.is_empty()
           || l.shape.as_ref().is_some_and(|shape| !matches!(shape.kind.as_str(),"rectangle"|"ellipse"))
        { return None; }
        let (pos,opacity)=evaluate::layer_values(l,time).ok()?;
        Some(Slice{layer:l,pos,opacity,transform:evaluate::transform(l,time).ok()?})
    }).collect()
}
fn color(scene:&[Slice<'_>], p:[f64;2], skip:Option<&str>) -> [f64;4] {
    let mut result = [0.;4];
    for s in scene {
        if skip==Some(s.layer.name.as_str()) || !s.includes(p) {continue;}
        let c=s.layer.color_linear;
        let a=c[3]*s.opacity;
        for i in 0..3 {result[i]=c[i]*a+result[i]*(1.-a);}
        result[3]=a+result[3]*(1.-a);
    }
    result
}
fn attributable(scene:&[Slice<'_>], comp:&Composition, role:&str)->Witness {
    let Some(layer)=scene.iter().find(|v|v.layer.name==role) else {return Witness::Missing;};
    if layer.opacity*layer.layer.color_linear[3]<=0. { return Witness::NoPaint; }
    let [w,h]=layer.layer.size;
    // A conservative whole-frame visibility witness, not a legibility or contrast
    // claim. Insufficient sample or unsupported render features means review.
    if w.min(h)<2. || w*h<16. { return Witness::Unknown; }
    let mut count=0;
    for y in 0..11 {
        for x in 0..11 {
            let p=evaluate::world([w*(f64::from(x)+0.5)/11.,h*(f64::from(y)+0.5)/11.],layer.pos,&layer.transform);
            if p[0]<0. || p[1]<0. || p[0]>=f64::from(comp.width) || p[1]>=f64::from(comp.height) || !layer.includes(p) {continue;}
            let actual=color(scene,p,None); let omitted=color(scene,p,Some(role));
            if actual.into_iter().zip(omitted).any(|(a,b)|(a-b).abs()>=PER_SAMPLE_DELTA) { count+=1; }
        }
    }
    if count>=4 {Witness::Visible}else{Witness::OccludedOrLowSeparation}
}

#[test]
fn exact_scratch_probe_detects_invisible_and_occluded_rotors_without_changing_artwork() {
    if !super::super::design_plan::compound_enabled(){return;}
    let mut design = json!({"version":1,"message":"Directional instrument","options":[{
      "id":"instrument","label":"Directional instrument","size":[640,480],"seconds":2,"flow":null,"layers":[
        {"kind":"rect","id":"panel","position":[0,0],"size":[640,480],"color":"#232532"},
        {"kind":"primitive","id":"surface","position":[210,130],"size":[220,220],"color":"#EADBC0","geometry":"ellipse","rotation":null},
        {"kind":"primitive","id":"lead-vane","position":[315,171],"size":[10,69],"color":"#D63230","geometry":"rectangle","rotation":{"pivot":[5,69],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":180}},
        {"kind":"primitive","id":"trail-vane","position":[318,143],"size":[4,97],"color":"#3C61AB","geometry":"rectangle","rotation":{"pivot":[2,97],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":2160}},
        {"kind":"primitive","id":"cap","position":[313,233],"size":[14,14],"color":"#222222","geometry":"ellipse","rotation":null}
      ]
    }]});
    let session=Session::new(crate::editor::blank()).unwrap();
    let untouched=session.snapshot().document;
    let root=std::env::temp_dir().canonicalize().unwrap();
    let fonts=std::collections::BTreeMap::new();
    let mut host=Host::default();
    for scenario in ["visible","unpainted","matching_face","occluded","missing","intentional_ellipse"] {
        let mut raw=design.clone();
        let layers=raw["options"][0]["layers"].as_array_mut().unwrap();
        match scenario {
            "unpainted"=>layers[2]["color"]=json!("#D6323000"),
            "matching_face"=>layers[2]["color"]=json!("#EADBC0"),
            "occluded"=>{ let mut cover=layers[1].clone();cover["id"]=json!("cover");layers.push(cover); },
            "missing"=>{layers.remove(2);},
            "intentional_ellipse"=>layers[1]["size"]=json!([240,200]),
            _=>(),
        }
        let design=Design::parse(raw).unwrap();
        let mut proposal=Proposals::default();
        proposal.begin(&mut host,&session,&design,"fixture",&root,&fonts).unwrap();
        let request=loop {
            host.poll(&session);
            if let Some(request)=proposal.take_native_preview_request_for_test(){break request;}
            proposal.poll(&mut host,&session);
            assert!(proposal.busy(),"{}",proposal.message);
        };
        let comp=request.scratch_composition_for_test();
        let first=scene(comp,0).unwrap();
        let middle=scene(comp,15).unwrap();
        let last=scene(comp,30).unwrap();
        let expected=match scenario {
            "unpainted"=>Witness::NoPaint,"matching_face"|"occluded"=>Witness::OccludedOrLowSeparation,
            "missing"=>Witness::Missing,_=>Witness::Visible,
        };
        // Expected source slots are supplied by the controlled requirements;
        // an absent role is not inferred from the produced scene.
        for at in [&first,&middle,&last] {
            assert_eq!(attributable(at,comp,"lead-vane"),expected,"{scenario}");
            assert_eq!(attributable(at,comp,"trail-vane"),if scenario=="occluded"{Witness::OccludedOrLowSeparation}else{Witness::Visible},"{scenario}");
        }
        if matches!(scenario,"visible"|"intentional_ellipse") {
            for (f,scene) in [(0,&first),(15,&middle),(30,&last)] {
                let a=scene.iter().find(|s|s.layer.name=="lead-vane").unwrap();
                let b=scene.iter().find(|s|s.layer.name=="trail-vane").unwrap();
                for arm in [a,b] {
                    assert_eq!(evaluate::world(arm.transform.anchor,arm.pos,&arm.transform),[320.,240.]);
                }
                let target=match f {0=>[320.,171.],15=>[389.,240.],_=>[320.,309.]};
                let tip=evaluate::world([5.,0.],a.pos,&a.transform);
                assert!((tip[0]-target[0]).abs()<1e-8 && (tip[1]-target[1]).abs()<1e-8);
                assert_eq!(a.transform.rotation,f as f64*6.);
                assert_eq!(b.transform.rotation,f as f64*72.);
                assert_eq!(color(scene,[10.,10.],None)[3],1.);
            }
        }
        proposal.cancel(&mut host);
        assert_eq!(session.snapshot().document,untouched);
    }
    // Deliberately near-subpixel and unsupported paint are inconclusive,
    // not style prohibitions mandated by this controlled proof.
    design["options"][0]["layers"][1]["stroke"] = json!({"width":2.0,"color":"#990000"});
    assert!(Design::parse(design).is_ok());
}

#[path = "vector_cited_roles_experiment.rs"]
mod vector_cited_roles_experiment;
