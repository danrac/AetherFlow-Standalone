//! Named text-region materials reuse the native Surface shader, not a second renderer.
use super::{fail, Result};
use crate::{document::Document, lighting::Surface};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const DEFAULT_ID: &str = "aetherflow.default-matte";
pub const FEATURE: &str = "project-materials.v1";
pub const MAPPED_DIFFUSE_FEATURE:&str="mapped-diffuse-mesh-materials.v1";

/// The native conventional mesh shader already samples base textures
/// before lighting. This named-library subset exposes that real diffuse
/// response without reinterpreting Kd as a PBR model or broadening text
/// region/data-map contracts.
fn mapped_diffuse(material:&Material)->bool{
    let s=&material.surface;
    material.graph.is_none()
        &&s.model==crate::lighting::Model::Conventional
        &&s.texture.is_some()
        &&s.maps.is_empty()
        &&s.specular==0.
        &&s.metallic==0.
        &&s.emission==0.
        &&s.transmission==0. && s.subsurface==0.
}
pub fn used_on_text_region(doc:&Document,id:&str)->bool{
    doc.compositions.iter().flat_map(|c|&c.layers).any(|l|
        l.extrusion.as_ref().is_some_and(|e|e.materials.iter().any(|slot|slot.as_deref()==Some(id))))
}
pub fn default_material() -> Material {
    Material { name: "Default Matte".into(), surface: Surface {
        color: [0.5; 3], roughness: 1., specular: 0., ..Surface::default()
    }, graph: None }
}
pub const EXT: &str = "org.aetherflow.text-materials";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub name: String,
    pub surface: Surface,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<GraphSource>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphSource {
    pub workflow: String,
    pub node: String,
}
impl Material {
    pub fn resolved(&self, doc: &Document) -> Result<Surface> {
        let Some(link) = &self.graph else {
            return Ok(self.surface.clone());
        };
        let book = crate::workflows::read_material_book(doc).map_err(|_| fail("Invalid material graph"))?;
        let w = book
            .workflows
            .iter()
            .find(|w| w.id == link.workflow)
            .ok_or_else(|| fail("Missing text material workflow"))?;
        let node = w
            .nodes
            .iter()
            .find(|n| n.id == link.node)
            .ok_or_else(|| fail("Missing text material node"))?;
        match node.kind.as_str() {
            "mesh_material" | "material" => {
                let mut surface=crate::workflows::material_surface(doc,w,node).map_err(|e|fail(&e))?;
                // Named shader state never owns the consuming mesh's geometry normals.
                // Mesh Material workflow execution still uses its original surface flags.
                surface.smooth=false;surface.imported_normals=false;Ok(surface)
            }
            _ => Err(fail(
                "Text region requires a Material or Mesh Material node",
            )),
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    version: u32,
    materials: BTreeMap<String, Material>,
}
pub fn list(doc: &Document) -> BTreeMap<String, Material> {
    let mut materials = read(doc).map(|v| v.materials).unwrap_or_default();
    if doc.required_features.iter().any(|f|f == FEATURE) {
        materials.insert(DEFAULT_ID.into(), default_material());
    }
    materials
}
/// Resolve one asset without cloning/parsing the entire library on each
/// renderer surface query. Validation still checks the full library.
pub fn get(doc:&Document,id:&str)->Option<Material>{
    if id==DEFAULT_ID {
        return doc.required_features.iter().any(|f|f==FEATURE).then(default_material);
    }
    serde_json::from_value(doc.extensions.get(EXT)?.get("materials")?.get(id)?.clone()).ok()
}
fn read(doc: &Document) -> Result<Library> {
    doc.extensions.get(EXT).map_or_else(
        || {
            Ok(Library {
                version: 1,
                ..Default::default()
            })
        },
        |v| serde_json::from_value(v.clone()).map_err(|_| fail("Malformed text material library")),
    )
}
/// Existing named aliases remain valid layer bindings in legacy projects.
/// Pick one canonical persisted ID on future assignment; no new alias is
/// created merely because the graph node was selected in the Shader panel.
pub fn graph_bindings(doc:&Document,workflow:&str,node:&str)->Vec<String>{
    read(doc).map(|library|library.materials.into_iter().filter_map(|(id,m)|
        m.graph.as_ref().is_some_and(|g|g.workflow==workflow&&g.node==node).then_some(id)).collect()).unwrap_or_default()
}
/// The authored node is the authoritative display name for its live shader.
/// Keep legacy binding IDs unchanged; only an actual graph edit synchronizes
/// names, never opening the Shader panel or a project.
pub(crate) fn sync_graph_names(doc:&mut Document,previous:Option<&crate::workflows::Book>,book:&crate::workflows::Book)->Result<()>{
    let mut library=read(doc)?;let mut changed=false;
    for material in library.materials.values_mut(){
        let Some(link)=&material.graph else{continue};
        let Some(node)=book.workflows.iter().find(|w|w.id==link.workflow)
            .and_then(|w|w.nodes.iter().find(|n|n.id==link.node))else{continue};
        let renamed=previous.and_then(|book|book.workflows.iter().find(|w|w.id==link.workflow))
            .and_then(|w|w.nodes.iter().find(|n|n.id==link.node)).is_some_and(|n|n.name!=node.name);
        if renamed&&!node.name.trim().is_empty()&&material.name!=node.name{
            material.name=node.name.clone();changed=true;
        }
    }
    if changed{doc.extensions.insert(EXT.into(),serde_json::to_value(library).map_err(|_|fail("Invalid graph material names"))?);}
    Ok(())
}
/// Delete every legacy alias for the one graph identity, retaining the graph
/// source itself. All object and text-region bindings fall back atomically.
pub fn delete_graph_bindings(doc:&Document,workflow:&str,node:&str)->Result<Document>{
    let ids=graph_bindings(doc,workflow,node);
    let mut next=doc.clone();
    for id in ids{next=delete(&next,&id)?;}
    Ok(next)
}
pub fn validate(doc: &Document) -> Result<()> {
    let library = read(doc)?;
    if library.version != 1
        || library.materials.len() > 64
        || (doc.extensions.contains_key(EXT)
            && !doc
                .required_features
                .iter()
                .any(|f| f == "text-materials.v1"))
    {
        return Err(fail(
            "Text materials require version 1, text-materials.v1 and at most 64 materials",
        ));
    }
    if library.materials.contains_key(DEFAULT_ID) {
        return Err(fail("Default Matte is a protected built-in material"));
    }
    let all = list(doc);
    for layer in doc.compositions.iter().flat_map(|c| &c.layers) {
        if let Some(id) = &layer.material {
            if !doc.required_features.iter().any(|f|f == FEATURE)
                || layer.extrusion.is_some() || !all.contains_key(id)
                || (!mesh_instance(doc,layer) && !(all.get(id).and_then(|m|m.resolved(doc).ok())
                    .is_some_and(|s|s.model==crate::lighting::Model::Holdout)&&crate::lighting::holdout_layer_compatible(doc,layer))) {
                return Err(fail("Invalid shared object material binding"));
            }
        }
    }
    for (id, m) in library.materials {
        let resolved = m.resolved(doc)?;
        let s = &resolved;
        if m.graph.is_some()
            && !doc
                .required_features
                .iter()
                .any(|f| f == "text-region-maps.v1")
        {
            return Err(fail("Linked text materials require text-region-maps.v1"));
        }
        crate::lighting::validate_model(doc, s)?;
        if s.model==crate::lighting::Model::Holdout && used_on_text_region(doc,&id){
            return Err(fail("Geometry Holdout cannot be assigned to text regions"));
        }
        if s.mapping.triplanar()&&(m.graph.is_none()||used_on_text_region(doc,&id)||!doc.required_features.iter().any(|f|f=="triplanar-graph.v1")){return Err(fail("Shared triplanar materials require a graph-linked native mesh; text surfaces are unsupported"));}
        if s.object_field.is_some(){return Err(fail("Object fields require direct unshared native mesh surfaces"));}
        // One graph-owned whole mesh material may retain the narrow UV
        // closed Height + Normal residual tier. No text/face/Instance reuse,
        // no shared deformation recipe across distinct native owners.
        let mut direct_users=doc.compositions.iter().flat_map(|c|&c.layers).filter(|l|l.material.as_deref()==Some(id.as_str()));
        let owner=direct_users.next();
        let residual_uv_named=!s.mapping.triplanar()&&m.graph.is_some()
            &&s.maps.displacement_direction==crate::lighting::DisplacementDirection::ClosedSurfaceNormal
            &&doc.required_features.iter().any(|f|f==crate::surface_bump::RESIDUAL_FEATURE)
            &&s.maps.workflow.contains_key("Height")&&s.maps.workflow.keys().all(|k|matches!(k.as_str(),"Height"|"Normal"))
            &&!used_on_text_region(doc,&id)&&direct_users.next().is_none()
            &&owner.is_none_or(|l|l.scene_3d&&l.extrusion.is_none()&&l.modifiers.is_empty()
                &&crate::face_materials::slots(doc,&l.id).is_empty()&&crate::face_materials::profile_slots(doc,&l.id).is_empty()
                &&l.source.as_ref().and_then(|sid|doc.assets.iter().find(|a|&a.id==sid)).and_then(|a|a.primitive.as_ref()).is_some_and(|p|p.kind=="cube"&&p.geometry.is_none()))
            &&!doc.compositions.iter().flat_map(|c|&c.layers).any(|l|crate::geometry_material::instance_material_ids(doc,&l.id).is_some_and(|(whole,faces)|whole.as_deref()==Some(id.as_str())||faces.iter().any(|s|s.material==id)));
        if !s.maps.displacement_direction.is_default()&&!(residual_uv_named||s.mapping.triplanar()&&m.graph.is_some()&&s.maps.displacement_direction==crate::lighting::DisplacementDirection::ClosedSurfaceNormal){
            return Err(fail("Surface-normal displacement is an unshared mesh setting, not a named material"));
        }
        if (s.transmission_roughness>0. || s.subsurface>0.) && used_on_text_region(doc,&id) {
            return Err(fail("Rough entry and subsurface scattering require closed native primitives and cannot be assigned to text regions"));
        }
        s.mapping.validate()?;
        let mapped = s.texture.is_some()
            || !s.maps.is_empty()
            || !s.mapping.is_default()
            || s.filter != crate::mesh_texture::Filter::default();
        if mapped {
            if !doc.required_features.iter().any(|f|f=="text-region-maps.v1"){
                return Err(fail("Named mapped materials require text-region-maps.v1"));
            }
            if s.model != crate::lighting::Model::MetallicRoughness {
                if !mapped_diffuse(&m)||!doc.required_features.iter().any(|f|f==MAPPED_DIFFUSE_FEATURE)
                    ||!doc.required_features.iter().any(|f|f=="mesh-textures.v1"){
                    return Err(fail("Mapped conventional materials require an opaque zero-specular diffuse base image, no data maps or graph, and mapped-diffuse-mesh-materials.v1"));
                }
                if used_on_text_region(doc,&id){
                    return Err(fail("Mapped diffuse materials are mesh-only; text regions require metallic/roughness shading"));
                }
            }
            if s.maps.displacement != 0. &&
                (!doc.required_features.iter().any(|f|f==FEATURE) ||
                 doc.compositions.iter().flat_map(|c|&c.layers).any(|l|l.extrusion.as_ref().is_some_and(|e|e.materials.iter().any(|slot|slot.as_deref()==Some(id.as_str()))))) {
                return Err(fail("Geometric displacement is not supported on editable text-region surfaces"));
            }
            if !s.maps.displacement.is_finite() || s.maps.displacement.abs()>100. {
                return Err(fail("Invalid material displacement"));
            }
            if (s.maps.normal.is_some() || s.maps.workflow.contains_key("Normal"))
                && s.mapping.has_mirror()
            {
                return Err(fail(
                    "Normal-mapped text requires Clamp or Repeat addressing",
                ));
            }
            for asset in s.texture.iter().chain(s.maps.ids()) {
                if !doc
                    .assets
                    .iter()
                    .any(|a| &a.id == asset && a.kind == "image")
                {
                    return Err(fail(
                        "Text region map must reference an existing image asset",
                    ));
                }
            }
            for (port, settings) in &s.maps.recipes {
                let assigned = match port.as_str() {
                    "Normal" => s.maps.normal.is_some(),
                    "Roughness" => s.maps.roughness.is_some(),
                    "Metallic" => s.maps.metallic.is_some(),
                    "Occlusion" => s.maps.occlusion.is_some(),
                    "Height" => s.maps.height.is_some(),
                    _ => false,
                };
                if !assigned || !settings.valid() {
                    return Err(fail(
                        "Text region recipe requires a valid assigned map image",
                    ));
                }
            }
            let book = crate::workflows::read_material_book(doc)
                .map_err(|_| fail("Invalid text-region workflow source"))?;
            for (port, reference) in &s.maps.workflow {
                if crate::material_instance_variation::is_reference(reference){return Err(fail("Ephemeral Material Instance references cannot be stored in a master asset"));}
                let (_,_,source_port)=crate::workflows::resolve_image_reference(&book,reference).map_err(|_|fail("Invalid material workflow image source"))?;
                if !crate::workflows::image_source_role_compatible(&source_port,port){
                    return Err(fail("Material map needs the matching typed role or an explicit rendered Image"));
                }
            }
        }
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"-_.".contains(&v))
            || m.name.trim().is_empty()
            || m.name.len() > 256
            || s.smooth
            || s.imported_normals
            || !s.enabled
            || s.color
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || !s.roughness.is_finite()
            || !(0. ..=1.).contains(&s.roughness)
            || !s.specular.is_finite()
            || !(0. ..=1.).contains(&s.specular)
            || !s.emission.is_finite()
            || !(0. ..=100.).contains(&s.emission)
        {
            return Err(fail(
                "Invalid named text material; imported/smooth normals are not supported on text regions",
            ));
        }
    }
    Ok(())
}
pub fn set(doc: &Document, id: &str, value: Option<Material>) -> Result<Document> {
    set_impl(doc,id,value,true)
}
pub(crate) fn set_graph_native(doc:&Document,id:&str,value:Material)->Result<Document>{
    set_impl(doc,id,Some(value),false)
}
fn set_impl(doc: &Document, id: &str, value: Option<Material>, validate:bool) -> Result<Document> {
    if id == DEFAULT_ID { return Err(fail("Default Matte cannot be edited or deleted")); }
    let mut next = doc.clone();
    let mut library = read(doc)?;
    if let Some(value) = value {
        if value.graph.is_some() {
            // The same graph remains live while its inputs are edited.
            for feature in [
                "text-region-maps.v1",
                "mesh-textures.v1",
                "pbr-materials.v1",
                "material-data-maps.v1",
                "normal-maps.v1",
                "material-node.v1",
                "texture-mapping.v1",
                "texture-mips.v1",
            ] {
                crate::editor::feature(&mut next, feature);
            }
        }
        if value.surface.mapping.uses_axis_addressing(){crate::editor::feature(&mut next,"texture-axis-address.v1");}
        if value.surface.mapping.rotation_degrees != 0. {
            crate::editor::feature(&mut next, "texture-uv-rotation.v1");
        }
        crate::lighting::enroll_transport(&mut next,&value.resolved(doc)?);
        if value.graph.is_some()&&value.resolved(doc)?.mapping.triplanar(){crate::editor::feature(&mut next,"triplanar-graph.v1");crate::editor::feature(&mut next,FEATURE);}
        if value.resolved(doc)?.transmission > 0. {crate::lighting::enroll_transmission_features(&mut next);}
        if value.surface.emission_color != [1.;3] {crate::editor::feature(&mut next,"emission-color.v1");}
        if value.surface.model == crate::lighting::Model::MetallicRoughness {
            crate::editor::feature(&mut next, "pbr-materials.v1");
        }
        if value.surface.texture.is_some()
            || !value.surface.maps.is_empty()
            || !value.surface.mapping.is_default()
            || value.surface.filter != crate::mesh_texture::Filter::default()
        {
            crate::editor::feature(&mut next, "text-region-maps.v1");
            crate::editor::feature(&mut next, "mesh-textures.v1");
            if !value.surface.maps.is_empty() {
                crate::editor::feature(&mut next, "material-data-maps.v1");
            }
            if value.surface.maps.normal.is_some()
                || value.surface.maps.workflow.contains_key("Normal")
            {
                crate::editor::feature(&mut next, "normal-maps.v1");
            }
            if !value.surface.maps.recipes.is_empty() {
                crate::editor::feature(&mut next, "material-node.v1");
            }
            if !value.surface.mapping.is_default() {
                crate::editor::feature(&mut next, "texture-mapping.v1");
            }
            if value.surface.filter == crate::mesh_texture::Filter::Trilinear {
                crate::editor::feature(&mut next, "texture-mips.v1");
            }
        }
        if mapped_diffuse(&value){
            crate::editor::feature(&mut next,MAPPED_DIFFUSE_FEATURE);
        }
        library.materials.insert(id.into(), value);
    } else {
        library.materials.remove(id);
    }
    next.extensions.insert(
        EXT.into(),
        serde_json::to_value(library).map_err(|_| fail("Invalid material data"))?,
    );
    crate::editor::feature(&mut next, "text-materials.v1");
    crate::lighting::enroll_stone_cap_height(&mut next);
    if validate{next.validate()?;}
    Ok(next)
}

/// A material assignment belongs to an actual editable scene instance, not its source.
fn mesh_instance(doc: &Document, l: &crate::document::Layer) -> bool {
    l.source.as_ref().is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh"))
}
pub fn assignable(doc: &Document, l: &crate::document::Layer) -> bool {
    l.scene_3d && (l.extrusion.is_some() || mesh_instance(doc,l) || crate::lighting::holdout_layer_compatible(doc,l))
}
/// Region None deliberately assigns all four text faces. Ordinary meshes have one surface.
pub fn assign(doc: &Document, ids: &[String], region: Option<usize>, material: &str) -> Result<Document> {
    assign_impl(doc,ids,region,material,true)
}
pub(crate) fn assign_graph_native(doc:&Document,id:&str,material:&str)->Result<Document>{
    assign_impl(doc,&[id.into()],None,material,false)
}
fn assign_impl(doc: &Document, ids: &[String], region: Option<usize>, material: &str, validate:bool) -> Result<Document> {
    let mut next = doc.clone();
    crate::editor::feature(&mut next, FEATURE);
    crate::editor::feature(&mut next, "surface-lighting.v1");
    crate::editor::feature(&mut next, "text-materials.v1");
    if !list(&next).contains_key(material) || ids.is_empty() || region.is_some_and(|r|r >= 4) {
        return Err(fail("Choose an existing material and at least one object"));
    }
    let named=list(&next).remove(material).unwrap();
    let mesh_only=mapped_diffuse(&named);
    let shared=named.resolved(&next)?;
    crate::lighting::enroll_transport(&mut next,&shared);
    if shared.mapping.triplanar()&&named.graph.is_some(){crate::editor::feature(&mut next,"triplanar-graph.v1");}
    if shared.maps.has_height_displacement()&&shared.mapping.triplanar()&&ids.iter().any(|id|doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id).and_then(|l|l.source.as_ref()).and_then(|s|doc.assets.iter().find(|a|&a.id==s)).and_then(|a|a.primitive.as_ref()).is_some_and(crate::closed_displacement::is_bevel)){crate::editor::feature(&mut next,crate::closed_displacement::BEVEL_FEATURE);}
    if shared.transmission>0. {crate::lighting::enroll_transmission_features(&mut next);}
    if shared.texture.is_some() || !shared.maps.is_empty() {
        crate::editor::feature(&mut next,"primitive-textures.v1");
    }
    for id in ids {
        let l = doc.compositions.iter().flat_map(|c| &c.layers).find(|l| &l.id == id)
            .ok_or_else(|| fail("Selected object no longer exists"))?;
        let holdout=shared.model==crate::lighting::Model::Holdout;
        if holdout && (region.is_some()||!crate::lighting::holdout_layer_compatible(doc,l)){
            return Err(fail("Geometry Holdout requires opaque direct 3D meshes or plain solids; no region assignment"));
        }
        let solid=!mesh_instance(doc,l)&&l.extrusion.is_none();
        if !assignable(doc,l) || solid && !holdout && material!=DEFAULT_ID {
            return Err(fail("Select a 3D mesh or extruded text object; plain 3D solids support Geometry Holdout only"));
        }
        if shared.mapping.triplanar()&&l.extrusion.is_some(){return Err(fail("Triplanar graph projection is native-mesh only"));}
        if mesh_only && l.extrusion.is_some(){
            return Err(fail("Mapped diffuse materials are mesh-only; text regions require metallic/roughness shading"));
        }
        if l.material.as_deref()!=Some(material){crate::material_instance_variation::remove(&mut next,id);}
        let l = next.compositions.iter_mut().flat_map(|c| &mut c.layers).find(|l| &l.id == id).unwrap();
        if let Some(e) = &mut l.extrusion {
            for (index, slot) in e.materials.iter_mut().enumerate() {
                if region.is_none_or(|r|r == index) { *slot = Some(material.into()); }
            }
        } else { l.material = if solid && material==DEFAULT_ID{None}else{Some(material.into())}; }
    }
    crate::lighting::enroll_stone_cap_height(&mut next);
    if validate{next.validate()?;}
    Ok(next)
}
/// Delete the resource and replace every existing binding in a single document transaction.
pub fn delete(doc: &Document, id: &str) -> Result<Document> {
    if id == DEFAULT_ID || !read(doc)?.materials.contains_key(id) {
        return Err(fail("Choose a deletable project material"));
    }
    let mut next = doc.clone();
    crate::editor::feature(&mut next, FEATURE);
    crate::material_instance_variation::remove_master(&mut next,id);
    let mesh_ids:std::collections::BTreeSet<_>=doc.assets.iter().filter(|a|a.kind=="mesh").map(|a|a.id.clone()).collect();
    for l in next.compositions.iter_mut().flat_map(|c| &mut c.layers) {
        if l.material.as_deref() == Some(id) { l.material = l.source.as_ref().filter(|id|mesh_ids.contains(*id)).map(|_|DEFAULT_ID.into()); }
        if let Some(e) = &mut l.extrusion {
            for slot in &mut e.materials {
                if slot.as_deref() == Some(id) { *slot = Some(DEFAULT_ID.into()); }
            }
        }
    }
    crate::glb_import::replace_deleted_material(&mut next,id)?;
    set(&next,id,None)
}

