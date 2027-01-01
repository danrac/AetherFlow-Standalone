//! Designer-owned title appearance, executed against existing editable text.
//! Does not grant font, layout, text content, or lighting authority.
use serde::{Deserialize,Serialize};
use crate::{document::Document,creative,session::{Session,Command},effects,production,text};
use std::{collections::BTreeMap,path::{Path,PathBuf}};
type R<T>=Result<T,String>;
#[derive(Clone,Copy,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum StrokeWeight{None,Hairline,Medium,Bold}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum GlowStrength{None,Subtle,Medium,Strong}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum GlowRadius{Tight,Medium,Wide}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum TextureChoice{None,OxidizedVersion1,OxidizedVersion2}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum TextureStrength{Subtle,Moderate,Strong}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Report{
    pub target_layer_id:String,pub fill_rgb:[u8;3],pub stroke_weight:StrokeWeight,pub stroke_rgb:[u8;3],
    pub glow_strength:GlowStrength,pub glow_radius:GlowRadius,pub surface_texture:TextureChoice,
    pub texture_strength:TextureStrength,pub texture_blend:String,pub purpose:String,pub expected_appearance:String,
}
fn color(rgb:[u8;3])->[u8;4]{[rgb[0],rgb[1],rgb[2],255]}
fn bounds(doc:&Document,comp:&str,id:&str)->R<[f64;4]>{
    let v=production::text_bounds(doc,comp,id,0).map_err(|e|e.to_string())?;
    serde_json::from_value(v["compositionInkBounds"].clone()).map_err(|e|e.to_string())
}
fn signature(s:&text::TextSource)->(&str,&str,&str,f64,f64,&str,u16,&str){(&s.content,&s.font,&s.family,s.size,s.spacing,&s.alignment,s.weight,&s.font_style)}
impl Report{
    pub fn texture_seed(&self)->Option<u32>{match self.surface_texture{TextureChoice::None=>None,TextureChoice::OxidizedVersion1=>Some(482910),TextureChoice::OxidizedVersion2=>Some(736542)}}
    pub fn texture_strength_name(&self)->&'static str{match self.texture_strength{TextureStrength::Subtle=>"subtle",TextureStrength::Moderate=>"moderate",TextureStrength::Strong=>"strong"}}
    pub fn apply_type_appearance(&self,doc:&Document,comp:&str,root:&Path)->R<Document>{
        if self.purpose.trim().is_empty()||self.expected_appearance.trim().is_empty()||!crate::document::BLEND_MODES.contains(&self.texture_blend.as_str()){
            return Err("Title treatment requires intended use and a supported blend".into())
        }
        let c=doc.compositions.iter().find(|c|c.id==comp).ok_or("Missing authorized composition")?;
        let layer=c.layers.iter().find(|l|l.id==self.target_layer_id&&l.visible).ok_or("Missing visible title layer")?;
        if layer.scene_3d||!layer.tracks.is_empty()||!layer.expressions.is_empty()||!crate::workflows::object_layer_supported(doc,layer){
            return Err("This title Looks pass requires a static editable 2D text target".into());
        }
        let old=layer.source.as_ref().and_then(|id|text::source(doc,id)).ok_or("Target is not native editable text")?;
        let font=PathBuf::from(&old.font).canonicalize().map_err(|e|e.to_string())?;
        let resources=creative::Resources::new(root,BTreeMap::from([("existing-title-font".into(),font)])).map_err(|e|e.to_string())?;
        let stroke_width=match self.stroke_weight{StrokeWeight::None=>0.,StrokeWeight::Hairline=>1.,StrokeWeight::Medium=>2.,StrokeWeight::Bold=>4.};
        let style=creative::TextStyle{content:old.content.clone(),font_id:"existing-title-font".into(),size:old.size,tracking:old.spacing,leading:old.leading,color:color(self.fill_rgb),alignment:old.alignment.clone(),weight:old.weight,font_style:old.font_style.clone(),stroke_width,stroke:color(self.stroke_rgb)};
        let old_bounds=bounds(doc,comp,&layer.id)?;
        let mut session=Session::new(doc.clone()).map_err(|e|e.to_string())?;
        let cmds=creative::commands(session.document(),comp,creative::Operation::TextStyle{layer:layer.id.clone(),style},&resources).map_err(|e|e.to_string())?;
        if !cmds.is_empty(){session.apply_named(session.revision(),&cmds,"Designer title fill and outline").map_err(|e|e.to_string())?;}
        let new_bounds=bounds(session.document(),comp,&layer.id)?;
        let shift=[old_bounds[0]+old_bounds[2]/2.-new_bounds[0]-new_bounds[2]/2.,old_bounds[1]+old_bounds[3]/2.-new_bounds[1]-new_bounds[3]/2.];
        if shift[0].abs()>0.001||shift[1].abs()>0.001{
            let current=session.document().compositions.iter().find(|c|c.id==comp).unwrap().layers.iter().find(|l|l.id==layer.id).unwrap();
            let position=[current.position[0]+shift[0],current.position[1]+shift[1]];
            session.apply_named(session.revision(),&[Command::Position{layer:layer.id.clone(),value:position}],"Preserve measured title ink center").map_err(|e|e.to_string())?;
        }
        let exact=bounds(session.document(),comp,&layer.id)?;
        if exact[0]<c.width as f64*0.1||exact[1]<c.height as f64*0.1||exact[0]+exact[2]>c.width as f64*0.9||exact[1]+exact[3]>c.height as f64*0.9{
            return Err("Title treatment exceeds title-safe measured ink bounds".into());
        }
        let updated_layer=session.document().compositions.iter().find(|c|c.id==comp).unwrap().layers.iter().find(|l|l.id==layer.id).unwrap();
        let new=updated_layer.source.as_ref().and_then(|id|text::source(session.document(),id)).ok_or("Editable title lost")?;
        if signature(&new)!=signature(&old){return Err("Typography changed outside look scope".into())}
        if self.glow_strength!=GlowStrength::None{
            let id="com.aetherflow.builtin.glow";
            if !crate::plugin_api::external_effect_plugins().iter().any(|(p,enabled)|*enabled&&p.manifest.id==id){return Err("Eligible native glow effect unavailable".into())}
            let mut glow=effects::new_effect(id);glow.amount=match self.glow_strength{GlowStrength::None=>0.,GlowStrength::Subtle=>0.15,GlowStrength::Medium=>0.4,GlowStrength::Strong=>0.8};
            glow.params.insert("radius".into(),match self.glow_radius{GlowRadius::Tight=>2.,GlowRadius::Medium=>8.,GlowRadius::Wide=>18.});glow.params.insert("threshold".into(),0.3);glow.params.insert("threshold_softness".into(),0.15);
            let mut stack=updated_layer.effects.clone();stack.push(glow);
            let cmds=creative::commands(session.document(),comp,creative::Operation::Effects{layer:layer.id.clone(),effects:stack},&resources).map_err(|e|e.to_string())?;
            session.apply_named(session.revision(),&cmds,"Designer graphic title glow").map_err(|e|e.to_string())?;
        }
        Ok(session.document().clone())
    }
}
