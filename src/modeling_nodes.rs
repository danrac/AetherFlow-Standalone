//! Compile only connected modeling branches into native mesh recipes. The
//! authored Workflow stays intact. No mesh samples or triangles are serialized.
use crate::profile_solid::{Axis, Form, Solid};
use crate::{
    document::{Document, ProjectItem, Time, Track},
    geometry::{self, Geometry, Modifier, Profile},
    quad_model::{Face, Operation, Step},
    workflows::{self as wf, Node, Workflow},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
type Result<T> = std::result::Result<T, String>;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Settings {
    WaterSurface{recipe:crate::water_surface::Recipe},
    VolumeToMesh{settings:crate::volume_to_mesh::Settings},
    Guide,
    ProfileCollection{offsets:[[f64;2];4]},
    Boolean{settings:crate::boolean_geometry::Settings},
    Surface {
        form: Form,
    },
    ProfileExtrude {
        depth: f64,
        animation: Option<Track>,
        side_tint: [f64; 3],
    },
    FaceSelection {
        faces: Vec<Face>,
    },
    ProfileRegions{regions:Vec<crate::face_materials::ProfileRegion>},
    InsetFace {
        amount: f64,
        #[serde(default,skip_serializing_if="Option::is_none")]
        faces: Option<Vec<Face>>,
    },
    ExtrudeFace {
        amount: f64,
        #[serde(default,skip_serializing_if="Option::is_none")]
        faces: Option<Vec<Face>>,
    },
    InsetCaps {
        amount:f64,
        #[serde(default,skip_serializing_if="Option::is_none")]
        faces:Option<Vec<Face>>,
        caps:Vec<crate::quad_model::CapInset>,
    },
    ExtrudeCaps {
        amount:f64,
        #[serde(default,skip_serializing_if="Option::is_none")]
        faces:Option<Vec<Face>>,
        caps:Vec<crate::quad_model::CapTransform>,
    },
    Deform { step:crate::deformation::Step },
    FractalDeform { settings:crate::fractal_deform::Settings },
    TextureDisplace { settings:crate::texture_displace::Settings },
    UvPlacement { settings:crate::geometry_uv::Settings },
    StoneModifier { step:crate::stone_modifiers::Step },
    Remesh { resolution:u8 },
    SmoothSubdivision {
        levels: u8,
        smoothing: f64,
        crease: f64,
    },
}
pub fn defaults(kind: &str) -> Option<Settings> {
    use Settings::*;
    Some(match kind {
        "curve_guide" => Guide,
        "water_surface"=>WaterSurface{recipe:Default::default()},
        crate::volume_to_mesh::KIND=>VolumeToMesh{settings:Default::default()},
        "profile_collection"=>ProfileCollection{offsets:[[-180.,0.],[180.,0.],[-180.,180.],[180.,180.]]},
        "boolean_geometry"=>Boolean{settings:Default::default()},
        "fill_profile"=>Surface{form:Form::Fill},
        "sweep_profile" => Surface {
            form: Form::Sweep {
                segments: 48,
                scale: 0.05,
            },
        },
        "revolve_profile" => Surface {
            form: Form::Revolve {
                axis: Axis::Y,
                offset: 160.,
                degrees: 360.,
                segments: 48,
            },
        },
        "bevel_profile" => Surface {
            form: Form::Bevel {
                depth: 64.,
                width: 5.,
            },
        },
        "rounded_bevel_profile" | "rounded_cap_bevel_profile" | "rounded_edge_cap_bevel_profile" => Surface {
            form: Form::RoundedBevel {depth:64.,width:5.,corner_radius:9.,segments:3,corner_segments:3},
        },
        "profile_extrude" => ProfileExtrude {
            depth: 64.,
            animation: None,
            side_tint: [1.; 3],
        },
        "face_selection" => FaceSelection {
            faces: vec![Face::Top],
        },
        "inset_face" => InsetFace { amount: 0.2, faces:Some(vec![Face::Top]) },
        "extrude_face" => ExtrudeFace { amount: 48., faces:Some(vec![Face::Top]) },
        "fracture_chip"=>StoneModifier{step:crate::stone_modifiers::Step::chip()},
        "edge_bevel"=>StoneModifier{step:crate::stone_modifiers::Step::bevel()},
        "surface_deform"=>StoneModifier{step:crate::stone_modifiers::Step::deform()},
        "fractal_deform"=>FractalDeform{settings:Default::default()},
        "texture_displace"=>TextureDisplace{settings:Default::default()},
        "uv_placement"=>UvPlacement{settings:Default::default()},
        "fracture_shoulder"=>StoneModifier{step:crate::stone_modifiers::Step::shoulder()},
        "directional_facet"=>StoneModifier{step:crate::stone_modifiers::Step::facet()},
        "fissure_groove"=>StoneModifier{step:crate::stone_modifiers::Step::fissure()},
        "twist_geometry"=>Deform{step:crate::deformation::Step::new(crate::deformation::Kind::Twist)},
        "bend_geometry"=>Deform{step:crate::deformation::Step::new(crate::deformation::Kind::Bend)},
        "remesh"=>Remesh{resolution:24},
        "smooth_subdivision" => SmoothSubdivision {
            levels: 2,
            smoothing: 1.,
            crease: 0.,
        },
        _ => return None,
    })
}
pub fn validate(n: &Node) -> Result<()> {
    let Some(default) = defaults(&n.kind) else {
        return if n.modeling.is_none() {
            Ok(())
        } else {
            Err("Unexpected modeling parameters".into())
        };
    };
    let settings = n.modeling.as_ref().ok_or("Missing modeling parameters")?;
    if n.mode=="customBevelProfile"&&n.kind!="edge_bevel"{return Err("Custom Bevel Profile mode belongs only to Edge Bevel".into());}
    if matches!(settings,Settings::StoneModifier{step} if step.bevel_profile().is_some()){return Err("Connect the actual Bevel Profile socket instead of embedding a profile ID in a node".into());}

    let profile_selection=matches!(settings,Settings::ProfileRegions{..})&&n.kind=="face_selection"&&n.mode=="profileRegionRange";
    let cap_selection=(n.kind=="extrude_face"&&matches!(settings,Settings::ExtrudeCaps{..}))||(n.kind=="inset_face"&&matches!(settings,Settings::InsetCaps{..}));
    if std::mem::discriminant(settings) != std::mem::discriminant(&default)&&!profile_selection&&!cap_selection {
        return Err("Modeling node type mismatch".into());
    }
    use Settings::*;
    if let Some(faces)=embedded_faces(n){
        if faces.is_empty()||faces.len()>6||faces.iter().enumerate().any(|(i,f)|faces[..i].contains(f)){
            return Err("Choose distinct cube faces".into());
        }
    }
    match settings {
        WaterSurface{recipe}=>recipe.validate().map_err(str::to_owned)?,
        VolumeToMesh{settings}=>settings.validate()?,
        ProfileCollection{offsets} if offsets.iter().any(|&v|!crate::profile_collection::valid_offset(v))=>return Err("Collection offsets must be finite ±10000 local px".into()),
        Boolean{settings}=>settings.validate().map_err(|e|e.to_string())?,
        FractalDeform{settings}=>settings.validate().map_err(|e|e.to_string())?,
        UvPlacement{settings}=>settings.validate().map_err(|e|e.to_string())?,
        TextureDisplace{settings}=>{if !settings.asset.is_empty(){return Err("Texture Displace source must come from its still Image connection".into())}settings.validate_controls().map_err(|e|e.to_string())?;},
        Guide if n.item.is_some() && n.item_kind != "null" => {
            return Err("Choose a Curve3D asset".into())
        }
        Deform{step}=>{let Deform{step:expected}=default else{return Err("Invalid deformer type".into())};if step.kind!=expected.kind{return Err("Mismatched Twist/Bend node type".into());}step.validate().map_err(|e|e.to_string())?;},
        StoneModifier{step}=>{let StoneModifier{step:expected}=default else{return Err("Invalid stone modifier type".into())};if std::mem::discriminant(step)!=std::mem::discriminant(&expected){return Err("Wrong stone modifier operation".into())}step.validate().map_err(|e|e.to_string())?;},
        Surface { form } => {
            let Surface { form: expected } = default else {
                return Err("Wrong surface type".into());
            };
            if std::mem::discriminant(form) != std::mem::discriminant(&expected) {
                return Err("Wrong surface operation".into());
            }
            form.validate().map_err(|e| e.to_string())?;
        }
        ProfileExtrude {
            depth,
            animation,
            side_tint,
        } => profile(String::new(), *depth, animation, *side_tint)
            .validate()
            .map_err(|e| e.to_string())?,
        ProfileRegions{regions} if !profile_selection||crate::geometry_material::profile_range(regions).is_none()=>return Err("Choose an inclusive Profile Front/Back/Side semantic range".into()),
        FaceSelection { faces }
            if faces.is_empty()
                || faces.len() > 6
                || faces
                    .iter()
                    .enumerate()
                    .any(|(i, f)| faces[..i].contains(f)) =>
        {
            return Err("Choose distinct cube faces".into());
        }
        InsetFace { amount,.. } if !(0.001..=0.9).contains(amount) => {
            return Err("Inset fraction must be 0.001–0.9".into());
        }
        InsetCaps{amount,caps,..}=>{if !(0.001..=0.9).contains(amount)||caps.len()>6||caps.iter().enumerate().any(|(i,c)|caps[..i].iter().any(|p|p.face==c.face)){return Err("Invalid independent root-cap insets".into());}for c in caps{c.validate().map_err(|e|e.to_string())?;}},
        ExtrudeCaps{amount,caps,..}=>{
            if !(0.1..=1000.).contains(amount)||caps.len()>6||caps.iter().enumerate().any(|(i,c)|caps[..i].iter().any(|p|p.face==c.face)){return Err("Invalid independent root-cap transforms".into());}
            for c in caps{c.validate().map_err(|e|e.to_string())?;}
        }
        ExtrudeFace { amount,.. } if !(0.1..=1000.).contains(amount) => {
            return Err("Depth must be 0.1–1000".into());
        }
        Remesh{resolution} if !(crate::remesh_geometry::MIN_RESOLUTION..=crate::remesh_geometry::MAX_RESOLUTION).contains(resolution)=>return Err("Remesh resolution must be 8–40 cells".into()),
        SmoothSubdivision {
            levels,
            smoothing,
            crease,
        } if !(1..=6).contains(levels)
            || !(0.0..=1.).contains(smoothing)
            || !(0.0..=1.).contains(crease) =>
        {
            return Err("Invalid subdivision controls".into());
        }
        _ => {}
    }
    Ok(())
}
fn profile(shape: String, depth: f64, animation: &Option<Track>, side_tint: [f64; 3]) -> Geometry {
    Geometry::Shape(Profile {
        shape,
        modifiers: vec![Modifier::Extrude {
            depth,
            animation: animation.clone(),
            side_tint,
        }],
    })
}
fn input<'a>(w: &'a Workflow, n: &Node, index: usize) -> Result<&'a Node> {
    let id = &n
        .inputs
        .get(index)
        .and_then(Option::as_ref)
        .ok_or("Connect modeling input")?
        .node;
    w.nodes
        .iter()
        .find(|a| a.id == *id)
        .ok_or_else(|| "Missing modeling producer".into())
}
fn source(n: &Node, kind: &str) -> Result<String> {
    if n.kind != "object" || n.item_kind != kind {
        return Err(format!("Choose a native {kind} Object"));
    }
    n.item.clone().ok_or_else(|| "Relink source item".into())
}
/// Profile sources may be either native Shape Objects or typed Curve3D
/// guides. Geometry evaluation resolves the latter at every sample.
fn profile_source(n:&Node)->Result<String>{
    if let Some(p)=&n.curve_profile{if !p.closed{return Err("Close the 2D Curve Profile before connecting native solids".into())}return n.item.clone().ok_or_else(||"Missing graph-owned 2D Curve Profile source".into());}
    if n.kind=="curve_guide"&&n.item_kind=="null"{
        return n.item.clone().ok_or_else(||"Relink the native closed Curve3D profile".into());
    }
    source(n,"shape")
}
fn collection_source(w:&Workflow,n:&Node)->Result<Option<Vec<crate::profile_collection::Member>>>{
    let Some(Settings::ProfileCollection{offsets})=&n.modeling else{return Ok(None)};
    if n.muted{return Err("Profile Collection is muted; reconnect its individual profiles".into())}
    let mut members=vec![];
    for i in 0..4{
        if n.inputs.get(i).and_then(Option::as_ref).is_none(){
            if i<2{return Err("Connect Profile A and B to Profile Collection".into())}continue
        }
        let src=input(w,n,i)?;
        if src.muted{return Err(format!("Collection member {} is muted; reconnect a live closed profile",i+1))}
        members.push(crate::profile_collection::Member{source:profile_source(src)?,offset:offsets[i]});
    }
    Ok(Some(members))
}
fn collection_recipe(members:Vec<crate::profile_collection::Member>,operation:crate::profile_collection::Operation)->Result<Geometry>{
    let r=crate::profile_collection::Recipe{members,operation};r.validate().map_err(|e|e.to_string())?;Ok(Geometry::ProfileCollection(r))
}
/// New face operations contain their own native named cap selection. Old
/// serialized settings omit faces and retain their two original ports.
pub(crate) fn embedded_faces(n:&Node)->Option<&Vec<Face>>{
    match &n.modeling{
        Some(Settings::InsetFace{faces,..}|Settings::InsetCaps{faces,..}|Settings::ExtrudeFace{faces,..}|Settings::ExtrudeCaps{faces,..})=>faces.as_ref(),
        _=>None
    }
}
pub fn convert_face_selection_to_embedded(w:&Workflow,node_id:&str)->Result<Vec<Face>>{
    let n=w.nodes.iter().find(|n|n.id==node_id).ok_or("Missing face operation")?;
    if let Some(f)=embedded_faces(n){return Ok(f.clone());}
    if n.inputs.get(1).and_then(Option::as_ref).is_none(){return Ok(vec![Face::Top]);}
    let (faces,ancestor)=resolved_face_selection(w,n)?;
    // Only convert a valid existing selection relationship; do not discard
    // an authored reference to another independent Geometry branch.
    let mut cursor=n.inputs.first().and_then(Option::as_ref);let mut seen=BTreeSet::new();
    while let Some(link)=cursor{
        if !seen.insert(link.node.clone()){break;}
        if ancestor.as_ref()==Some(&link.node){return Ok(faces);}
        cursor=w.nodes.iter().find(|v|v.id==link.node).and_then(|v|v.inputs.first()).and_then(Option::as_ref);
    }
    Err("Legacy Face Selection points to another branch; reconnect it before converting".into())
}
pub const FACE_OVERRIDE_FEATURE:&str="cube-face-selection-override.v1";
/// Omitted second slot on archived embedded nodes preserves their byte format.
pub fn optional_face_override(n:&Node)->bool{embedded_faces(n).is_some()&&n.inputs.len()==2}
pub fn expose_face_override(n:&mut Node)->Result<()>{
    if embedded_faces(n).is_none(){return Err("Only an embedded native Cube face operation supports an optional override".into());}
    if n.inputs.len()==1{n.inputs.push(None);}
    if n.inputs.len()!=2{return Err("Invalid face operation inputs".into());}
    Ok(())
}
fn resolved_face_selection(w:&Workflow,n:&Node)->Result<(Vec<Face>,Option<String>)>{
    if n.inputs.get(1).and_then(Option::as_ref).is_none(){
        if let Some(faces)=embedded_faces(n){return Ok((faces.clone(),None));}
    }
    let link=n.inputs.get(1).and_then(Option::as_ref).ok_or_else(||format!("{} is a legacy face operation. Connect its Face Selection input, or convert it to the embedded face controls.",n.name))?;
    if link.port!="Face Selection"{return Err("Connect the Face Selection output".into());}
    let selection=w.nodes.iter().find(|s|s.id==link.node).ok_or("Missing Face Selection node")?;
    if selection.muted{return Err("Face Selection is muted; its output is unavailable".into());}
    let Some(Settings::FaceSelection{faces})=&selection.modeling else{return Err("Connect Face Selection".into());};
    let ancestor=selection.inputs.first().and_then(Option::as_ref).ok_or("Legacy Face Selection needs its Geometry input from this Cube or an earlier operation")?;
    if ancestor.port!="Geometry"{return Err("Face Selection uses a Geometry input".into());}
    Ok((faces.clone(),Some(ancestor.node.clone())))
}
/// Resolve selected root IDs through the actual optional selection wire.
pub fn active_extrusion_faces(w:&Workflow,n:&Node)->Result<Vec<Face>>{resolved_face_selection(w,n).map(|(faces,_)|faces)}
fn inset_operation(settings:&Settings,faces:Vec<Face>,amount:f64)->Operation{
    if let Settings::InsetCaps{caps,..}=settings{
        let chosen=faces.iter().map(|&f|caps.iter().find(|c|c.face==f).cloned().unwrap_or(crate::quad_model::CapInset{face:f,amount})).collect::<Vec<_>>();
        if chosen.iter().any(|c|c.amount!=amount){return Operation::InsetCaps{caps:chosen}}
    }
    Operation::Inset{faces,amount}
}
pub fn enable_independent_insets(n:&mut Node)->Result<()>{
    let Some(Settings::InsetFace{amount,faces})=n.modeling.clone()else{return Err("Choose a native Inset Faces node".into())};
    n.modeling=Some(Settings::InsetCaps{amount,faces,caps:vec![]});Ok(())
}
pub fn cap_inset(n:&Node,face:Face)->Option<crate::quad_model::CapInset>{match n.modeling.as_ref()?{
    Settings::InsetFace{amount,..}=>Some(crate::quad_model::CapInset{face,amount:*amount}),
    Settings::InsetCaps{amount,caps,..}=>Some(caps.iter().find(|c|c.face==face).cloned().unwrap_or(crate::quad_model::CapInset{face,amount:*amount})),_=>None}}