#[cfg(test)]
mod shared_tests {
    use super::*;
    use crate::{editor, lighting, primitives, session::{Session, Command}};
    #[test]
    #[ignore = "native GPU material assignment regression"]
    fn shared_material_native_pixels_and_editable_save() {
        use crate::{render, document::Time, export};
        let mut doc=editor::blank();
        doc.composition_mut().width=384;doc.composition_mut().height=160;
        let (doc,a)=primitives::add(&doc,"sphere").unwrap();
        let (doc,b)=primitives::add(&doc,"sphere").unwrap();
        let (mut doc,c)=primitives::add(&doc,"sphere").unwrap();
        for (index,id) in [&a,&b,&c].into_iter().enumerate(){
            let l=doc.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
            let tr=l.object_transform.as_mut().unwrap();
            tr.position=[64.+128.*index as f64,80.,0.];tr.scale=[0.26;3];
        }
        let red=Surface{color:[0.95,0.01,0.01],roughness:0.65,..Surface::default()};
        let doc=set(&doc,"red",Some(Material{name:"Red".into(),surface:red,graph:None})).unwrap();
        let assigned=assign(&doc,&[a.clone(),b.clone()],None,"red").unwrap();
        let removed=assign(&assigned,&[a.clone()],None,DEFAULT_ID).unwrap();
        let deleted=delete(&assigned,"red").unwrap();
        let render=|doc:&Document|{
            let f=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap();
            let png=export::gpu_image_bytes(&f,export::ImageFormat::Png8,None,&std::sync::atomic::AtomicBool::new(false)).unwrap();
            image::load_from_memory(&png).unwrap().to_rgba8()
        };
        let before=render(&assigned);
        let remove=render(&removed);
        let after=render(&deleted);
        let delta=|a:&image::RgbaImage,b:&image::RgbaImage,region:u32| {
            (0..160).flat_map(|y|(region*128..(region+1)*128).map(move |x|(x,y)))
                .filter(|&(x,y)|a.get_pixel(x,y)!=b.get_pixel(x,y)).count()
        };
        let changed=(0..3).map(|i|delta(&before,&after,i)).collect::<Vec<_>>();
        eprintln!("Shared material deletion RGB(A) changed pixels by object: {changed:?}");
        assert!(changed[0]>100&&changed[1]>100&&changed[2]==0);
        assert!(delta(&before,&remove,0)>100);
        assert_eq!(delta(&before,&remove,1),0);assert_eq!(delta(&before,&remove,2),0);
        assert!(before.pixels().zip(after.pixels()).all(|(a,b)|a[3]==b[3]));
        let reopened=Document::parse(&deleted.serialize().unwrap()).unwrap();
        assert_eq!(render(&reopened),after);
        if let Some(dir)=std::env::var_os("AETHERFLOW_MATERIAL_PROOF_DIR"){
            let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
            before.save(dir.join("Shared.png")).unwrap();
            remove.save(dir.join("Removed.png")).unwrap();
            after.save(dir.join("Deleted.png")).unwrap();
            std::fs::write(dir.join("Shared-Material.afp"), assigned.serialize().unwrap()).unwrap();
            std::fs::write(dir.join("Deleted-Material.afp"), deleted.serialize().unwrap()).unwrap();
        }
    }

