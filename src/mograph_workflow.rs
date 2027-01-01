//! First native mixed-domain MoGraph workflow bridge.
//! The authored controller's modifier chain remains the only instance
//! evaluator. Workflow nodes hold stable layer references and typed wires;
//! preview compilers create disposable metadata-only source/controller pairs.
use crate::{document::{Document,Layer,Composition,Time},editor,lighting,mograph::{self,Source,Node as NativeNode},workflows::{self as wf,Node,Workflow,Link}};
use std::collections::BTreeMap;
pub const FEATURE:&str="mograph-workflow-bridge.v1";
pub const OUTPUT:&str="mograph_layer";
type WResult<T>=Result<T,String>;
pub fn is_bridge(n:&Node)->bool{n.object_instances||n.kind==OUTPUT||crate::mograph_instance_2d::is_instance(n)}
fn layer<'a>(c:&'a Composition,id:&str)->WResult<&'a Layer>{c.layers.iter().find(|l|l.id==id).ok_or_else(||"Native MoGraph layer is missing; relink its source".into())}
fn controller<'a>(doc:&Document,c:&'a Composition,owner:&str)->WResult<(&'a Layer,&'a Layer)>{
    let owner=layer(c,owner)?;
    let Some(Source::Layer(src))=mograph::source(owner)else{return Err("Choose a native 2D MoGraph controller linked to a layer".into())};
    let source=layer(c,src)?;
    if owner.scene_3d||source.scene_3d||owner.motion_blur||source.motion_blur||c.motion_blur.enabled
        ||crate::parenting::link(doc,&owner.id).is_some()||crate::parenting::link(doc,&source.id).is_some()
        ||owner.matte.is_some()||source.matte.is_some()
        ||owner.modifiers.iter().any(|m|matches!(m.node,Some(NativeNode::Path{..})))
        ||source.source.as_ref().is_some_and(|id|doc.compositions.iter().any(|v|&v.id==id))
        ||owner.effects.iter().any(|e|!mograph::source_effect_supported(e))
    {return Err("MoGraph Workflow preview currently supports unparented 2D layer sources and native Array/Grid/Transform/Fields; 3D, Path guides, nested sources, motion blur or dependency-bearing effects require their original composition".into());}
    let blank=editor::blank();
    if c.working_space!=blank.composition().working_space||c.coverage!=blank.composition().coverage{
        return Err("MoGraph Workflow preview currently requires the original default 2D composition color and coverage settings".into());
    }
    mograph::validate(doc,c,owner).map_err(|e|e.to_string())?;
    Ok((source,owner))
}
pub fn object_eligible(doc:&Document,comp:&str,owner:&str)->bool{
    crate::mograph_geometry::eligible(doc,comp,owner)||doc.compositions.iter().find(|c|c.id==comp).is_some_and(|c|controller(doc,c,owner).is_ok())
}
pub fn eligible_owner(doc:&Document,owner:&str)->bool{object_eligible(doc,&doc.composition().id,owner)}
/// Structural graph admission: the typed bridge does not silently become a
/// raster Image port or transform a separate source instance.
pub fn checked_edge(to:&Node,from:&Node,port:&str)->WResult<()>{
    if to.kind==OUTPUT&&(!(from.object_instances||crate::mograph_instance_2d::is_instance(from))||from.kind!="object"||port!="Instances"){
        return Err("MoGraph Layer Output needs a native Object Layer Instances output".into())
    }
    if port=="Instances"&&to.kind!=OUTPUT&&to.kind!=crate::render_3d_image::KIND{return Err("Instances require MoGraph Layer Output before image processing".into())}
    if from.kind==OUTPUT&&!matches!(to.kind.as_str(),"effect"|"composite"|"matte"|"layer_stack"|"image_output"|"render_output"){
        return Err("MoGraph Layer preview supports effects, Composite, Layer Stack and Viewer; timeline publication and independent source transforms are not yet enabled".into())
    }
    Ok(())
}
fn find<'a>(w:&'a Workflow,id:&str)->WResult<&'a Node>{w.nodes.iter().find(|n|n.id==id).ok_or_else(||"Missing native workflow node".into())}
fn resolve<'a>(doc:&'a Document,w:&Workflow,out:&Node)->WResult<(&'a Layer,&'a Layer,String)>{
    let link=out.inputs.first().and_then(Option::as_ref).ok_or("Connect native Instances to MoGraph Layer")?;
    let object=find(w,&link.node)?;
    checked_edge(out,object,&link.port)?;
    let comp=object.item.as_deref().ok_or("Bind a native MoGraph controller")?;
    let owner=object.object_layer.as_deref().ok_or("Bind a native MoGraph controller")?;
    let c=doc.compositions.iter().find(|v|v.id==comp).ok_or("Native MoGraph composition missing")?;
    let (source,controller)=controller(doc,c,owner)?;
    if object.instance!=wf::Instance::default()||object.inputs.iter().any(Option::is_some)||out.instance!=wf::Instance::default(){
        return Err("Edit the native MoGraph controller transform rather than adding a separate graph-instance transform".into())
    }
    if c.width!=w.width||c.height!=w.height||c.fps!=Time::new(w.fps as i64,1).map_err(|e|e.to_string())?
        ||c.duration!=Time::new(w.frames as i64,w.fps as i64).map_err(|e|e.to_string())?{
        return Err("MoGraph workflow preview must use its native composition dimensions and timing".into())
    }
    Ok((source,controller,comp.into()))
}
/// Disposable evaluation only. Add a metadata-only source/controller pair;
/// the source stays hidden, and the existing native renderer expands the
/// unchanged modifier chain (including explicit wires, delay and inherited
/// source effect stack). Reuse a pair for fan-out in the same compiled view.
pub(crate) fn materialize(doc:&mut Document,w:&Workflow,out:&Node,seen:&mut BTreeMap<(String,String),String>)->WResult<String>{
    let (src,owner,comp)=resolve(doc,w,out)?;
    let key=(comp,owner.id.clone());
    if let Some(id)=seen.get(&key){return Ok(id.clone())}
    let mut source=src.clone(); let mut controller=owner.clone();
    let source_original=source.id.clone();let owner_original=controller.id.clone();
    source.id=editor::unique_layer_id(doc);source.visible=false;
    for n in &mut source.animation_nodes{n.owner=None;}
    let source_id=source.id.clone();
    doc.composition_mut().layer_order.push(source_id.clone());doc.composition_mut().layers.push(source);
    controller.id=editor::unique_layer_id(doc);
    for n in &mut controller.animation_nodes{n.owner=None;}
    controller.modifiers.first_mut().ok_or("Native MoGraph input missing")?.node=Some(NativeNode::Input(Source::Layer(source_id.clone())));
    let controller_id=controller.id.clone();
    doc.composition_mut().layer_order.push(controller_id.clone());doc.composition_mut().layers.push(controller);
    for (from,to) in [(source_original.as_str(),source_id.as_str()),(owner_original.as_str(),controller_id.as_str())]{
        if lighting::surface(doc,from).is_some(){lighting::copy_surface(doc,from,to).map_err(|e|e.to_string())?;}
    }
    seen.insert(key,controller_id.clone());Ok(controller_id)
}
/// A normal Workflow template only stores typed links and a native owner ID.
/// Newly selected source layers generate one normal native MoGraph controller;
/// selecting a controller opens/creates the linked template without cloning it.
pub fn attach_template(doc:&Document,selected:&str)->WResult<(Document,String)>{
    let c=doc.composition();
    let l=layer(c,selected)?;
    let mut next=doc.clone();
    let owner=if mograph::source(l).is_some(){selected.to_owned()}else{
        if l.scene_3d{
            let (created,id)=crate::mograph3d::create(&next,selected).map_err(|e|e.to_string())?;next=created;id
        }else{mograph::create(&mut next,Source::Layer(selected.into())).map_err(|e|e.to_string())?}
    };
    let c=next.composition();let controller=layer(c,&owner)?;
    let mesh_source=if let Some(Source::Mesh(id))=mograph::source(controller){
        if !crate::mograph_geometry::eligible(&next,&c.id,&owner){return Err("Native 3D MoGraph source is not supported".into());}
        Some(id.clone())
    }else{let _=self::controller(&next,c,&owner)?;None};
    let comp=c.id.clone();let owner_name=controller.name.clone();
    let mut book=wf::read(&next)?;
    if let Some(existing)=book.workflows.iter().find(|w|w.nodes.iter().any(|n|n.object_instances&&n.item.as_deref()==Some(comp.as_str())&&n.object_layer.as_deref()==Some(owner.as_str()))){
        return Ok((next,existing.id.clone()))
    }
    if book.workflows.len()>=wf::MAX_WORKFLOWS{return Err("Workflow limit: 128".into())}
    if c.fps.den!=1||!(1..=240).contains(&c.fps.num){return Err("MoGraph workflow preview needs an integer native frame rate".into())}
    let frames=(c.duration.seconds()*c.fps.seconds()).round()as u32;
    if frames==0||Time::new(frames as i64,c.fps.num).map_err(|e|e.to_string())?!=c.duration{return Err("MoGraph workflow preview needs an exact native frame duration".into())}
    let mut i=1;while book.workflows.iter().any(|w|w.id==format!("workflow-{i}")){i+=1;}
    let id=format!("workflow-{i}");
    let mut w=wf::new_workflow(&id,&format!("MoGraph · {owner_name}"));
    w.width=c.width;w.height=c.height;w.fps=c.fps.num as u32;w.frames=frames;
    let raw=if let Some(src)=mesh_source{
        let mut node=wf::new_node(&w,"object_layer");wf::bind(&next,&mut node,&comp)?;wf::bind_object_layer(&next,&mut node,Some(&src))?;
        if !node.object_geometry{return Err("Native 3D MoGraph source needs a real mesh Geometry output".into());}
        node.position=[40.,45.];let id=node.id.clone();w.nodes.push(node);Some(id)
    }else{None};
    let mut source=wf::new_node(&w,"object_layer");wf::bind(&next,&mut source,&comp)?;wf::bind_object_layer(&next,&mut source,Some(&owner))?;
    if let Some(raw)=raw{
        let i=wf::inputs(&source).iter().position(|p|*p=="Geometry").ok_or("No native Geometry input")?;
        source.inputs[i]=Some(Link{node:raw,port:"Geometry".into()});source.position=[300.,45.];
    }else{source.position=[40.,45.];}
    let source_id=source.id.clone();w.nodes.push(source);
    let mut output=wf::new_node(&w,OUTPUT);output.position=[if w.nodes.len()==2{540.}else{280.},45.];output.inputs=vec![Some(Link{node:source_id,port:"Instances".into()})];
    let layer_id=output.id.clone();w.nodes.push(output);
    let mut stack=wf::new_node(&w,"layer_stack");stack.name="Composition · Layer Stack".into();stack.position=[700.,45.];stack.inputs=vec![Some(Link{node:layer_id,port:"Layer".into()})];
    let stack_id=stack.id.clone();w.nodes.push(stack);
    let mut viewer=wf::new_node(&w,"image_output");viewer.position=[920.,45.];viewer.inputs=vec![Some(Link{node:stack_id,port:"Layer".into()})];w.nodes.push(viewer);
    book.workflows.push(w);wf::store(&mut next,&book)?;next.validate().map_err(|e|e.to_string())?;
    Ok((next,id))
}