pub fn set_cap_inset(n:&mut Node,value:crate::quad_model::CapInset)->Result<()>{
    value.validate().map_err(|e|e.to_string())?;
    if matches!(n.modeling,Some(Settings::InsetFace{..})){enable_independent_insets(n)?;}
    let Some(Settings::InsetCaps{caps,..})=&mut n.modeling else{return Err("Independent native inset requires Inset Faces".into())};
    if let Some(old)=caps.iter_mut().find(|c|c.face==value.face){*old=value}else{caps.push(value);}Ok(())
}
fn cap_operation(settings:&Settings,faces:Vec<Face>,amount:f64)->Operation{
    if let Settings::ExtrudeCaps{caps,..}=settings{
        let chosen=faces.iter().map(|&f|caps.iter().find(|c|c.face==f).cloned().unwrap_or_else(||crate::quad_model::CapTransform::identity(f,amount))).collect::<Vec<_>>();
        if chosen.iter().any(|c|c.transformed()||c.distance!=amount){return Operation::ExtrudeCaps{caps:chosen}}
    }
    Operation::Extrude{faces,amount}
}
pub fn enable_independent_caps(n:&mut Node)->Result<()>{
    let Some(Settings::ExtrudeFace{amount,faces})=n.modeling.clone()else{return Err("Choose a native Extrude Faces node".into())};
    n.modeling=Some(Settings::ExtrudeCaps{amount,faces,caps:vec![]});Ok(())
}
pub fn cap_transform(n:&Node,face:Face)->Option<crate::quad_model::CapTransform>{
    match n.modeling.as_ref()?{
        Settings::ExtrudeFace{amount,..}=>Some(crate::quad_model::CapTransform::identity(face,*amount)),
        Settings::ExtrudeCaps{amount,caps,..}=>Some(caps.iter().find(|c|c.face==face).cloned().unwrap_or_else(||crate::quad_model::CapTransform::identity(face,*amount))),
        _=>None
    }
}
pub fn set_cap_transform(n:&mut Node,value:crate::quad_model::CapTransform)->Result<()>{
    value.validate().map_err(|e|e.to_string())?;
    if matches!(n.modeling,Some(Settings::ExtrudeFace{..})){enable_independent_caps(n)?;}
    let Some(Settings::ExtrudeCaps{caps,..})=&mut n.modeling else{return Err("Native independent cap transform requires Extrude Faces".into())};
    if let Some(old)=caps.iter_mut().find(|c|c.face==value.face){*old=value}else{caps.push(value);}
    Ok(())
}
pub fn uses_cap_transforms(g:&Geometry)->bool{
    match g{
        Geometry::Cube{steps,..}=>steps.iter().any(|s|matches!(&s.op,Operation::ExtrudeCaps{..})),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_cap_transforms(geometry)),
        Geometry::Remesh(r)=>uses_cap_transforms(&r.source),
        Geometry::MeshModifiers(r)=>uses_cap_transforms(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_cap_transforms(g))),
        _=>false
    }
}
pub fn uses_cap_flare(g:&Geometry)->bool{
    match g{
        Geometry::Cube{steps,..}=>steps.iter().any(|s|matches!(&s.op,Operation::ExtrudeCaps{caps} if caps.iter().any(|c|c.expands_footprint()))),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_cap_flare(geometry)),
        Geometry::Remesh(r)=>uses_cap_flare(&r.source),
        Geometry::MeshModifiers(r)=>uses_cap_flare(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_cap_flare(g))),
        _=>false
    }
}
pub fn node_uses_cap_flare(n:&Node)->bool{matches!(n.modeling.as_ref(),Some(Settings::ExtrudeCaps{caps,..}) if caps.iter().any(|c|c.expands_footprint()))}
pub fn uses_cap_insets(g:&Geometry)->bool{
    match g{
        Geometry::Cube{steps,..}=>steps.iter().any(|s|matches!(&s.op,Operation::InsetCaps{..})),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_cap_insets(geometry)),
        Geometry::Remesh(r)=>uses_cap_insets(&r.source),
        Geometry::MeshModifiers(r)=>uses_cap_insets(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_cap_insets(g))),
        _=>false
    }
}
/// Read only the native intermediate recipe. Used by the actual Object Viewer
/// manipulator to project the selected stable root cap, not a renderer triangle ID.
pub fn inspect_cap_recipe(doc:&Document,w:&Workflow,node:&str,time:Time)->Result<(crate::primitives::Primitive,std::sync::Arc<geometry::Evaluated>)>{
    let n=w.nodes.iter().find(|n|n.id==node).ok_or("Missing Extrude Faces node")?;
    let primitive=compile_materialized_primitive(doc,w,n)?;
    let g=primitive.geometry.as_ref().ok_or("Missing native cap recipe")?;
    let evaluated=geometry::evaluate(doc,g,time).map_err(|e|e.to_string())?;
    Ok((primitive,evaluated))
}
pub fn custom_bevel_socket(n:&Node)->bool{n.kind=="edge_bevel"&&n.mode=="customBevelProfile"}
fn custom_bevel_source(w:&Workflow,n:&Node)->Result<Option<String>>{
    if !custom_bevel_socket(n){return Ok(None);}
    let Some(link)=n.inputs.get(1).and_then(Option::as_ref) else{return Ok(None);};
    let s=w.nodes.iter().find(|v|v.id==link.node).ok_or("Missing custom Bevel Profile producer")?;
    if s.muted{return Err("Custom Bevel Profile producer is muted".into());}
    let valid=matches!(link.port.as_str(),"Profile"|"Curve3D")&&
        (s.kind=="curve_guide"&&s.item_kind=="null"||s.curve_profile.as_ref().is_some_and(|p|!p.closed)||s.kind=="object"&&s.item_kind=="shape");
    if !valid{return Err("Connect a native open 2D Curve Profile or planar 3D Curve".into());}
    s.item.clone().map(Some).ok_or_else(||"Missing custom Bevel Profile asset".into())
}
fn compile<'a>(w: &'a Workflow, mut n: &'a Node) -> Result<Geometry> {
    use Settings::*;
    if let Some(VolumeToMesh{settings})=&n.modeling{
        if n.muted{return Err("Volume to Mesh is muted".into());}
        if w.nodes.iter().any(|v|v.modeling.is_some()&&v.id!=n.id&&v.inputs.iter().flatten().any(|l|l.node==n.id)){return Err("Volume to Mesh first tier supports direct Geometry Output and Set Material; downstream modeling operations need separate qualification".into());}
        let l=n.inputs.first().and_then(Option::as_ref).filter(|l|l.port=="Volume").ok_or("Connect a Density 3D Field Volume output")?;
        let f=w.nodes.iter().find(|v|v.id==l.node&&v.kind==crate::volume_graph::FIELD&&!v.muted).ok_or("Connect an active Density 3D Field")?;
        let effect=f.effect.as_ref().ok_or("Missing Density recipe")?.clone();
        let r=crate::volume_to_mesh::Recipe{workflow:w.id.clone(),field:f.id.clone(),effect,extent:[w.width,w.height],settings:settings.clone()};
        r.validate()?;return Ok(Geometry::VolumeToMesh(r));
    }
    if let Some(WaterSurface{recipe})=&n.modeling{if n.muted{return Err("Water Surface is muted".into());}recipe.validate().map_err(str::to_owned)?;return Ok(Geometry::WaterSurface(recipe.clone()));}
    if let Some(Boolean{settings})=&n.modeling{
        let operand=|index|->Result<crate::boolean_geometry::Operand>{
            let producer=input(w,n,index)?;
            if producer.muted{return Err("Boolean Geometry input is muted; reconnect a valid convex source".into());}
            if producer.modeling.is_some(){
                let g=compile(w,producer)?;
                if matches!(&g,Geometry::Boolean(r) if !settings.manifold&&(!settings.rectilinear||!r.settings.rectilinear)){return Err("Nested Boolean operands require compatible Rectilinear or Manifold mode".into());}
                Ok(crate::boolean_geometry::Operand::Recipe(Box::new(g)))
            }else{Ok(crate::boolean_geometry::Operand::Asset(source(producer,"mesh")?))}
        };
        let mut evaluated=settings.clone();let mut extras=vec![];let mut extra_transforms=vec![];
        if settings.rectilinear||settings.manifold{
            for (i,tr) in settings.extra_transforms.iter().enumerate(){
                if n.inputs.get(i+2).is_some_and(Option::is_some){extras.push(operand(i+2)?);extra_transforms.push(tr.clone());}
            }
            evaluated.extra_transforms=extra_transforms;
        }
        let recipe=crate::boolean_geometry::Recipe{a:operand(0)?,b:operand(1)?,settings:evaluated,extras};
        recipe.validate().map_err(|e|e.to_string())?;
        return Ok(Geometry::Boolean(recipe));
    }

    if let Some(UvPlacement{settings})=&n.modeling{
        let previous=input(w,n,0)?;
        let upstream=if previous.modeling.is_some(){compile(w,previous)?}else{Geometry::Cube{source:source(previous,"mesh")?,steps:vec![]}};
        if n.muted{return Ok(upstream)}
        let raw_cube=matches!(&upstream,Geometry::Cube{steps,..} if steps.is_empty());
        return crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::UvPlacement{settings:settings.clone(),raw_cube}).map_err(|e|e.to_string());
    }
    if let Some(TextureDisplace{settings})=&n.modeling{
        let previous=input(w,n,0)?;let upstream=if previous.modeling.is_some(){compile(w,previous)?}else{Geometry::Cube{source:source(previous,"mesh")?,steps:vec![]}};
        if n.muted{return Ok(upstream)}
        let mut settings=settings.clone();settings.asset=source(input(w,n,1)?,"image")?;
        return crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::TextureDisplace{settings}).map_err(|e|e.to_string());
    }
    if let Some(FractalDeform{settings})=&n.modeling{
        let previous=input(w,n,0)?;
        let upstream=if previous.modeling.is_some(){compile(w,previous)?}else{Geometry::Cube{source:source(previous,"mesh")?,steps:vec![]}};
        if n.muted{return Ok(upstream)}
        return crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::Fractal{settings:settings.clone()}).map_err(|e|e.to_string());
    }
    // Remesh is a terminal topology rebuild, not a quad-cage operation.
    if let Some(Remesh{resolution})=&n.modeling{
        let previous=input(w,n,0)?;
        if matches!(&previous.modeling,Some(Remesh{..})){return Err("Use one terminal Remesh per branch".into());}
        let source=compile(w,previous)?;
        if n.muted{return Ok(source)}
        let recipe=crate::remesh_geometry::Recipe{source:Box::new(source),resolution:*resolution};
        recipe.validate().map_err(|e|e.to_string())?;return Ok(Geometry::Remesh(recipe));
    }
    // Fracture on an already-modeled native mesh uses the actual recursive
    // evaluated shell. Preserve historical raw Cube/Profile Stone recipes
    // byte-identically when their original convex route remains applicable.
    if let Some(StoneModifier{step:crate::stone_modifiers::Step::FractureChip{..}})=&n.modeling{
        let previous=input(w,n,0)?;
        if previous.modeling.is_some()&&!matches!(&previous.modeling,Some(ProfileExtrude{..})){
            let upstream=compile(w,previous)?;
            if !matches!(&upstream,Geometry::StoneModifiers(s) if !s.has_segmented_bevel()){
                let Some(StoneModifier{step})=&n.modeling else{unreachable!()};
                let mut step=step.clone();step.set_id(n.id.clone());
                if let crate::stone_modifiers::Step::FractureChip{bypass,..}=&mut step{if n.muted{*bypass=true;}if *bypass{return Ok(upstream)}}
                return crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::Chip{step}).map_err(|e|e.to_string());
            }
        }
    }
    if let Some(StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{..}})=&n.modeling{
        let previous=input(w,n,0)?;
        if matches!(&previous.modeling,Some(Boolean{settings}) if settings.rectilinear){
            let upstream=compile(w,previous)?;
            let Some(StoneModifier{step})=&n.modeling else{unreachable!()};let mut step=step.clone();step.set_id(n.id.clone());
            if let crate::stone_modifiers::Step::EdgeBevel{profile,bypass,..}=&mut step{
                *profile=custom_bevel_source(w,n)?;if n.muted||*bypass{return Ok(upstream)}
            }
            return crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::Bevel{step}).map_err(|e|e.to_string());
        }
        if matches!(&previous.modeling,Some(StoneModifier{step:crate::stone_modifiers::Step::FractureChip{..}})){
            let upstream=compile(w,previous)?;
            if matches!(&upstream,Geometry::MeshModifiers(_)|Geometry::Cube{..}){
                let Some(StoneModifier{step})=&n.modeling else{unreachable!()};let mut step=step.clone();step.set_id(n.id.clone());
                if let crate::stone_modifiers::Step::EdgeBevel{profile,bypass,..}=&mut step{*profile=custom_bevel_source(w,n)?;if n.muted||*bypass{return Ok(upstream)}}
                return append_after_chip_bevel(upstream,step);
            }
        }
    }
    if let Some(SmoothSubdivision{levels,smoothing,crease})=&n.modeling{
        let previous=input(w,n,0)?;
        if matches!(&previous.modeling,Some(StoneModifier{step:crate::stone_modifiers::Step::FractureChip{..}|crate::stone_modifiers::Step::EdgeBevel{..}})){
            let upstream=compile(w,previous)?;
            if matches!(&upstream,Geometry::MeshModifiers(_))||matches!(&previous.modeling,Some(StoneModifier{step:crate::stone_modifiers::Step::FractureChip{..}})){
                if n.muted{return Ok(upstream)}
                if let Geometry::Cube{source,mut steps}=upstream{steps.push(Step{id:n.id.clone(),op:Operation::Smooth{levels:*levels,smoothing:*smoothing,crease:*crease}});return Ok(Geometry::Cube{source,steps});}
                return crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::Smooth{levels:*levels,smoothing:*smoothing,crease:*crease}).map_err(|e|e.to_string());
            }
        }
    }
    // Stone modifiers form one terminal ordered convex model stack. Only
    // a native cube or a static straight convex Shape extrusion may feed it.
    let ordered_terminal_bevel=matches!(n.modeling.as_ref(),Some(StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{..}}))
        &&input(w,n,0).is_ok_and(|source|matches!(&source.modeling,Some(InsetFace{..}|InsetCaps{..}|ExtrudeFace{..}|ExtrudeCaps{..}|SmoothSubdivision{..})));
    if matches!(n.modeling.as_ref(),Some(StoneModifier{..}))&&!ordered_terminal_bevel{
        let mut steps=vec![];let mut ids=BTreeSet::new();
        while let Some(StoneModifier{step})=&n.modeling{
            if steps.len()>=8||!ids.insert(n.id.clone()){return Err("Stone modifiers exceed eight nodes or contain a cycle".into())}
            let mut step=step.clone();step.set_id(n.id.clone());
            if let crate::stone_modifiers::Step::EdgeBevel{profile,segments,..}=&mut step{
                *profile=custom_bevel_source(w,n)?;
                if profile.is_some()&&!(2..=5).contains(segments){return Err("Custom Bevel Profile needs Resolution 2–5".into());}
            }
            if n.muted {
                // Native Stone bypass already certifies an all-muted stack
                // against its base. Apply only in the materialized recipe,
                // never change the persisted authored Step.bypass setting.
                use crate::stone_modifiers::Step::*;
                match &mut step {
                    FractureChip{bypass,..}|EdgeBevel{bypass,..}|SurfaceDeform{bypass,..}|
                    FractureShoulder{bypass,..}|DirectionalFacet{bypass,..}|FissureGroove{bypass,..}=>*bypass=true,
                }
            }
            steps.push(step);n=input(w,n,0)?;
        }
        steps.reverse();
        let source=if let Some(ProfileExtrude{depth,animation,side_tint})=&n.modeling{
            if animation.is_some()||*side_tint!=[1.;3]{return Err("Stone profile input must be static with neutral source side tint".into())}
            if let Some(members)=collection_source(w,input(w,n,0)?)?{
                return collection_recipe(members,crate::profile_collection::Operation::Stone{depth:*depth,steps});
            }
            crate::stone_modifiers::Source::Profile{shape:profile_source(input(w,n,0)?)?,depth:*depth}
        }else if n.modeling.is_none(){crate::stone_modifiers::Source::Cube{source:source(n,"mesh")?}}
        else{return Err("Stone modifiers require native Cube or certified static convex Profile Extrude before Fracture / Bevel / Surface Deform".into())};
        let stack=crate::stone_modifiers::Stack{source,steps};stack.validate().map_err(|e|e.to_string())?;
        return Ok(Geometry::StoneModifiers(stack));
    }
    // Deformation is the terminal ordered portion of a modeling branch.
    // Earlier native cage/profile operations are evaluated as its source;
    // post-deformer face edits are rejected by the existing cage compiler.
    if matches!(n.modeling.as_ref(),Some(Deform{..})){
        let mut deformation_steps=Vec::new();let mut ids=BTreeSet::new();
        while let Some(Deform{step})=&n.modeling{
            if deformation_steps.len()>=8||!ids.insert(n.id.clone()){return Err("Deformation stack exceeds eight nodes or cycles".into());}
            let mut step=step.clone();step.id=n.id.clone();deformation_steps.push(step);n=input(w,n,0)?;
        }
        deformation_steps.reverse();
        let source=if n.modeling.is_some(){
            let base=compile(w,n)?;
            crate::deformation::Source::Recipe{geometry:Box::new(base)}
        }else{crate::deformation::Source::Native{source:source(n,"mesh")?}};
        return Ok(Geometry::Deform(crate::deformation::Stack{source,steps:deformation_steps}));
    }
    let mut steps = vec![];
    let mut references = vec![];
    let mut ancestors = BTreeSet::new();
    while let Some(s) = &n.modeling {
        if steps.len() >= 16 || !ancestors.insert(n.id.clone()) {
            return Err("Modeling stack exceeds 16 steps or cycles".into());
        }
        let previous = input(w, n, 0)?;
        let op = match s {
            Surface { form } if steps.is_empty() => {
                if let Some(members)=collection_source(w,previous)?{
                    let operation=match form{Form::Fill=>crate::profile_collection::Operation::Fill,
                        Form::Bevel{depth,width}=>crate::profile_collection::Operation::Bevel{depth:*depth,width:*width},
                        _=>return Err("Profile Collection supports Fill, Extrude and Bevel Profile only".into())};
                    return collection_recipe(members,operation);
                }
                let guide = if matches!(form, Form::Sweep { .. }) {
                    let rail = input(w, n, 1)?;
                    if rail.kind != "curve_guide" || rail.item_kind != "null" {
                        return Err("Connect a Curve3D guide source".into());
                    }
                    Some(rail.item.clone().ok_or("Relink the Curve3D source")?)
                } else {
                    None
                };
                return Ok(Geometry::Solid(Solid {
                    shape: profile_source(previous)?,
                    guide,
                    form: *form,metric_uvs:matches!(form,Form::RoundedBevel{..}),fine_relief:matches!(n.kind.as_str(),"rounded_cap_bevel_profile"|"rounded_edge_cap_bevel_profile"),edge_relief:n.kind=="rounded_edge_cap_bevel_profile",linear_levels:None,
                }));
            }
            ProfileExtrude {
                depth,
                animation,
                side_tint,
            } if steps.is_empty() => {
                if let Some(members)=collection_source(w,previous)?{
                    return collection_recipe(members,crate::profile_collection::Operation::Extrude{depth:*depth,animation:animation.clone(),side_tint:*side_tint});
                }
                return Ok(profile(
                    profile_source(previous)?,
                    *depth,
                    animation,
                    *side_tint,
                ));
            }
            StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{width,segments,bypass,..}}=>{
                if *bypass{n=previous;continue;}
                let profile=custom_bevel_source(w,n)?;
                if *segments>1||profile.is_some(){Operation::SegmentedBevel{width:*width,segments:*segments,profile}}else{Operation::Bevel{width:*width}}
            }
            SmoothSubdivision {
                levels,
                smoothing,
                crease,
            } => Operation::Smooth {
                levels: *levels,
                smoothing: *smoothing,
                crease: *crease,
            },
            InsetFace { amount,.. } | InsetCaps{amount,..} | ExtrudeFace { amount,.. } | ExtrudeCaps{amount,..} => {
                let (faces,ancestor)=resolved_face_selection(w,n)?;
                if let Some(ancestor)=ancestor{references.push((n.id.clone(),ancestor));}
                if matches!(s, InsetFace { .. }|InsetCaps{..}) {
                    inset_operation(s,faces,*amount)
                } else {
                    cap_operation(s,faces,*amount)
                }
            }
            _ => return Err("Only native cube caps support face edits and subdivision".into()),
        };
        steps.push(Step {
            id: n.id.clone(),
            op,
        });
        n = previous;
    }
    steps.reverse();
    let mut lineage = BTreeSet::from([n.id.clone()]);
    for s in &steps {
        if references
            .iter()
            .any(|(op, id)| *op == s.id && !lineage.contains(id))
        {
            return Err(
                "Face Selection must reference this geometry branch or its ancestor".into(),
            );
        }
        lineage.insert(s.id.clone());
    }
    Ok(Geometry::Cube {
        source: source(n, "mesh")?,
        steps,
    })
}
fn scale_recipe(g:&Geometry)->&Geometry{
    match g {Geometry::Remesh(r)=>r.source.as_ref(),Geometry::MeshModifiers(r)=>scale_recipe(&r.source),_=>g}
}
pub(crate) fn compile_materialized_primitive(doc:&Document,w:&Workflow,node:&Node)->Result<crate::primitives::Primitive>{
    let recipe=compile(w,node)?;
    geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;
    let source_recipe=scale_recipe(&recipe);
    let settings=match source_recipe{
        Geometry::Cube{source,..}=>doc.assets.iter().find(|a|&a.id==source).and_then(|a|a.primitive.as_ref()).and_then(|p|p.source.clone()),
        _=>None
    };
    Ok(crate::primitives::Primitive{version:1,kind:"geometry".into(),geometry:Some(recipe),segments:32,source:settings})
}
pub fn lower(doc: &mut Document, original: &Workflow, reachable: &BTreeSet<String>) -> Result<Workflow> {
    let normalized=lower_object_geometry_sources(doc,original,reachable)?;
    let w=&normalized;
    let mut lowered = w.clone();
    let terminals: BTreeSet<_> = w
        .nodes
        .iter()
        .filter(|n| reachable.contains(&n.id) && n.modeling.is_none())
        .flat_map(|n| n.inputs.iter().flatten().map(|l| l.node.as_str()))
        .collect();
    for node in &mut lowered.nodes {
        if node.modeling.is_none() || !terminals.contains(node.id.as_str()) {
            continue;
        }
        let recipe = compile(w, node)?;
        geometry::evaluate(doc, &recipe, Time { num: 0, den: 1 }).map_err(|e| e.to_string())?;
        let source_recipe=scale_recipe(&recipe);
        let settings = match source_recipe {
            Geometry::Cube { source, .. } => doc
                .assets
                .iter()
                .find(|a| &a.id == source)
                .and_then(|a| a.primitive.as_ref())
                .and_then(|p| p.source.clone()),
            _ => None,
        };
        let primitive=crate::primitives::Primitive{
            version:1,kind:"geometry".into(),geometry:Some(recipe),segments:32,source:settings,
        };
        crate::primitives::enroll_profile_options(doc,&primitive);
        let id = crate::editor::unique_layer_id(doc);
        doc.assets.push(ProjectItem {
            id: id.clone(),
            name: node.name.clone(),
            kind: "mesh".into(),
            primitive: Some(primitive),
            path_geometry: None,
            shape: None,
            path: None,
            duration: None,
            size: [320.; 2],
            color_linear: [1.; 4],
        });
        for f in [
            geometry::FEATURE,
            "native-primitives.v1",
            "project-items.v1",
        ] {
            crate::editor::feature(doc, f)
        }
        if matches!(doc.assets.last().and_then(geometry::recipe),Some(Geometry::Deform(_))){crate::editor::feature(doc,crate::deformation::FEATURE);}
        node.kind = "object".into();
        node.inputs.clear();
        node.modeling = None;
        wf::bind(doc, node, &id)?;
    }
    Ok(lowered)
}