    #[test]
    fn shared_material_remove_delete_default_undo_redo_roundtrip() {
        let (doc,a)=primitives::add(&editor::blank(),"cube").unwrap();
        let (doc,b)=primitives::add(&doc,"sphere").unwrap();
        let (doc,c)=primitives::add(&doc,"cube").unwrap();
        let initial=lighting::surface(&doc,&c).unwrap();
        let red=Surface{color:[0.9,0.02,0.01],..Surface::default()};
        let doc=set(&doc,"red",Some(Material{name:"Red".into(),surface:red.clone(),graph:None})).unwrap();
        let assigned=assign(&doc,&[a.clone(),b.clone()],None,"red").unwrap();
        assert_eq!(lighting::surface(&assigned,&a).unwrap().color,red.color);
        assert_eq!(lighting::surface(&assigned,&b).unwrap().color,red.color);
        assert_eq!(lighting::surface(&assigned,&c).unwrap(), initial);
        let removed=assign(&assigned,&[a.clone()],None,DEFAULT_ID).unwrap();
        assert_eq!(lighting::surface(&removed,&a).unwrap().color,default_material().surface.color);
        assert_eq!(lighting::surface(&removed,&b).unwrap().color,red.color);
        assert!(list(&removed).contains_key("red"));
        let deleted=delete(&assigned,"red").unwrap();
        let mut session=Session::new(assigned.clone()).unwrap();
        let rev=session.apply(session.revision(),&[Command::ReplaceDocument{document:deleted.clone()}]).unwrap();
        assert!(!list(&deleted).contains_key("red"));
        assert_eq!(lighting::surface(&deleted,&a).unwrap().color, default_material().surface.color);
        assert_eq!(lighting::surface(&deleted,&b).unwrap().color, default_material().surface.color);
        assert_eq!(lighting::surface(&deleted,&c).unwrap(),initial);
        let rev=session.undo(rev).unwrap();
        assert_eq!(session.snapshot().document, assigned);
        session.redo(rev).unwrap();
        assert_eq!(session.snapshot().document,deleted);
        let reopened:Document=serde_json::from_slice(&serde_json::to_vec(&deleted).unwrap()).unwrap();
        reopened.validate().unwrap();
        assert_eq!(reopened,deleted);
        let nested = assigned.clone();
        let root=nested.composition().id.clone();
        let (mut nested,child)=editor::composition_from_item(&nested,&root).unwrap();
        // Remove generated root reference (avoid a cycle) and move a real distinct
        // instance into the child, then instantiate child in the root.
        let child_comp=nested.composition_mut();
        child_comp.layers.clear();child_comp.layer_order.clear();
        let moved=nested.compositions.iter_mut().find(|c|c.id==root).unwrap();
        let index=moved.layers.iter().position(|l|l.id==b).unwrap();
        let layer=moved.layers.remove(index);moved.layer_order.retain(|id|id!=&b);
        nested.composition_mut().layers.push(layer);nested.composition_mut().layer_order.push(b.clone());
        nested.active_composition=Some(root);
        let (_,Command::ReplaceDocument{document:nested})=editor::instance(&nested,&child).unwrap()else{panic!()};
        let all=delete(&nested,"red").unwrap();
        assert_eq!(lighting::surface(&all,&b).unwrap().color,default_material().surface.color);
        assert_eq!(lighting::surface(&all,&a).unwrap().color,default_material().surface.color);
        assert!(delete(&deleted,DEFAULT_ID).is_err());
        assert!(set(&deleted,DEFAULT_ID,Some(default_material())).is_err());
    }
}