/// A 3D or graph-native direct 2D controller already exists inside its composition.
/// Evaluate that exact scene, including its authored camera and lights. Do
/// not pretend an unsupported independent mixed 3D graph is rendered.
pub(crate) fn live_3d_preview(doc:&Document,w:&Workflow,output:&str)->WResult<Option<(Document,String)>>{
    fn reachable(w:&Workflow,id:&str,seen:&mut std::collections::BTreeSet<String>)->WResult<bool>{
        if !seen.insert(id.into()){return Ok(false);}
        let n=find(w,id)?;if n.object_mesh_instances||crate::mograph_instance_2d::is_node(n){return Ok(true);}
        for link in n.inputs.iter().flatten(){if reachable(w,&link.node,seen)?{return Ok(true);}}
        Ok(false)
    }
    if !reachable(w,output,&mut Default::default())?{return Ok(None);}
    let effective=wf::effective_workflow(w,output)?;
    let sink=find(&effective,output)?;
    if !matches!(sink.kind.as_str(),"image_output"|"render_output"){return Err("Live direct MoGraph output is viewed in its original composition".into());}
    let one=|n:&Node|->WResult<Link>{
        let mut links=n.inputs.iter().flatten();
        let link=links.next().cloned().ok_or("Connect native MoGraph output")?;
        if links.next().is_some(){return Err("Independent mixed native MoGraph compositing is not yet qualified; use its original composition".into());}
        Ok(link)
    };
    let link=one(sink)?;let mut n=find(&effective,&link.node)?;
    if n.kind=="layer_stack"{let link=one(n)?;n=find(&effective,&link.node)?;}
    if n.kind!=OUTPUT{return Err("Direct MoGraph uses its actual composition Viewer; graph effects/secondary layers require original composition authoring".into());}
    if n.instance!=wf::Instance::default(){return Err("Use native controller transforms, not a separate graph output instance".into());}
    let link=one(n)?;let object=find(&effective,&link.node)?;checked_edge(n,object,&link.port)?;
    if !object.object_mesh_instances&&!crate::mograph_instance_2d::is_node(object){return Err("Expected native 3D or direct 2D MoGraph controller".into());}
    let comp=object.item.as_ref().ok_or("MoGraph composition missing")?.clone();
    let owner=object.object_layer.as_ref().ok_or("MoGraph controller missing")?;
    if object.object_mesh_instances{
        if !crate::mograph_geometry::eligible(doc,&comp,owner){return Err("Native 3D MoGraph controller no longer supports Geometry input".into());}
    }else{
        let c=doc.compositions.iter().find(|c|c.id==comp).ok_or("Native 2D controller composition missing")?;
        let (_,actual)=controller(doc,c,owner)?;
        if !crate::mograph_instance_2d::is_node(object)||actual.scene_3d||!object.object_instances{return Err("Expected actual direct 2D native controller".into())}
    }
    let mut next=doc.clone();let mut book=wf::read(doc)?;
    if let Some(i)=book.workflows.iter().position(|v|v.id==w.id){book.workflows[i]=w.clone();}else{book.workflows.push(w.clone());}
    wf::store(&mut next,&book)?;next.active_composition=Some(comp.clone());next.validate().map_err(|e|e.to_string())?;
    Ok(Some((next,comp)))
}