// A normal workflow can expose the pre-model local cage of an existing
// timeline object. The optional persisted bit deliberately leaves old
// Object Layer nodes unchanged until rebind / explicit exposure.
pub const OBJECT_LAYER_GEOMETRY_FEATURE:&str="object-layer-geometry.v1";
pub const OBJECT_LAYER_GEOMETRY_EXT:&str="org.aetherflow.object-layer-geometry";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct ObjectGeometryBinding{
    workflow:String,output:String,input:String,composition:String,layer:String,base:String,asset:String,
}
fn object_geometry_bindings(doc:&Document)->Result<Vec<ObjectGeometryBinding>>{
    doc.extensions.get(OBJECT_LAYER_GEOMETRY_EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or_else(||Ok(Vec::new()))
}
fn write_object_geometry_bindings(doc:&mut Document,owners:&[ObjectGeometryBinding])->Result<()>{
    if owners.is_empty(){doc.extensions.remove(OBJECT_LAYER_GEOMETRY_EXT);}
    else{doc.extensions.insert(OBJECT_LAYER_GEOMETRY_EXT.into(),serde_json::to_value(owners).map_err(|e|e.to_string())?);}
    Ok(())
}
fn object_layer<'a>(doc:&'a Document,n:&Node)->Option<&'a crate::document::Layer>{
    doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref())?.layers.iter()
        .find(|l|Some(&l.id)==n.object_layer.as_ref()&&l.scene_3d&&l.extrusion.is_none()&&l.object_transform.is_some())
}
fn raw_cube<'a>(doc:&'a Document,id:&str)->Option<&'a ProjectItem>{
    doc.assets.iter().find(|a|a.id==id&&a.kind=="mesh"&&a.primitive.as_ref().is_some_and(|p|p.kind=="cube"&&p.geometry.is_none()))
}
pub fn can_bind_object_geometry(doc:&Document,n:&Node,id:&str)->bool{
    let mut probe=n.clone();probe.object_layer=Some(id.into());
    let Some(l)=object_layer(doc,&probe)else{return false;};
    let Some(source)=l.source.as_deref()else{return false;};
    doc.assets.iter().any(|a|a.id==source&&a.kind=="mesh"&&(a.primitive.is_some()||a.path.is_some()))
}
pub(crate) fn object_geometry_source(doc:&Document,w:&Workflow,n:&Node)->Result<String>{
    if !n.object_geometry{return Err("Expose native Object Layer Geometry first".into());}
    let l=object_layer(doc,n).ok_or("Object Layer Geometry needs its original native 3D target")?;
    let source=l.source.as_deref().ok_or("Object Layer Geometry source missing")?;
    let owners=object_geometry_bindings(doc)?;
    if let Some(b)=owners.iter().find(|b|b.workflow==w.id&&b.input==n.id&&Some(&b.composition)==n.item.as_ref()&&b.layer==l.id&&b.asset==source){
        if raw_cube(doc,&b.base).is_none(){return Err("Original native Cube source missing".into());}
        return Ok(b.base.clone());
    }
    doc.assets.iter().find(|a|a.id==source&&a.kind=="mesh"&&(a.primitive.is_some()||a.path.is_some()))
        .map(|a|a.id.clone()).ok_or_else(||"Object Layer Geometry needs a real mesh source; rebind a compatible layer".into())
}
/// The exact same-workflow live output may already own this source layer.
/// Keep its original Cube identity for a connected Instance branch and
/// for the latter's detached retained cache, never infer unrelated owners.
pub(crate) fn object_geometry_base_for_layer(doc:&Document,workflow:&str,composition:&str,layer:&crate::document::Layer)->Option<String>{
    let source=layer.source.as_deref()?;
    let b=object_geometry_bindings(doc).ok()?.into_iter().find(|b|b.workflow==workflow&&b.composition==composition&&b.layer==layer.id&&b.asset==source)?;
    raw_cube(doc,&b.base).map(|_|b.base)
}
// Only certified native cube families may be applied live. A convex edge
// bevel has a different topology/UV contract from quad-cage subdivision.
fn append_after_chip_bevel(upstream:Geometry,step:crate::stone_modifiers::Step)->Result<Geometry>{
    // Muting a previously connected Chip should expose the genuine prior
    // Cube cage to the same bevel, never force an empty mesh stack.
    if let Geometry::Cube{source,mut steps}=upstream{
        let crate::stone_modifiers::Step::EdgeBevel{id,width,segments,profile,..}=step else{unreachable!()};
        let op=if segments>1||profile.is_some(){Operation::SegmentedBevel{width,segments,profile}}else{Operation::Bevel{width}};
        steps.push(Step{id,op});crate::quad_model::validate(&steps).map_err(|e|e.to_string())?;Ok(Geometry::Cube{source,steps})
    }else{
        crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::Bevel{step}).map_err(|e|e.to_string())
    }
}
pub(crate) fn live_cube_recipe(doc:&Document,base:&str,size:[f64;2],w:&Workflow,base_node:&str,mut nodes:Vec<&Node>)->Result<Geometry>{
    let source=raw_cube(doc,base).ok_or("Live modeling currently requires an original native Cube")?;
    if (size[0].min(size[1])-source.size[0].min(source.size[1])).abs()>1e-8{
        return Err("Object Layer size differs from the native source cage; use a matching Cube instance".into());
    }
    if nodes.first().is_some_and(|n|matches!(&n.modeling,Some(Settings::UvPlacement{..}))){
        let terminal=nodes.remove(0);let Some(Settings::UvPlacement{settings})=&terminal.modeling else{unreachable!()};
        let upstream=if nodes.is_empty(){Geometry::Cube{source:base.to_string(),steps:vec![]}}else{live_cube_recipe(doc,base,size,w,base_node,nodes)?};
        if terminal.muted{return Ok(upstream)}
        let raw_cube=matches!(&upstream,Geometry::Cube{steps,..} if steps.is_empty());
        let recipe=crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::UvPlacement{settings:settings.clone(),raw_cube}).map_err(|e|e.to_string())?;
        geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;return Ok(recipe)
    }
    if nodes.first().is_some_and(|n|matches!(&n.modeling,Some(Settings::TextureDisplace{..}))){
        let terminal=nodes.remove(0);let Some(Settings::TextureDisplace{settings})=&terminal.modeling else{unreachable!()};
        let upstream=if nodes.is_empty(){Geometry::Cube{source:base.to_string(),steps:vec![]}}else{live_cube_recipe(doc,base,size,w,base_node,nodes)?};
        if terminal.muted{return Ok(upstream)}
        let mut settings=settings.clone();settings.asset=self::source(input(w,terminal,1)?,"image")?;
        let recipe=crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::TextureDisplace{settings}).map_err(|e|e.to_string())?;
        geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;return Ok(recipe)
    }
    if nodes.first().is_some_and(|n|matches!(&n.modeling,Some(Settings::FractalDeform{..}))){
        let terminal=nodes.remove(0);let Some(Settings::FractalDeform{settings})=&terminal.modeling else{unreachable!()};
        let upstream=if nodes.is_empty(){Geometry::Cube{source:base.to_string(),steps:vec![]}}else{live_cube_recipe(doc,base,size,w,base_node,nodes)?};
        if terminal.muted{return Ok(upstream)}
        let recipe=crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::Fractal{settings:settings.clone()}).map_err(|e|e.to_string())?;
        geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;return Ok(recipe)
    }
    if nodes.first().is_some_and(|n|matches!(&n.modeling,Some(Settings::StoneModifier{step:crate::stone_modifiers::Step::FractureChip{..}}))){
        let terminal=nodes.remove(0);let Some(Settings::StoneModifier{step})=&terminal.modeling else{unreachable!()};let upstream=live_cube_recipe(doc,base,size,w,base_node,nodes)?;
        let mut step=step.clone();step.set_id(terminal.id.clone());if let crate::stone_modifiers::Step::FractureChip{bypass,..}=&mut step{if terminal.muted{*bypass=true;}if *bypass{return Ok(upstream)}}
        let recipe=crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::Chip{step}).map_err(|e|e.to_string())?;
        geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;return Ok(recipe)
    }
    if nodes.first().is_some_and(|n|matches!(&n.modeling,Some(Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{..}})))&&nodes.iter().skip(1).any(|n|matches!(&n.modeling,Some(Settings::StoneModifier{step:crate::stone_modifiers::Step::FractureChip{..}}))){
        let terminal=nodes.remove(0);let Some(Settings::StoneModifier{step})=&terminal.modeling else{unreachable!()};let upstream=live_cube_recipe(doc,base,size,w,base_node,nodes)?;
        let mut step=step.clone();step.set_id(terminal.id.clone());if let crate::stone_modifiers::Step::EdgeBevel{profile,bypass,..}=&mut step{*profile=custom_bevel_source(w,terminal)?;if terminal.muted||*bypass{return Ok(upstream)}}
        let recipe=append_after_chip_bevel(upstream,step)?;
        geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;return Ok(recipe)
    }
    if nodes.first().is_some_and(|n|matches!(&n.modeling,Some(Settings::SmoothSubdivision{..})))&&nodes.iter().skip(1).any(|n|matches!(&n.modeling,Some(Settings::StoneModifier{step:crate::stone_modifiers::Step::FractureChip{..}}))){
        let terminal=nodes.remove(0);let Some(Settings::SmoothSubdivision{levels,smoothing,crease})=&terminal.modeling else{unreachable!()};let upstream=live_cube_recipe(doc,base,size,w,base_node,nodes)?;
        if terminal.muted{return Ok(upstream)}
        let recipe=if let Geometry::Cube{source,mut steps}=upstream{steps.push(Step{id:terminal.id.clone(),op:Operation::Smooth{levels:*levels,smoothing:*smoothing,crease:*crease}});Geometry::Cube{source,steps}}
        else{crate::mesh_modifiers::Stack::append(upstream,crate::mesh_modifiers::Operation::Smooth{levels:*levels,smoothing:*smoothing,crease:*crease}).map_err(|e|e.to_string())?};
        geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;return Ok(recipe)
    }
    if nodes.first().is_some_and(|n|matches!(&n.modeling,Some(Settings::Remesh{..}))){
        let remesh=nodes.remove(0);let Some(Settings::Remesh{resolution})=&remesh.modeling else{unreachable!()};
        if nodes.iter().any(|n|matches!(&n.modeling,Some(Settings::Remesh{..}))){return Err("Use only one terminal Remesh".into());}
        let source=live_cube_recipe(doc,base,size,w,base_node,nodes)?;
        if remesh.muted{return Ok(source)}
        let recipe=Geometry::Remesh(crate::remesh_geometry::Recipe{source:Box::new(source),resolution:*resolution});
        geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;return Ok(recipe);
    }
    nodes.reverse();
    // Existing single unit-scale Edge Bevel authored documents remain
    // byte-for-byte on the certified native convex Stone recipe. Stacked
    // cage operations use ordered quads with source-local width.
    let effective_nodes:Vec<_>=nodes.iter().copied().filter(|n|!n.muted||wf::manual_availability(n)!=wf::ManualAvailability::Bypass).collect();
    if effective_nodes.iter().any(|n|matches!(&n.modeling,Some(Settings::Deform{..}))){
        if crate::primitives::source_scale(source)!=[1.;3]{return Err("Live terminal Twist/Bend currently requires unit native Cube source scale; use layer Transform scale".into());}
        let first=effective_nodes.iter().position(|n|matches!(&n.modeling,Some(Settings::Deform{..}))).unwrap();
        if effective_nodes[first..].iter().any(|n|n.muted||!matches!(&n.modeling,Some(Settings::Deform{..}))){return Err("Twist/Bend must be a terminal ordered native deformation suffix".into());}
        let last=effective_nodes.last().unwrap();
        // Use the exact existing native terminal-deformation compiler on a
        // disposable graph with the original raw source identity, never the
        // live target's already-derived asset. Preserve authored graph.
        let mut normalized=w.clone();
        let n=normalized.nodes.iter_mut().find(|n|n.id==base_node).ok_or("Missing original Cube node")?;
        n.item=Some(base.into());n.item_kind="mesh".into();n.object_geometry=false;n.object_layer=None;n.motion_target_3d=None;n.inputs.clear();n.mode="projectSource".into();
        let effective=wf::effective_workflow(&normalized,&last.id)?;
        let terminal=effective.nodes.iter().find(|n|n.id==last.id).ok_or("Missing terminal deformation")?;
        let recipe=compile(&effective,terminal)?;
        if !matches!(recipe,Geometry::Deform(_)){return Err("Terminal native deformation did not produce a typed recipe".into());}
        geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;
        return Ok(recipe);
    }

    if effective_nodes.len()==1&&(crate::primitives::source_scale(source)==[1.;3]||nodes.len()==1)&&effective_nodes.iter().any(|n|matches!(&n.modeling,Some(Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{..}}))){
        let n=effective_nodes[0];
        if crate::primitives::source_scale(source)!=[1.;3]&&nodes.len()==1{return Err("Standalone live Edge Bevel requires unit Source scale; ordered stacks use source-local width".into());}
        let Some(Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{width,segments,bypass,..}})=&n.modeling else{unreachable!()};
        if !n.muted&&!*bypass{
            let recipe=Geometry::StoneModifiers(crate::stone_modifiers::Stack{
                source:crate::stone_modifiers::Source::Cube{source:base.into()},
                steps:vec![crate::stone_modifiers::Step::EdgeBevel{id:n.id.clone(),width:*width,segments:*segments,profile:custom_bevel_source(w,n)?,bypass:false}]});
            geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;
            return Ok(recipe);
        }
        return Ok(Geometry::Cube{source:base.into(),steps:vec![]});
    }
    let mut steps=Vec::new();
    let mut lineage=BTreeSet::from([base_node.to_owned()]);
    for n in nodes{
        if n.muted {
            if wf::manual_availability(n)!=wf::ManualAvailability::Bypass{
                return Err(format!("{} is muted; Geometry output is unavailable",n.name));
            }
            lineage.insert(n.id.clone());continue;
        }
        let op=match &n.modeling{
            Some(Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{width,segments,bypass,..}})=>{
                if *bypass{lineage.insert(n.id.clone());continue;}let profile=custom_bevel_source(w,n)?;if *segments>1||profile.is_some(){Operation::SegmentedBevel{width:*width,segments:*segments,profile}}else{Operation::Bevel{width:*width}}
            }
            Some(Settings::SmoothSubdivision{levels,smoothing,crease})=>Operation::Smooth{levels:*levels,smoothing:*smoothing,crease:*crease},
            Some(Settings::InsetFace{amount,..}|Settings::InsetCaps{amount,..}|Settings::ExtrudeFace{amount,..}|Settings::ExtrudeCaps{amount,..})=>{
                let (faces,ancestor)=resolved_face_selection(w,n)?;
                if ancestor.is_some_and(|id|!lineage.contains(&id)){return Err("Face Selection must reference this geometry branch or its ancestor".into());}
                if matches!(&n.modeling,Some(Settings::InsetFace{..}|Settings::InsetCaps{..})){inset_operation(n.modeling.as_ref().unwrap(),faces,*amount)}else{cap_operation(n.modeling.as_ref().unwrap(),faces,*amount)}
            }
            _=>return Err("Unsupported live Cube geometry operation".into())
        };
        steps.push(Step{id:n.id.clone(),op});
        lineage.insert(n.id.clone());
    }
    let recipe=Geometry::Cube{source:base.into(),steps};
    geometry::evaluate(doc,&recipe,Time{num:0,den:1}).map_err(|e|e.to_string())?;
    Ok(recipe)
}
pub(crate) fn live_cube_node(n:&Node)->bool{
    matches!(&n.modeling,Some(Settings::Remesh{..}|Settings::SmoothSubdivision{..}|Settings::InsetFace{..}|Settings::InsetCaps{..}|Settings::ExtrudeFace{..}|Settings::ExtrudeCaps{..}|Settings::Deform{..}|Settings::FractalDeform{..}|Settings::TextureDisplace{..}|Settings::UvPlacement{..}|Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{..}|crate::stone_modifiers::Step::FractureChip{..}}))
}
pub(crate) fn live_cube_base(g:&Geometry)->Option<&str>{
    match g{
        Geometry::Cube{source,..}=>Some(source),
        Geometry::Remesh(r)=>live_cube_base(&r.source),
        Geometry::MeshModifiers(r)=>live_cube_base(&r.source),
        Geometry::Deform(s)=>match &s.source{
            crate::deformation::Source::Native{source}=>Some(source),
            crate::deformation::Source::Recipe{geometry}=>live_cube_base(geometry),
        },
        Geometry::StoneModifiers(s)if s.steps.len()==1&&matches!(&s.steps[0],crate::stone_modifiers::Step::EdgeBevel{..})=>{
            if let crate::stone_modifiers::Source::Cube{source}=&s.source{Some(source)}else{None}},
        _=>None
    }
}
fn object_geometry_recipe(doc:&Document,w:&Workflow,out:&str)->Result<(String,String,String,Geometry)>{
    let (normalized,_)=crate::geometry_material::normalize_output(w,out)?;
    let w=&normalized;
    let sink=w.nodes.iter().find(|n|n.id==out&&n.kind=="geometry_output").ok_or("Select 3D Output")?;
    if sink.muted{return Err("Detach live Object Layer Geometry before muting its 3D Output".into());}
    let mut n=sink;let mut seen=BTreeSet::from([sink.id.clone()]);let mut nodes=Vec::new();
    loop{
        let link=n.inputs.first().and_then(Option::as_ref).ok_or("Connect Object Layer Geometry through a supported Cube modeling operation to 3D Output")?;
        if link.port!="Geometry"{return Err("3D Output requires a Geometry connection".into());}
        n=w.nodes.iter().find(|x|x.id==link.node).ok_or("Missing Geometry producer")?;
        if !seen.insert(n.id.clone()){return Err("Recursive Object Layer geometry".into());}
        if live_cube_node(n){
            if nodes.len()>=16{return Err("Modeling stack exceeds 16 steps".into());}
            nodes.push(n);
        }else{break;}
    }
    if n.kind!="object"||!n.object_geometry||nodes.is_empty(){return Err("Live Object Layer application supports native Cube Inset/Extrude, convex Edge Bevel, Smooth Subdivision and terminal Twist/Bend".into());}
    if n.muted{return Err("Detach live Object Layer Geometry before muting its source Object Layer".into());}
    let base=object_geometry_source(doc,w,n)?;
    let layer=object_layer(doc,n).ok_or("Original Object Layer missing")?;
    let recipe=live_cube_recipe(doc,&base,layer.size,w,&n.id,nodes)?;
    Ok((n.id.clone(),n.item.clone().unwrap(),layer.id.clone(),recipe))
}
/// Inspector preflight uses the *same* recipe compiler as Apply. It never
/// mutates a source, creates a derived item, or relies on a stale binding.
pub fn object_geometry_readiness(doc:&Document,w:&Workflow,output:&str)->Result<()>{
    let (_,composition,layer,_)=object_geometry_recipe(doc,w,output)?;
    if object_geometry_bindings(doc)?.iter().any(|b|b.composition==composition&&b.layer==layer||b.workflow==w.id&&b.output==output){
        return Err("This Object Layer already has a live Geometry graph; detach it first".into());
    }
    Ok(())
}
pub(crate) fn material_owners(doc:&Document)->Result<Vec<(String,String,String,String)>>{
    Ok(object_geometry_bindings(doc)?.into_iter().map(|b|(b.workflow,b.output,b.composition,b.layer)).collect())
}
/// Exact native layer ownership for read-only inspection.
pub fn object_geometry_inspection_owner(doc:&Document,workflow:&str,output:&str)->Option<(String,String)>{
    object_geometry_bindings(doc).ok()?.into_iter().find(|b|b.workflow==workflow&&b.output==output).map(|b|(b.composition,b.layer))
}
pub fn object_geometry_applied(doc:&Document,workflow:&str,output:&str)->bool{
    object_geometry_bindings(doc).is_ok_and(|owners|owners.iter().any(|b|b.workflow==workflow&&b.output==output))
}
/// Explicit one-layer fork. The original base item, other layer instances,
/// native material/transform/key IDs and composition remain unchanged.
pub fn apply_object_layer_geometry(doc:&Document,workflow:&str,output:&str)->Result<Document>{
    let book=wf::read(doc)?;let w=book.workflows.iter().find(|w|w.id==workflow).ok_or("Missing workflow")?;
    let (input,composition,layer,recipe)=object_geometry_recipe(doc,w,output)?;
    let base=live_cube_base(&recipe).ok_or("Native Cube base missing")?;
    let mut owners=object_geometry_bindings(doc)?;
    if owners.iter().any(|b|b.composition==composition&&b.layer==layer||b.workflow==workflow&&b.output==output){return Err("This Object Layer already has a live Geometry graph; detach it first".into());}
    let mut next=doc.clone();
    let mut asset=raw_cube(doc,base).unwrap().clone();
    let id=crate::editor::unique_layer_id(&next);
    asset.id=id.clone();asset.name=format!("{} · Graph geometry",asset.name.chars().take(180).collect::<String>());
    let primitive=asset.primitive.as_mut().unwrap();
    set_object_recipe(primitive,&recipe,raw_cube(doc,base).unwrap().primitive.as_ref().unwrap().segments)?;

    next.assets.push(asset);
    crate::project_folders::organize_workflow_items(doc,&mut next)?;
    next.compositions.iter_mut().find(|c|c.id==composition).unwrap().layers.iter_mut().find(|l|l.id==layer).unwrap().source=Some(id.clone());
    owners.push(ObjectGeometryBinding{workflow:workflow.into(),output:output.into(),input,composition,layer,base:base.to_owned(),asset:id});
    write_object_geometry_bindings(&mut next,&owners)?;
    crate::editor::feature(&mut next,OBJECT_LAYER_GEOMETRY_FEATURE);crate::editor::feature(&mut next,geometry::FEATURE);
    wf::store(&mut next,&book)?;next.validate().map_err(|e|e.to_string())?;
    Ok(next)
}
pub fn detach_object_layer_geometry(doc:&Document,workflow:&str,output:&str)->Result<Document>{
    let mut owners=object_geometry_bindings(doc)?;
    let i=owners.iter().position(|b|b.workflow==workflow&&b.output==output).ok_or("No live Object Layer Geometry on this output")?;
    let b=owners.remove(i);let mut next=doc.clone();
    let comp=b.composition.clone();let original_layer=b.layer.clone();
    if raw_cube(&next,&b.base).is_none(){return Err("Original Cube source missing".into());}
    let l=next.compositions.iter_mut().find(|c|c.id==b.composition).and_then(|c|c.layers.iter_mut().find(|l|l.id==b.layer)).ok_or("Original Object Layer missing")?;
    if l.source.as_ref()!=Some(&b.asset){return Err("Object Layer source changed; refusing to overwrite it".into());}
    l.source=Some(b.base);write_object_geometry_bindings(&mut next,&owners)?;crate::geometry_material::detach_binding(&mut next,workflow,output,true)?;
    // A still-connected Instance branch of this same graph now needs its
    // own derived geometry again, rather than the former live layer's item.
    let book=wf::read(&next)?;
    if book.workflows.iter().filter(|w|w.id==workflow).flat_map(|w|&w.nodes).any(|n|n.object_mesh_instances&&n.item.as_deref()==Some(comp.as_str())&&n.object_layer.as_ref().is_some_and(|id|next.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|&l.id==id)).is_some_and(|l|matches!(crate::mograph::source(l),Some(crate::mograph::Source::Mesh(src))if src==&original_layer)))){
        wf::store(&mut next,&book)?;
    }
    // Keep derived source as an ordinary native asset (including any
    // intentional additional instances); never delete user project items.
    next.validate().map_err(|e|e.to_string())?;Ok(next)
}
fn live_object_recipe(doc:&Document,book:&wf::Book,b:&ObjectGeometryBinding)->Result<Geometry>{
    let w=book.workflows.iter().find(|w|w.id==b.workflow).ok_or("Detach live Object Layer Geometry before deleting its workflow")?;
    let (input,composition,layer,recipe)=object_geometry_recipe(doc,w,&b.output)?;
    if (input,composition,layer)!=(b.input.clone(),b.composition.clone(),b.layer.clone())||live_cube_base(&recipe)!=Some(b.base.as_str()){
        return Err("Detach live Object Layer Geometry before changing its source".into());
    }
    let actual=doc.assets.iter().find(|a|a.id==b.asset).and_then(|a|a.primitive.as_ref()).ok_or("Missing live modeled source")?;
    if actual.geometry.as_ref().and_then(live_cube_base)!=Some(b.base.as_str())
        && !(actual.kind=="cube"&&actual.geometry.is_none()){
        return Err("Live modeled source changed outside its graph".into());
    }
    let owner=doc.compositions.iter().find(|c|c.id==b.composition).and_then(|c|c.layers.iter().find(|l|l.id==b.layer)).ok_or("Original Object Layer missing")?;
    if owner.source.as_deref()!=Some(b.asset.as_str()){return Err("Live Object Layer source was replaced; detach first".into());}
    Ok(recipe)
}
// Fully bypassed live graph uses the *same native raw-Cube renderer
// path*, not a superficially similar zero-step procedural cage. Keep the
// unique generated asset and layer IDs stable; unmute reinstates recipe.
fn set_object_recipe(p:&mut crate::primitives::Primitive,recipe:&Geometry,raw_segments:u32)->Result<()>{
    if matches!(recipe,Geometry::Cube{steps,..}if steps.is_empty()){
        p.kind="cube".into();p.segments=raw_segments;p.geometry=None;
    }else{
        p.kind="geometry".into();p.segments=32;p.geometry=Some(recipe.clone());
    }
    p.validate().map_err(|e|e.to_string())
}
pub const LIVE_CUBE_TERMINAL_DEFORM_FEATURE:&str="live-cube-terminal-deform.v1";
pub const LIVE_CUBE_BEVEL_FEATURE:&str="live-cube-edge-bevel.v1";
pub const LIVE_CUBE_FACE_EDITS_FEATURE:&str="live-cube-face-edits.v1";
pub(crate) fn contextual_face_edit(_w:&Workflow,n:&Node)->bool{embedded_faces(n).is_some()}
pub(crate) fn uses_ordered_bevel(g:&Geometry)->bool{
    match g{
        Geometry::Cube{steps,..}=>steps.iter().any(|s|matches!(&s.op,Operation::Bevel{..}|Operation::SegmentedBevel{..})),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_ordered_bevel(geometry)),
        Geometry::Remesh(r)=>uses_ordered_bevel(&r.source),
        Geometry::MeshModifiers(r)=>uses_ordered_bevel(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_ordered_bevel(g))),
        _=>false
    }
}
pub(crate) fn uses_stacked_segmented_bevel(g:&Geometry)->bool{
    match g{
        Geometry::Cube{steps,..}=>steps.iter().any(|s|matches!(&s.op,Operation::SegmentedBevel{..})),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_stacked_segmented_bevel(geometry)),
        Geometry::Remesh(r)=>uses_stacked_segmented_bevel(&r.source),
        Geometry::MeshModifiers(r)=>uses_stacked_segmented_bevel(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_stacked_segmented_bevel(g))),
        _=>false
    }
}
pub(crate) fn uses_convex_segmented_bevel(g:&Geometry)->bool{
    match g{
        Geometry::Cube{steps,..}=>steps.iter().any(|s|matches!(&s.op,Operation::Bevel{..}|Operation::SegmentedBevel{..}))&&steps.iter().any(|s|matches!(&s.op,Operation::ExtrudeCaps{caps}if caps.iter().any(|c|c.transformed()))),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_convex_segmented_bevel(geometry)),
        Geometry::Remesh(r)=>uses_convex_segmented_bevel(&r.source),
        Geometry::MeshModifiers(r)=>uses_convex_segmented_bevel(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_convex_segmented_bevel(g))),
        _=>false
    }
}
pub(crate) fn uses_local_concave_chamfer(g:&Geometry)->bool{
    match g{
        Geometry::Cube{steps,..}=>steps.iter().any(|s|matches!(&s.op,Operation::Bevel{..}|Operation::SegmentedBevel{..}))&&crate::quad_model::identity_adjacent_extrusions(steps),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_local_concave_chamfer(geometry)),
        Geometry::Remesh(r)=>uses_local_concave_chamfer(&r.source),
        Geometry::MeshModifiers(r)=>uses_local_concave_chamfer(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_local_concave_chamfer(g))),
        _=>false
    }
}
pub(crate) fn uses_local_dihedral_bevel(doc:&Document,g:&Geometry)->bool{
    match g{
        Geometry::Cube{source,steps}=>doc.assets.iter().find(|a|a.id==*source).is_some_and(|a|crate::quad_model::needs_local_dihedral_at_width(a.size[0].min(a.size[1])*0.64,steps)),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_local_dihedral_bevel(doc,geometry)),
        Geometry::Remesh(r)=>uses_local_dihedral_bevel(doc,&r.source),
        Geometry::MeshModifiers(r)=>uses_local_dihedral_bevel(doc,&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_local_dihedral_bevel(doc,g))),
        _=>false
    }
}
pub(crate) fn uses_live_face_edits(g:&Geometry)->bool{match g{Geometry::MeshModifiers(r)=>uses_live_face_edits(&r.source),_=>matches!(g,Geometry::Cube{steps,..} if steps.iter().any(|s|matches!(&s.op,Operation::Inset{..}|Operation::InsetCaps{..}|Operation::Extrude{..}|Operation::ExtrudeCaps{..})))}}
pub(crate) fn sync_object_layer_geometry(doc:&mut Document,book:&wf::Book)->Result<()>{
    for b in object_geometry_bindings(doc)?{
        let recipe=live_object_recipe(doc,book,&b)?;
        let raw_segments=raw_cube(doc,&b.base).ok_or("Missing base cube")?.primitive.as_ref().unwrap().segments;
        let asset=doc.assets.iter_mut().find(|a|a.id==b.asset).unwrap();
        set_object_recipe(asset.primitive.as_mut().unwrap(),&recipe,raw_segments)?;
        if geometry::uses_mesh_modifiers(&recipe){let p=doc.assets.iter().find(|a|a.id==b.asset).unwrap().primitive.as_ref().unwrap().clone();crate::primitives::enroll_profile_options(doc,&p);}
        if matches!(recipe,Geometry::Deform(_)){crate::editor::feature(doc,LIVE_CUBE_TERMINAL_DEFORM_FEATURE);}
        if uses_live_face_edits(&recipe){crate::editor::feature(doc,LIVE_CUBE_FACE_EDITS_FEATURE);}
        if uses_cap_transforms(&recipe){crate::editor::feature(doc,crate::quad_model::INTERACTIVE_EXTRUDE_FEATURE);}
        if uses_cap_flare(&recipe){crate::editor::feature(doc,crate::quad_model::CAP_FLARE_FEATURE);}
        if uses_ordered_bevel(&recipe){crate::editor::feature(doc,crate::quad_model::ORDERED_BEVEL_FEATURE);}
        if uses_stacked_segmented_bevel(&recipe){crate::editor::feature(doc,crate::quad_model::STACKED_SEGMENTED_BEVEL_FEATURE);}
        if uses_convex_segmented_bevel(&recipe){crate::editor::feature(doc,crate::quad_model::CONVEX_SEGMENTED_BEVEL_FEATURE);}
        if !doc.required_features.iter().any(|f|f==crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE)&&geometry::uses_decorative_bevel_profile(doc,&recipe){crate::editor::feature(doc,crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE);}
        if uses_local_dihedral_bevel(doc,&recipe){crate::editor::feature(doc,crate::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE);}
        if uses_local_concave_chamfer(&recipe){crate::editor::feature(doc,crate::quad_model::LOCAL_CONCAVE_CHAMFER_FEATURE);}
        if book.workflows.iter().find(|w|w.id==b.workflow).is_some_and(|w|w.nodes.iter().any(|n| matches!(&n.modeling,Some(Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{..}})))){crate::editor::feature(doc,LIVE_CUBE_BEVEL_FEATURE);}
    }
    Ok(())
}
pub(crate) fn validate_object_layer_geometry(doc:&Document,book:&wf::Book)->Result<()>{
    let owners=object_geometry_bindings(doc)?;
    if (!owners.is_empty()||book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.object_geometry))&&!doc.required_features.iter().any(|f|f==OBJECT_LAYER_GEOMETRY_FEATURE){return Err("Missing Object Layer Geometry feature".into());}
    let mut layers=BTreeSet::new();let mut outputs=BTreeSet::new();let mut assets=BTreeSet::new();
    for b in &owners{
        if !layers.insert((&b.composition,&b.layer))||!outputs.insert((&b.workflow,&b.output))||!assets.insert(&b.asset)||b.asset==b.base{return Err("Duplicate or recursive Object Layer Geometry owner".into());}
        let recipe=live_object_recipe(doc,book,b)?;
        if matches!(recipe,Geometry::Deform(_))&&!doc.required_features.iter().any(|f|f==LIVE_CUBE_TERMINAL_DEFORM_FEATURE){return Err("Missing live cube terminal deformation feature".into());}
        if uses_ordered_bevel(&recipe)&&!doc.required_features.iter().any(|f|f==crate::quad_model::ORDERED_BEVEL_FEATURE){return Err("Missing ordered Cube bevel feature".into());}
        if uses_live_face_edits(&recipe)&&!doc.required_features.iter().any(|f|f==LIVE_CUBE_FACE_EDITS_FEATURE){return Err("Missing live Cube face edit feature".into());}
        if matches!(recipe,Geometry::StoneModifiers(_))&&!doc.required_features.iter().any(|f|f==LIVE_CUBE_BEVEL_FEATURE){return Err("Missing live Cube Edge Bevel feature".into());}
        let actual=doc.assets.iter().find(|a|a.id==b.asset).and_then(|a|a.primitive.as_ref()).ok_or("Missing live modeled source")?;
        let mut expected=actual.clone();
        let raw_segments=raw_cube(doc,&b.base).ok_or("Missing base cube")?.primitive.as_ref().unwrap().segments;
        set_object_recipe(&mut expected,&recipe,raw_segments)?;
        if actual!=&expected{return Err("Live Object Layer geometry and editable graph disagree".into());}
    }
    Ok(())
}
/// Only disposable graph evaluation proxies read the local pre-model source.
/// The authored Object Layer and existing Layer/Motion edges remain intact.
pub fn inspect_uv_input(doc:&Document,w:&Workflow,id:&str,time:Time)->Result<std::sync::Arc<geometry::Evaluated>>{
    let mut reachable=BTreeSet::new();let mut todo=vec![id.to_string()];
    while let Some(id)=todo.pop(){if reachable.insert(id.clone()){let n=w.nodes.iter().find(|n|n.id==id).ok_or("Missing UV input node")?;todo.extend(n.inputs.iter().flatten().map(|l|l.node.clone()));}}
    let lowered=lower_object_geometry_sources(doc,w,&reachable)?;
    let n=lowered.nodes.iter().find(|n|n.id==id&&n.kind=="uv_placement").ok_or("Missing UV Placement node")?;
    let previous=input(&lowered,n,0)?;
    let upstream=if previous.modeling.is_some(){compile(&lowered,previous)?}else{Geometry::Cube{source:source(previous,"mesh")?,steps:vec![]}};
    let raw_cube=matches!(&upstream,Geometry::Cube{steps,..} if steps.is_empty());
    crate::geometry_uv::source_geometry(doc,&upstream,raw_cube,time).map_err(|e|e.to_string())
}

