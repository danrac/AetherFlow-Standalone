//! Model-facing grouped construction. The model chooses artwork, host owns
//! discriminators, polygon bounds, exact sRGB conversion and order.
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rect { id:String, name:String, position:[f64;2], size:[f64;2], color:[u8;4] }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Poly { id:String, name:String, points:Vec<[f64;2]>, color:[u8;4] }
#[derive(Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
struct Text { id:String,name:String,position:[f64;2],content:String,font_id:String,size_px:f64,
    weight:u16,alignment:String,spacing:String,color:[u8;4] }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grouped { kind:String, rectangles:Vec<Rect>, polygons:Vec<Poly>, texts:Vec<Text>, order:Vec<String> }

fn object(properties:Value)->Value {
    let required=properties.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})
}
pub(super) fn schema()->Value {
    let string=json!({"type":"string","minLength":1,"maxLength":128});
    let pair=json!({"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2});
    let color=json!({"type":"array","items":{"type":"integer","minimum":0,"maximum":255},"minItems":4,"maxItems":4,"description":"sRGB byte RGBA, all channels 0–255"});
    let rect=object(json!({"id":string,"name":string,"position":pair,"size":pair,"color":color}));
    let poly=object(json!({"id":string,"name":string,"points":{"type":"array","items":pair,"minItems":3,"maxItems":32},"color":color}));
    let text=object(json!({"id":string,"name":string,"position":pair,"content":{"type":"string","minLength":1,"maxLength":4096},"fontId":string,
        "sizePx":{"type":"number","minimum":1,"maximum":512},"weight":{"type":"integer","minimum":100,"maximum":900},
        "alignment":{"enum":["start","middle","end"]},"spacing":{"enum":["tight","normal","wide"]},"color":color}));
    object(json!({"kind":{"const":"groupedConstruction"},"rectangles":{"type":"array","items":rect,"maxItems":12},
        "polygons":{"type":"array","items":poly,"maxItems":12},"texts":{"type":"array","items":text,"maxItems":12},
        "order":{"type":"array","items":string,"minItems":1,"maxItems":12}}))
}
fn finite_pair(v:[f64;2])->bool {v.iter().all(|n|n.is_finite()&&n.abs()<=1_000_000.)}
fn identity(id:&str,name:&str)->bool {
    !id.is_empty()&&id.len()<=128&&!name.is_empty()&&name.len()<=128
}
fn linear_rgba(c:[u8;4])->[f64;4] {
    let convert=|v:u8|{let n=f64::from(v)/255.;if n<=0.04045 {n/12.92}else{((n+0.055)/1.055).powf(2.4)}};
    [convert(c[0]),convert(c[1]),convert(c[2]),f64::from(c[3])/255.]
}
fn insert(map:&mut BTreeMap<String,Value>,id:String,op:Value)->Result<(),String>{
    if map.insert(id,op).is_some(){return Err("Grouped layer IDs must be unique".into());} Ok(())
}
pub(super) fn compile(value:&Value)->Result<Value,String>{
    let g:Grouped=serde_json::from_value(value.clone()).map_err(|e|format!("Invalid grouped construction: {e}"))?;
    if g.kind!="groupedConstruction" || !(1..=12).contains(&(g.rectangles.len()+g.polygons.len()+g.texts.len())){
        return Err("Group 1–12 native editable layers".into());
    }
    let mut items=BTreeMap::new();
    for r in g.rectangles {
        if !identity(&r.id,&r.name)||!finite_pair(r.position)||!finite_pair(r.size)||r.size.iter().any(|v|*v<=0.){
            return Err("Invalid rectangle identity, position or positive size".into());
        }
        let id=r.id.clone();insert(&mut items,id,json!({"kind":"shape","id":r.id,"name":r.name,"position":r.position,"size":r.size,"color":linear_rgba(r.color)}))?;
    }
    for p in g.polygons {
        if !identity(&p.id,&p.name)||!(3..=32).contains(&p.points.len())||p.points.iter().any(|v|!finite_pair(*v)){
            return Err("Invalid polygon identity or absolute vertices".into());
        }
        let min=[p.points.iter().map(|v|v[0]).fold(f64::INFINITY,f64::min),p.points.iter().map(|v|v[1]).fold(f64::INFINITY,f64::min)];
        let max=[p.points.iter().map(|v|v[0]).fold(f64::NEG_INFINITY,f64::max),p.points.iter().map(|v|v[1]).fold(f64::NEG_INFINITY,f64::max)];
        let size=[max[0]-min[0],max[1]-min[1]];
        if size.iter().any(|v| *v<=0.)||!finite_pair(size){return Err("Polygon must have positive measured bounds".into());}
        let points=p.points.iter().map(|v|[v[0]-min[0],v[1]-min[1]]).collect::<Vec<_>>();
        let id=p.id.clone();insert(&mut items,id,json!({"kind":"shape","id":p.id,"name":p.name,"position":min,"size":size,"color":linear_rgba(p.color),"shape":{"kind":"polygon","points":points}}))?;
    }
    for t in g.texts {
        if !identity(&t.id,&t.name)||!finite_pair(t.position)||t.content.trim().is_empty()||t.content.len()>4096||
            t.font_id.is_empty()||t.font_id.len()>128||!(1.0..=512.0).contains(&t.size_px)||!(100..=900).contains(&t.weight)||
            !matches!(t.alignment.as_str(),"start"|"middle"|"end") {return Err("Invalid grouped text style or identity".into());}
        let tracking=t.size_px*match t.spacing.as_str(){"tight"=>-0.02,"normal"=>0.0,"wide"=>0.08,_=>return Err("Unsupported spacing choice".into())};
        let id=t.id.clone();insert(&mut items,id,json!({"kind":"text","id":t.id,"name":t.name,"position":t.position,"style":{"content":t.content,"fontId":t.font_id,"size":t.size_px,"weight":t.weight,"alignment":t.alignment,"tracking":tracking,"color":t.color}}))?;
    }
    let unique=g.order.iter().collect::<BTreeSet<_>>();
    if g.order.len()!=items.len()||unique.len()!=items.len()||!g.order.iter().all(|id|items.contains_key(id)){
        return Err("Order must list each proposed ID exactly once, bottom to top".into());
    }
    Ok(json!({"kind":"batch","operations":g.order.iter().map(|id|items.remove(id).unwrap()).collect::<Vec<_>>()}))
}

#[cfg(test)]
mod tests{
    use super::*;
    fn fixture()->Value{json!({"kind":"groupedConstruction","rectangles":[{"id":"base","name":"Base","position":[0,0],"size":[1280,720],"color":[15,18,24,255]}],"polygons":[{"id":"signal","name":"Signal","points":[[10,20],[40,25],[20,50]],"color":[45,100,160,255]}],"texts":[{"id":"title","name":"Title","position":[255,312],"content":"DEAD FREQUENCY","fontId":"title-face","sizePx":72,"weight":700,"alignment":"middle","spacing":"wide","color":[255,255,255,255]}],"order":["base","signal","title"]})}
    #[test]fn group_mapping_keeps_exact_shape_identity_and_order(){
        let v=compile(&fixture()).unwrap();let ops=v["operations"].as_array().unwrap();
        assert_eq!(ops[0]["kind"],"shape");assert_eq!(ops[0]["color"],json!(linear_rgba([15,18,24,255])));
        assert!(serde_json::from_value::<crate::creative::Operation>(v.clone()).is_ok());
        assert_eq!(ops[1]["position"],json!([10.,20.]));assert_eq!(ops[1]["size"],json!([30.,30.]));assert_eq!(ops[1]["shape"]["points"],json!([[0.,0.],[30.,5.],[10.,30.]]));
        assert_eq!(ops[2]["kind"],"text");assert!((ops[2]["style"]["tracking"].as_f64().unwrap()-5.76).abs()<1e-9);
    }
    #[test]fn malformed_order_colors_geometry_and_injected_ops_are_rejected(){
        let mut x=fixture();x["order"]=json!(["base","title","title"]);assert!(compile(&x).is_err());
        let mut x=fixture();x["rectangles"][0]["color"]=json!([1,2,3,256]);assert!(compile(&x).is_err());
        let mut x=fixture();x["polygons"][0]["points"]=json!([[0,0],[0,10],[0,20]]);assert!(compile(&x).is_err());
        let mut x=fixture();x["texts"][0]["assetId"]=json!("outside");assert!(compile(&x).is_err());
    }
}
