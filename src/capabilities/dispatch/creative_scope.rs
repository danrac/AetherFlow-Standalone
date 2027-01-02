//! Resource bindings in advanced operations obey the same host read scope as instances.
use crate::{
    creative::Operation,
    document::{Document, ParticleSpriteSource},
    error, Result,
};
pub(super) fn check(
    doc: &Document,
    comp: &str,
    operation: &Operation,
    readable: &dyn Fn(&str) -> bool,
    existing_workflow: &dyn Fn(&str) -> bool,
) -> Result<()> {
    let source = |id: &str| {
        if readable(id) {
            Ok(())
        } else {
            Err(error(
                "PERMISSION_DENIED",
                "source",
                "Source asset/composition is outside the host-approved read scope",
            ))
        }
    };
    match operation {
        Operation::Batch { operations } => {
            if operations.is_empty()
                || operations.len() > 32
                || operations
                    .iter()
                    .any(|op| matches!(op, Operation::Batch { .. }))
            {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "operations",
                    "Use 1..32 operations without nested batches",
                ));
            }
            let mut owned = std::collections::BTreeSet::new();
            for (i,op) in operations.iter().enumerate() {
                check(doc, comp, op, &|id| readable(id) || owned.contains(id),existing_workflow)
                    .map_err(|e|crate::creative::batch_index_error(i,crate::creative::batch_operation_kind(op),e))?;
                if let Operation::NullLayer{asset_id,..} | Operation::Path { asset_id, .. } | Operation::EditPath { asset_id, .. } | Operation::EditDeformation{asset_id,..} | Operation::EditStoneModifiers{asset_id,..} | Operation::AttachStoneGraph{asset_id,..} | Operation::EditRoundedEdgeRelief{asset_id,..} = op
                {
                    if !owned.insert(asset_id.clone()) {
                        return Err(error("INVALID_REFERENCE","path.assetId","Choose a unique fresh source asset ID for each path."));
                    }
                }
                if let Operation::Curve3d {settings}=op {
                    if !owned.insert(settings.asset_id.clone()) {
                        return Err(error("INVALID_REFERENCE","curve3d.assetId","Choose a unique fresh Curve3D asset ID."));
                    }
                }
                if let Operation::Object3d {object}=op {
                    // Only a freshly created asset can be used by another op in
                    // this batch; the journal still validates every op atomically.
                    if !owned.insert(object.asset_id.clone()) {
                        return Err(error("INVALID_REFERENCE","object.assetId","Choose a unique fresh asset ID for each object."));
                    }
                }
            }
        }
        Operation::CubeUvPlacement{layer,..}=>{if !doc.compositions.iter().find(|c|c.id==comp).is_some_and(|c|c.layers.iter().any(|l|l.id==*layer)){return Err(error("PERMISSION_DENIED","uvPlacement","Cube UV layer must belong to the authorized composition"));}},
        Operation::WorkflowEdit{edit}=>{
            if existing_workflow(&edit.workflow_id){let scoped=crate::creative::workflow::authorize_existing(doc,comp,&edit.workflow_id,readable)?;crate::creative::workflow::check_scope(&scoped,comp,edit,readable)?;}
            else{crate::creative::workflow::check_scope(doc,comp,edit,readable)?;}
        },
        Operation::Rigging{layer,constraints}=>{
            let c=doc.compositions.iter().find(|c|c.id==comp).ok_or_else(||error("PERMISSION_DENIED","rigging","Composition outside scope"))?;
            if !c.layers.iter().any(|l|l.id==*layer)||constraints.iter().any(|r|!c.layers.iter().any(|l|l.id==r.source())){return Err(error("PERMISSION_DENIED","rigging","Rig destination and every driver/target must belong to the authorized composition"));}
        },
        Operation::NullLayer{id,asset_id,..}=>crate::creative::validate_new_path_ids(doc,id,asset_id)?,
        Operation::Path{id,asset_id,..}=>crate::creative::validate_new_path_ids(doc,id,asset_id)?,
        Operation::EditPath{asset_id,..}=>{
            if !crate::primitives::object_id_fresh(doc,asset_id) {
                return Err(error("INVALID_REFERENCE","path.assetId","Path edits must fork to a fresh source asset."));
            }
        }
        Operation::Curve3d{settings}=>settings.validate_new_ids(doc)?,
        Operation::EditCurve3d{settings}=>{
            for id in crate::creative::curve3d::edit_dependencies(doc,comp,settings)?{source(&id)?;}
        }
        Operation::EditRoundedEdgeRelief{layer,asset_id,..}=>{
            let(old,solid)=crate::profile_solid::editable_edge_relief(doc,comp,layer)?;source(&old)?;source(&solid.shape)?;
            if !crate::primitives::object_id_fresh(doc,asset_id){return Err(error("INVALID_REFERENCE","assetId","Edge relief editing forks fresh source"))}
        }
        Operation::EditStoneModifiers{layer,asset_id,..}|Operation::AttachStoneGraph{layer,asset_id}=>{
            let(old,base)=crate::stone_modifiers::editable_source(doc,comp,layer)?;source(&old)?;
            match base{crate::stone_modifiers::Source::Cube{source:id}|crate::stone_modifiers::Source::Profile{shape:id,..}=>source(&id)?}
            if let Some(crate::geometry::Geometry::StoneModifiers(stack))=doc.assets.iter().find(|a|a.id==old).and_then(crate::geometry::recipe){
                for id in stack.steps.iter().filter_map(crate::stone_modifiers::Step::bevel_profile){source(id)?;}
            }
            if let Operation::EditStoneModifiers{steps,..}=operation{for id in steps.iter().filter_map(crate::stone_modifiers::Step::bevel_profile){source(id)?;}}
            if !crate::primitives::object_id_fresh(doc,asset_id){return Err(error("INVALID_REFERENCE","assetId","Stone edit must fork fresh source"))}
        }
        Operation::EditDeformation{layer,asset_id,..}=>{
            let (old,base)=crate::deformation::editable_native_source(doc,comp,layer)?;
            source(&old)?;source(&base)?;
            if !crate::primitives::object_id_fresh(doc,asset_id){return Err(error("INVALID_REFERENCE","assetId","Deformation editing forks a fresh source"));}
        }
        Operation::Object3d{object}=>{
            object.validate_new_ids(doc)?;
            use crate::primitives::ObjectGeometry;
            match &object.geometry {
                ObjectGeometry::Primitive{..}=>{},
                ObjectGeometry::ModelCube{source:id,steps}=>{source(id)?;for profile in steps.iter().filter_map(crate::quad_model::bevel_profile){source(profile)?;}}
                ObjectGeometry::ExtrudeShape{shape:id,..}|ObjectGeometry::Deform{source:id,..}=>source(id)?,
                ObjectGeometry::StoneModifiers{source:base,steps}=>{
                    match base{crate::stone_modifiers::Source::Cube{source:id}|crate::stone_modifiers::Source::Profile{shape:id,..}=>source(id)?}
                    for id in steps.iter().filter_map(crate::stone_modifiers::Step::bevel_profile){source(id)?;}
                },
                ObjectGeometry::ProfileSolid{solid}=>{
                    source(&solid.shape)?;
                    if let Some(id)=&solid.guide{source(id)?;}
                    solid.validate()?;
                }
            }
        }
        Operation::ProfileSolid{solid}=>{
            source(&solid.shape)?;
            if let Some(id)=&solid.guide{source(id)?;}
            solid.validate()?;
        }
        Operation::ModelCube{source:id,steps}=>{source(id)?;for profile in steps.iter().filter_map(crate::quad_model::bevel_profile){source(profile)?;}}
        Operation::ExtrudeShape{shape:id,..} | Operation::Instance { source: id, .. } | Operation::Reassign { source: id, .. } => {
            source(id)?
        }
        Operation::RenderSettings{settings}=>{if let Some(id)=settings.environment.as_ref().and_then(|e|e.source()){source(id)?;}},
        Operation::MappedTextMaterial {material}=>{for id in material.source_ids(){source(id)?;}},
        Operation::LightLinkGroup{settings}=>{settings.settings(comp)?;}
        Operation::GraphMaterial{settings}=>{for id in settings.dependency_sources(doc,comp)?{source(&id)?;}}
        Operation::AssignExistingMaterial{material_id,layers}=>crate::creative::workflow::check_material_assignment_scope(doc,comp,material_id,layers,readable)?,
        Operation::MaterialInstanceVariation{layer,value}=>{
            let l=doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==*layer)).ok_or_else(||error("PERMISSION_DENIED",layer,"Material Instance outside authorized composition"))?;
            if let Some(v)=value{if l.material.as_deref()!=Some(v.master.as_str()){return Err(error("PERMISSION_DENIED",layer,"Material Instance must preserve exact assigned master"));}
                crate::creative::workflow::check_material_assignment_scope(doc,comp,&v.master,&[layer.clone()],readable)?;}
        },
        Operation::ProceduralHeight{layer,settings}=>{
            settings.validate()?;
            if doc.compositions.iter().find(|c|c.id==comp).is_some_and(|c|c.layers.iter().any(|l|&l.id==layer)){
                let old=crate::creative::procedural_height::target_surface(doc,comp,layer)?;
                for id in old.texture.iter().chain(old.maps.ids()){source(id)?;}
            }
        }
        Operation::SurfaceSettings {layer,settings}=>{
            for binding in [&settings.texture,&settings.height_source,&settings.cavity_source,&settings.normal_source,&settings.roughness_source,&settings.metallic_source,&settings.occlusion_source]{
                if let Some(crate::creative::scene_controls::TextureEdit::Image{asset_id})=binding{source(asset_id)?;}
            }
            // An existing direct mesh may already have image-map bindings. Do
            // not trigger source validation/decoding of unapproved assets.
            if doc.compositions.iter().find(|c|c.id==comp).is_some_and(|c|c.layers.iter().any(|l|&l.id==layer)) {
                let old=crate::creative::scene_controls::cavity_target_surface(doc,comp,layer,settings)?;
                for id in old.texture.iter().chain(old.maps.ids()){source(id)?;}
            }
        }
        Operation::Material { surface, light, .. } => {
            if !surface.maps.workflow.is_empty() {
                return Err(error(
                    "UNSUPPORTED_PROPERTY",
                    "materialWorkflow",
                    "Workflow texture bindings require a separate graph authorization contract",
                ));
            }
            for id in surface
                .texture
                .iter()
                .chain(surface.maps.ids())
                .chain(light.environment.iter().map(|e| &e.source))
            {
                source(id)?;
            }
            if let Some(controller) = &light.controller {
                if !doc
                    .compositions
                    .iter()
                    .find(|c| c.id == comp)
                    .is_some_and(|c| c.layers.iter().any(|l| l.id == *controller))
                {
                    return Err(error(
                        "PERMISSION_DENIED",
                        "controller",
                        "Light controller must belong to the authorized composition",
                    ));
                }
            }
        }
        Operation::Effects { effects, .. } => {
            for effect in effects {
                if effect.simulation_bake.is_some() {
                    return Err(error("UNSUPPORTED_PROPERTY","simulationBake","Agent tools cannot supply file-backed simulation references; use the existing host bake workflow"));
                }
                if let Some(sprite) = &effect.sprite_source {
                    match sprite {
                        ParticleSpriteSource::Image { asset_id } => source(asset_id)?,
                        ParticleSpriteSource::Precomp { composition_id, .. } => {
                            source(composition_id)?
                        }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}