fn lower_object_geometry_sources(doc:&Document,w:&Workflow,reachable:&BTreeSet<String>)->Result<Workflow>{
    let mut lowered=w.clone();
    for source in &w.nodes{
        if !source.object_geometry||!reachable.contains(&source.id)||!w.nodes.iter().filter(|n|reachable.contains(&n.id)).flat_map(|n|n.inputs.iter().flatten()).any(|l|l.node==source.id&&l.port=="Geometry"){continue;}
        let item=object_geometry_source(doc,w,source)?;
        let mut proxy=wf::new_node(&lowered,"project_source");
        // Collision-free ordinary node identity in this disposable graph.
        wf::bind(doc,&mut proxy,&item)?;
        for n in &mut lowered.nodes{for link in n.inputs.iter_mut().flatten(){if link.node==source.id&&link.port=="Geometry"{link.node=proxy.id.clone();}}}
        lowered.nodes.push(proxy);
    }
    Ok(lowered)
}

// A linked Modeling graph is the editable authority for a native source.
// The primitive recipe is its validated, materialized render cache, not a
// second independently editable stack. The renderer and scene instance IDs
// remain unchanged; native material/transform bindings stay on the layers.
pub const SOURCE_GRAPH_FEATURE:&str="stone-source-graph.v1";
pub const SOURCE_GRAPH_EXT:&str="org.aetherflow.stone-source-graphs";
type Bindings=std::collections::BTreeMap<String,String>;
fn bindings(doc:&Document)->Result<Bindings>{
    doc.extensions.get(SOURCE_GRAPH_EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or_else(||Ok(Bindings::new()))
}
pub fn source_workflow(doc:&Document,asset:&str)->Option<String>{
    bindings(doc).ok()?.get(asset).cloned().or_else(||crate::live_geometry_output::asset_owner(doc,asset).map(|b|b.workflow))
}
pub fn linked_workflow(doc:&Document,workflow:&str)->bool{
    bindings(doc).is_ok_and(|b|b.values().any(|id|id==workflow))
}
fn graph_recipe(w:&Workflow)->Result<crate::stone_modifiers::Stack>{
    let outputs:Vec<_>=w.nodes.iter().filter(|n|n.kind=="geometry_output").collect();
    if outputs.len()!=1{return Err("Linked Stone source requires exactly one 3D Output".into())}
    if let Some(n)=w.nodes.iter().find(|n|n.muted&&!matches!(n.modeling,Some(Settings::StoneModifier{..}))){
        return Err(format!("{} is muted; linked native source cannot provide valid Geometry",n.name));
    }
    let out=outputs[0];
    let terminal=input(w,out,0)?;
    let Geometry::StoneModifiers(stack)=compile(w,terminal)? else{return Err("Linked Stone source requires its connected Stone modifier chain".into())};
    // The linked graph is a strict single chain, not the general image or
    // scene graph. Reject dangling nodes, branches and motion connections.
    let mut seen=BTreeSet::from([out.id.clone()]);
    let mut n=terminal;
    loop{
        if !seen.insert(n.id.clone()){return Err("Cyclic Stone source graph".into())}
        match &n.modeling {
            Some(Settings::StoneModifier{..})|Some(Settings::ProfileExtrude{..})=>{
                if custom_bevel_source(w,n)?.is_some(){
                    let section=input(w,n,1)?;
                    if section.object_layer.is_some()||!section.inputs.is_empty()||!seen.insert(section.id.clone()){
                        return Err("Attached custom Bevel Profile must be one independent connected native leaf source".into());
                    }
                }
                n=input(w,n,0)?;
            }
            None if n.kind=="object"&&n.object_layer.is_none()&&n.inputs.is_empty()=>break,
            Some(Settings::Guide) if n.kind=="curve_guide"&&n.inputs.is_empty()=>break,
            _=>return Err("Unsupported node in linked Stone geometry graph".into()),
        }
    }
    if seen.len()!=w.nodes.len(){return Err("Linked geometry graph requires one fully connected Modeling chain; unrelated nodes belong in another workflow".into())}
    Ok(stack)
}
fn graph(rec:&crate::stone_modifiers::Stack,doc:&Document,name:&str)->Result<Workflow>{
    use crate::stone_modifiers::{Source,Step};
    let mut w=wf::new_workflow(&format!("stone-source-{}",uuid::Uuid::new_v4()),&format!("{} · Geometry",name.chars().take(220).collect::<String>()));
    let reserved:BTreeSet<_>=rec.steps.iter().map(|s|s.id()).collect();
    // Keep source recipe step identity intact, even for legacy arbitrary
    // stable IDs. Generate distinct metadata/output node IDs.
    fn structural_id(w:&Workflow,reserved:&BTreeSet<&str>)->String{
        let mut i=1;
        loop{let id=format!("stone-graph-{i}");if !reserved.contains(id.as_str())&&!w.nodes.iter().any(|n|n.id==id){return id}i+=1;}
    }
    let kind=if crate::curve3d::profile_source(doc,rec.source_id()){"curve_guide"}else{"project_source"};
    let mut base=wf::new_node(&w,kind);base.id=structural_id(&w,&reserved);wf::bind(doc,&mut base,rec.source_id())?;
    base.position=[40.,60.];let mut prev=base.id.clone();w.nodes.push(base);
    if let Source::Profile{depth,..}=&rec.source{
        let mut n=wf::new_node(&w,"profile_extrude");n.id=structural_id(&w,&reserved);
        n.modeling=Some(Settings::ProfileExtrude{depth:*depth,animation:None,side_tint:[1.;3]});
        n.inputs[0]=Some(wf::Link{node:prev,port:"Profile".into()});
        n.position=[40.+220.*w.nodes.len() as f32,60.];prev=n.id.clone();w.nodes.push(n);
    }
    for step in &rec.steps{
        let kind=match step{Step::FractureChip{..}=>"fracture_chip",Step::EdgeBevel{..}=>"edge_bevel",Step::SurfaceDeform{..}=>"surface_deform",Step::FissureGroove{..}=>"fissure_groove",Step::DirectionalFacet{..}=>"directional_facet",Step::FractureShoulder{..}=>"fracture_shoulder"};
        let mut n=wf::new_node(&w,kind);n.id=step.id().into();let mut step=step.clone();
        if let Step::EdgeBevel{profile,..}=&mut step{
            if let Some(asset)=profile.take(){
                let kind=if crate::curve3d::profile_source(doc,&asset){"curve_guide"}else{"project_source"};
                let mut section=wf::new_node(&w,kind);section.id=structural_id(&w,&reserved);wf::bind(doc,&mut section,&asset)?;
                section.position=[40.+220.*w.nodes.len()as f32,240.];let id=section.id.clone();w.nodes.push(section);
                n.mode="customBevelProfile".into();n.inputs.resize(2,None);
                n.inputs[1]=Some(wf::Link{node:id,port:if kind=="curve_guide"{"Curve3D"}else{"Profile"}.into()});
            }
        }
        n.modeling=Some(Settings::StoneModifier{step});
        n.inputs[0]=Some(wf::Link{node:prev,port:"Geometry".into()});
        n.position=[40.+220.*w.nodes.len() as f32,60.];prev=n.id.clone();w.nodes.push(n);
    }
    let mut out=wf::new_node(&w,"geometry_output");out.id=structural_id(&w,&reserved);
    out.inputs[0]=Some(wf::Link{node:prev,port:"Geometry".into()});
    out.position=[40.+220.*w.nodes.len() as f32,60.];w.nodes.push(out);
    if graph_recipe(&w)?!=*rec{return Err("Linked graph did not preserve exact original recipe".into())}
    Ok(w)
}
/// Explicit authoring transaction for an existing shared source. All
/// existing instances remain attached to the same source identity.
pub fn attach_source_graph(doc:&Document,asset:&str)->Result<(Document,String)>{
    if let Some(id)=source_workflow(doc,asset){return Ok((doc.clone(),id))}
    let item=doc.assets.iter().find(|a|a.id==asset).ok_or("Missing Stone source")?;
    let Some(Geometry::StoneModifiers(rec))=geometry::recipe(item) else{return Err("Choose a native Stone Modifiers mesh source".into())};
    let w=graph(rec,doc,&item.name)?;let id=w.id.clone();
    let mut book=wf::read(doc)?;book.workflows.push(w);
    let mut next=doc.clone();let mut owners=bindings(doc)?;
    owners.insert(asset.into(),id.clone());
    next.extensions.insert(SOURCE_GRAPH_EXT.into(),serde_json::to_value(owners).map_err(|e|e.to_string())?);
    crate::editor::feature(&mut next,SOURCE_GRAPH_FEATURE);
    wf::store(&mut next,&book)?;
    next.validate().map_err(|e|e.to_string())?;
    Ok((next,id))
}
/// Update the materialized renderer recipe on a checked workflow transaction.
/// A changed base item identity is not implicitly adopted (creates a new
/// scope/dependency). Depth and existing stone parameters remain editable.
pub(crate) fn sync_source_graphs(doc:&mut Document,book:&wf::Book)->Result<()>{
    let owners=bindings(doc)?;
    let mut workflows=BTreeSet::new();
    for (asset,id) in owners{
        if !workflows.insert(id.clone()){return Err("Geometry graph must own one native source".into())}
        let w=book.workflows.iter().find(|w|w.id==id).ok_or("Cannot delete an attached geometry graph")?;
        let rec=graph_recipe(w)?;
        let index=doc.assets.iter().position(|a|a.id==asset).ok_or("Missing attached Stone source")?;
        let Some(Geometry::StoneModifiers(previous))=geometry::recipe(&doc.assets[index]) else{return Err("Attached source must remain Stone Modifiers".into())};
        if rec.source_id()!=previous.source_id(){return Err("Attached geometry graph cannot silently rebind its base source; create a fresh source instead".into())}
        if rec!=*previous{
            geometry::evaluate(doc,&Geometry::StoneModifiers(rec.clone()),Time{num:0,den:1}).map_err(|e|e.to_string())?;
            doc.assets[index].primitive.as_mut().unwrap().geometry=Some(Geometry::StoneModifiers(rec));
            let p=doc.assets[index].primitive.as_ref().unwrap().clone();crate::primitives::enroll_profile_options(doc,&p);
        }
    }
    Ok(())
}
pub(crate) fn validate_source_graphs(doc:&Document,book:&wf::Book)->Result<()>{
    if !doc.extensions.contains_key(SOURCE_GRAPH_EXT){return Ok(())}
    if !doc.required_features.iter().any(|f|f==SOURCE_GRAPH_FEATURE){return Err("Attached Stone geometry graph feature marker missing".into())}
    let mut ids=BTreeSet::new();
    for (asset,id) in bindings(doc)?{
        if !ids.insert(id.clone()){return Err("Geometry graph has duplicate source owners".into())}
        let w=book.workflows.iter().find(|w|w.id==id).ok_or("Missing attached geometry graph")?;
        let recipe=Geometry::StoneModifiers(graph_recipe(w)?);
        let cached=doc.assets.iter().find(|a|a.id==asset).and_then(geometry::recipe);
        if cached!=Some(&recipe){return Err("Linked geometry graph and materialized source disagree".into())}
    }
    Ok(())
}
/// Scoped MCP path: fork one selected layer, keep any other source instances
/// intact, and attach an actual native node graph to the new editable asset.
pub(crate) fn fork_source_graph(doc:&Document,comp:&str,layer:&str,asset:&str,expected_source:&str,expected_base:&crate::stone_modifiers::Source)->crate::Result<Document>{
    let steps=match doc.assets.iter().find(|a|a.id==expected_source).and_then(geometry::recipe){
        Some(Geometry::StoneModifiers(rec))=>&rec.steps,
        _=>return Err(geometry::invalid("Missing expected Stone recipe"))};
    let next=crate::stone_modifiers::fork_edit(doc,comp,layer,asset,expected_source,expected_base,steps)?;
    let (mut next,_)=attach_source_graph(&next,asset).map_err(|e|geometry::invalid(&e))?;
    crate::project_folders::organize_workflow_items(doc,&mut next).map_err(|e|geometry::invalid(&e))?;
    next.validate()?;Ok(next)
}
