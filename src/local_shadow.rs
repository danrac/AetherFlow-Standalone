//! Experimental native resident opaque Boolean shadow ABI. Indexed caster
//! geometry and TLAS are shared/reused only after exact f32 world replay.
//! No AO/nearest/secondary-ray substitution. Default off.
use super::{Aabb,Tree};
use crate::scene_lights::{Occluder,LEGACY_OPAQUE_SHADOW_TRIANGLES};
use std::{cell::RefCell,sync::Arc};

pub(crate) const FLAG:u32=16384;
const MAX_SOURCES:usize=32;
const MAX_VERTICES:usize=1_000_000;
const MAX_COORD:f32=16_777_216.;
#[derive(Clone)]
struct Source{vertices:Vec<[f32;3]>,faces:Vec<[usize;3]>,tree:Tree}
struct Instance{identity:String,source:Arc<Source>,offset:[f32;3],first:usize,bounds:Aabb}
#[derive(Default)]
struct Cache{epoch:u64,sources:Vec<Arc<Source>>,tlas:Option<(Vec<String>,Tree)>}
#[derive(Default)]
struct Collector{target:usize,instances:Vec<Instance>,omitted:usize}
#[derive(Debug)]
pub(crate) struct Packet { pub(crate) words:Vec<u32>,pub(crate) faces:usize }
thread_local!{
    static CACHE:RefCell<Cache>=RefCell::new(Cache::default());
    static COLLECT:RefCell<Option<Collector>>=const{RefCell::new(None)};
}
pub(crate) fn active()->bool{COLLECT.with(|c|c.borrow().is_some())}
pub(crate) fn count(casters:&Vec<Occluder>)->usize{
    let target=casters as *const Vec<Occluder> as usize;
    COLLECT.with(|c|c.borrow().as_ref().filter(|v|v.target==target).map_or(0,|v|v.omitted))
}
fn finite(v:f32)->bool{v.is_finite()&&v.abs()<=MAX_COORD&&(v==0.||v.is_normal())}
fn world_points(world:&[[f64;3]])->Option<Vec<[f32;3]>>{
    if world.is_empty()||world.len()>MAX_VERTICES{return None;}
    let mut out=Vec::with_capacity(world.len());
    for v in world{let v=v.map(|x|x as f32);if v.iter().any(|x|!finite(*x)){return None;}out.push(v);}
    Some(out)
}
fn exact_replay(source:&Source,world:&[[f32;3]],offset:[f32;3],faces:&[[usize;3]])->bool{
    source.faces==faces&&source.vertices.len()==world.len()&&source.vertices.iter().zip(world).all(|(a,b)|(0..3).all(|i|{let v=a[i]+offset[i];finite(v)&&v.to_bits()==b[i].to_bits()}))
}
fn bounds(world:&[[f32;3]])->Aabb{world.iter().fold(Aabb::empty(),|b,v|b.point(v.map(f64::from)))}
fn source(world:&[[f32;3]],faces:&[[usize;3]],offset:[f32;3])->Option<Source>{
    if faces.is_empty()||faces.iter().flatten().any(|i|*i>=world.len()){return None;}
    let vertices=world.iter().map(|v|std::array::from_fn(|i|v[i]-offset[i])).collect::<Vec<_>>();
    if vertices.iter().flatten().any(|v|!finite(*v)){return None;}
    let bounds=faces.iter().map(|f|f.iter().fold(Aabb::empty(),|b,i|b.point(vertices[*i].map(f64::from)))).collect::<Vec<_>>();
    let r=Source{vertices,faces:faces.to_vec(),tree:Tree::build(&bounds,8)};
    exact_replay(&r,world,offset,faces).then_some(r)
}
fn acquire(world:&[[f32;3]],faces:&[[usize;3]])->Option<(Arc<Source>,[f32;3])>{
    CACHE.with(|cell|{let mut cache=cell.borrow_mut();let epoch=crate::gpu_scene::local_shadow_epoch();if cache.epoch!=epoch{*cache=Cache{epoch,..Default::default()};}
        // Existing representative's first vertex anchors translation. Exact
        // binary32 replay of every vertex is mandatory; never approximate.
        for s in &cache.sources{
            if s.faces.len()!=faces.len()||s.vertices.len()!=world.len(){continue;}
            let offset=std::array::from_fn(|i|world[0][i]-s.vertices[0][i]);
            if offset.iter().all(|v|finite(*v))&&exact_replay(s,world,offset,faces){
                crate::profile_capture::count("3D local opaque BLAS cache hit",1);return Some((s.clone(),offset));
            }
        }
        // A rounded anchor maximizes exact replay for integer translated
        // geometry. Zero anchor is always exact for normal values, but
        // another transform is only admitted if its replay also matches.
        let near=world[0].map(f32::round);
        let (source,offset)=source(world,faces,near).map(|s|(s,near)).or_else(||source(world,faces,[0.;3]).map(|s|(s,[0.;3])))?;
        let source=Arc::new(source);cache.sources.push(source.clone());
        while cache.sources.len()>MAX_SOURCES || cache.sources.iter().map(|s|s.vertices.len()*12+s.faces.len()*24+s.tree.bytes()).sum::<usize>()>64*1024*1024{cache.sources.remove(0);}
        crate::profile_capture::count("3D local opaque BLAS rebuild",1);Some((source,offset))
    })
}
/// Called only after the existing native caster eligibility/limit tests.
/// On false the caller emits the original world triangle stream.
pub(crate) fn admit(identity:&str,world:&[[f64;3]],faces:&[[usize;3]],casters:&Vec<Occluder>)->bool{
    let target=casters as *const Vec<Occluder> as usize;
    if !COLLECT.with(|c|c.borrow().as_ref().is_some_and(|v|v.target==target))||faces.len()<12||faces.len()+count(casters)+casters.len()>LEGACY_OPAQUE_SHADOW_TRIANGLES{return false;}
    let fallback_count=casters.len();
    let Some(world)=world_points(world) else{return false;};
    // Keep single small meshes on the legacy stream. A useful indexed
    // packet requires vertices substantially fewer than repeated corners.
    if world.len()>faces.len()*2{return false;}
    let Some((source,offset))=acquire(&world,faces) else{return false;};
    COLLECT.with(|c|{
        let mut c=c.borrow_mut();let c=c.as_mut().unwrap();
        let first=c.omitted+fallback_count;
        c.instances.push(Instance{identity:identity.into(),source,offset,first,bounds:bounds(&world)});
        c.omitted+=faces.len();
    });true
}
/// Capture only the exact legacy shadow collection invocation. No nested
/// scope or ambient global state can alter other renderer invocations.
pub(crate) fn capture<T>(target:usize,f:impl FnOnce()->T)->(T,Option<Packet>){
    struct Guard;impl Drop for Guard{fn drop(&mut self){COLLECT.with(|c|*c.borrow_mut()=None);}}
    assert!(!active());COLLECT.with(|c|*c.borrow_mut()=Some(Collector{target,..Default::default()}));let _guard=Guard;
    let result=f();let c=COLLECT.with(|slot|slot.borrow_mut().take().unwrap());
    (result,c.finish())
}
fn put_node(w:&mut Vec<u32>,tree:&Tree,i:usize){
    let n=&tree.nodes[i];
    let at=w.len();
    w.extend(n.bounds.lo.map(|v|(v as f32).to_bits()));w.push(0);
    w.extend(n.bounds.hi.map(|v|(v as f32).to_bits()));w.push(n.range.start as u32);
    w.extend([if n.children.is_none(){n.range.len() as u32}else{0},0,0,0]);
    // Native Tree stores preorder children; first ancestor after this
    // subtree is found by climbing until arriving from a left child.
    let mut child=i;let mut parent=n.parent;let mut escape=tree.nodes.len();
    while let Some(p)=parent{if tree.nodes[p].children.unwrap().0==child{escape=tree.nodes[p].children.unwrap().1;break;}child=p;parent=tree.nodes[p].parent;}
    w[at+3]=escape as u32;
}
impl Collector{
    fn finish(self)->Option<Packet>{
        if self.instances.is_empty(){return None;}
        let keys=self.instances.iter().map(|i|i.identity.clone()).collect::<Vec<_>>();
        let bounds=self.instances.iter().map(|i|i.bounds).collect::<Vec<_>>();
        let tree=CACHE.with(|slot|{let mut c=slot.borrow_mut();let tree=if let Some((_,old))=c.tlas.as_ref().filter(|(k,_)|k==&keys){
            if let Some((t,n))=old.refit(&bounds){crate::profile_capture::count(if n==0{"3D local opaque TLAS cache hit"}else{"3D local opaque TLAS refit nodes"},n.max(1)as u64);t}else{crate::profile_capture::count("3D local opaque TLAS rebuild",1);Tree::build(&bounds,1)}
        }else{crate::profile_capture::count("3D local opaque TLAS rebuild",1);Tree::build(&bounds,1)};c.tlas=Some((keys,tree.clone()));tree});
        let mut sources:Vec<&Arc<Source>>=Vec::new();
        for i in &self.instances{if !sources.iter().any(|s|Arc::ptr_eq(s,&i.source)){sources.push(&i.source);}}
        // All offsets are relative to extension start. Header words:
        // length, TLAS node count, instance table, source table.
        let mut w=vec![0,tree.nodes.len() as u32,0,0];
        for i in 0..tree.nodes.len(){put_node(&mut w,&tree,i);}
        w[2]=w.len() as u32;
        // Instance table is ordered by TLAS leaf order, not document
        // order. Stable original face ordinal is retained in descriptor;
        // Boolean only means execution order cannot change any result.
        for &i in &tree.order{let i=&self.instances[i];
            w.extend([sources.iter().position(|s|Arc::ptr_eq(s,&i.source)).unwrap() as u32,i.first as u32,i.source.faces.len() as u32,0]);
            w.extend(i.offset.map(f32::to_bits));w.push(0);
        }
        let table=w.len();w[3]=table as u32;w.resize(table+sources.len()*4,0);
        for (i,s) in sources.iter().enumerate(){
            let at=table+i*4;w[at]=w.len()as u32;
            for v in &s.vertices{w.extend(v.map(f32::to_bits));w.push(0);}
            w[at+1]=w.len()as u32;
            for &f in &s.tree.order{w.extend(s.faces[f].map(|i|i as u32));w.push(f as u32);}
            w[at+2]=w.len()as u32;w[at+3]=s.tree.nodes.len()as u32;
            for j in 0..s.tree.nodes.len(){put_node(&mut w,&s.tree,j);}
        }
        w[0]=w.len() as u32;
        crate::profile_capture::count("3D local opaque faces omitted from world packet",self.omitted as u64);
        crate::profile_capture::count("3D local opaque indexed GPU ABI bytes",(w.len()*4) as u64);
        Some(Packet{words:w,faces:self.omitted})
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{document::{Document,Time,ProjectItem},editor,primitives,lighting,scene3d,mograph3d,session::Command};
    fn t()->Time{Time::new(0,1).unwrap()}
    fn layer_mut<'a>(d:&'a mut Document,id:&str)->&'a mut crate::document::Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
    fn layers(d:&Document)->Vec<&crate::document::Layer>{d.composition().layer_order.iter().filter_map(|id|d.composition().layers.iter().find(|l|&l.id==id&&l.scene_3d)).collect()}
    fn fixture()->(Document,String,String,String){
        let mut seed=editor::blank();seed.composition_mut().width=256;seed.composition_mut().height=144;
        seed.assets.push(ProjectItem{path:None,id:"opaque-floor-proof".into(),name:"Opaque receiving plane".into(),kind:"solid".into(),size:[256.,144.],color_linear:[0.5,0.5,0.5,1.],path_geometry:None,primitive:None,shape:None,duration:None});
        editor::feature(&mut seed,"project-items.v1");
        let (plane,Command::ReplaceDocument{document})=editor::instance(&seed,"opaque-floor-proof").unwrap() else{panic!()};
        let mut seed=scene3d::toggle(&document,&[plane.clone()],true).unwrap();
        let p=layer_mut(&mut seed,&plane);p.object_transform.as_mut().unwrap().position[2]=-40.;
        lighting::set(&mut seed,&plane,lighting::Surface{color:[0.65,0.65,0.65],roughness:0.8,..Default::default()},Default::default()).unwrap();
        let (mut d,source)=primitives::add(&seed,"cube").unwrap();
        let object=layer_mut(&mut d,&source).object_transform.as_mut().unwrap();object.position=[35.,72.,15.];object.scale=[0.125;3];object.rotation=[0.;3];
        lighting::set(&mut d,&source,lighting::Surface{color:[0.7,0.32,0.17],roughness:0.4,..Default::default()},Default::default()).unwrap();
        let (mut d,owner)=mograph3d::create(&d,&source).unwrap();
        let m=&mut layer_mut(&mut d,&owner).modifiers[1];m.copies=32;m.values.insert("x".into(),24.);m.values.insert("y".into(),0.);
        let (mut d,light)=crate::scene_lights::create(&d,crate::scene_lights::Kind::Directional).unwrap();
        let l=layer_mut(&mut d,&light);l.light.as_mut().unwrap().shadows=true;l.light.as_mut().unwrap().intensity=1.;l.object_transform.as_mut().unwrap().rotation=[-20.,20.,0.];
        d.validate().unwrap();(d,source,owner,light)
    }
    fn prepass(d:&Document,compact:bool)->(Vec<Occluder>,Option<Packet>){scene3d::diagnostic_local_shadow_prepass(d,&layers(d),t(),compact).unwrap()}
    fn decode(p:&Packet,legacy:&[Occluder],fallback:&[Occluder])->(usize,usize){
        let w=&p.words;assert_eq!(w[0]as usize,w.len());let n=w[1]as usize;let objects=w[2]as usize;let sources=w[3]as usize;
        let mut occupied=vec![false;legacy.len()];let mut distinct=std::collections::BTreeSet::new();let mut instances=0;
        for j in 0..n{let at=4+j*12;if w[at+8]==0{continue;}
            assert_eq!(w[at+8],1);let d=objects+w[at+7]as usize*8;let source=w[d]as usize;distinct.insert(source);instances+=1;
            let first=w[d+1]as usize;let len=w[d+2]as usize;
            let table=sources+source*4;let verts=w[table]as usize;let faces=w[table+1]as usize;let nodes=w[table+2]as usize;let num=w[table+3]as usize;
            let offset=std::array::from_fn::<_,3,_>(|i|f32::from_bits(w[d+4+i]));
            assert!(first+len<=legacy.len()&&num>0);
            for k in 0..len{let f=faces+k*4;let ordinal=first+w[f+3]as usize;assert!(!occupied[ordinal]);occupied[ordinal]=true;
                for corner in 0..3{let p=verts+w[f+corner]as usize*4;for axis in 0..3{
                    let v=f32::from_bits(w[p+axis])+offset[axis];assert_eq!(v.to_bits(),(legacy[ordinal][corner][axis]as f32).to_bits(),"world rewrite must be exact native f32");
                }}
            }
            for k in 0..num{let a=nodes+k*12;assert!(w[a+3]as usize>k&&w[a+3]as usize<=num);assert!(w[a+7]as usize+w[a+8]as usize<=len);}
        }
        assert_eq!(occupied.iter().filter(|v|**v).count(),p.faces);
        let mut other=fallback.iter();
        for (i,used) in occupied.into_iter().enumerate(){if !used{let f=other.next().unwrap();assert_eq!(f,&legacy[i]);}}assert!(other.next().is_none());
        (distinct.len(),instances)
    }
    #[test]
    pub(super) fn actual_native_shadow_prepass_uses_indexed_abi_exact_fallback_and_refit(){
        let (mut d,source,_owner,_light)=fixture();let before=d.clone();
        let cap=crate::profile_capture::begin();let old=std::time::Instant::now();let (legacy,_)=prepass(&d,false);let collect_old=old.elapsed();let bytes=crate::gpu_scene::diagnostic_world_ray_packet_bytes(&legacy,&[],true).0;let elapsed_world=old.elapsed();let _=cap.finish_report();
        let cap=crate::profile_capture::begin();let now=std::time::Instant::now();let (fallback,packet)=prepass(&d,true);let elapsed=now.elapsed();let report=cap.finish_report();let p=packet.as_ref().unwrap();let (unique,instances)=decode(p,&legacy,&fallback);
        eprintln!("native actual caster capture: legacy {} faces ({} bytes) {:?} prepass, {:?} with pack; compact {} faces, fallback {}, {} sources/{} instances, {} byte ABI, {:?}, counters {:?}",legacy.len(),bytes,collect_old,elapsed_world,p.faces,fallback.len(),unique,instances,p.words.len()*4,elapsed,report.counters);
        assert_eq!(d,before);assert!(fallback.len()>0);assert!(instances>=32);assert!(unique<instances);assert!(p.words.len()*4+fallback.len()*48<bytes);
        let cap=crate::profile_capture::begin();let (moved,camera)=scene3d::add_camera(&d).unwrap();let mut moved=moved;layer_mut(&mut moved,&camera).object_transform.as_mut().unwrap().position[0]+=8.;
        let (f,packet)=prepass(&moved,true);let report=cap.finish_report();
        assert_eq!(f,fallback);assert_eq!(packet.as_ref().unwrap().words,p.words);
        assert!(report.counters.iter().any(|c|c.label=="3D local opaque TLAS cache hit"));
        layer_mut(&mut d,&source).object_transform.as_mut().unwrap().position[1]+=8.;
        let (legacy,_)=prepass(&d,false);let (fallback,packet)=prepass(&d,true);decode(packet.as_ref().unwrap(),&legacy,&fallback);
        // Only the exact vec target is eligible: a different collection in
        // a nested source cannot lose its caster geometry.
        let mut a=Vec::new();let b=Vec::new();let target=&a as *const Vec<Occluder> as usize;
        let (_,p)=capture(target,||{let verts=[[0.,0.,0.],[0.,1.,0.],[1.,0.,0.]];let faces=vec![[0,1,2];12];assert!(!admit("unrelated",&verts,&faces,&b));assert!(admit("authorized",&verts,&faces,&a));a.clear();});assert_eq!(p.unwrap().faces,12);
    }
    #[test]
    #[ignore="native GPU: typed direct opaque shadow acceleration parity"]
    fn actual_render_opaque_shadow_parity(){
        let (mut d,_source,_owner,light)=fixture();
        let render=|d:&Document,local:bool|{
            let mut d=d.clone();
            d.composition_mut().render_engine.final_render.local_opaque_shadow_acceleration=local;
            if local{editor::feature(&mut d,"render-engine-properties.v1");editor::feature(&mut d,crate::scene_render_settings::LOCAL_OPAQUE_SHADOW_FEATURE);}
            let scope=crate::profile_capture::begin();let start=std::time::Instant::now();let out=crate::render::at_time_gpu_cancelable(&d,t(),&||false).unwrap().readback_image().unwrap();
            let elapsed=start.elapsed();let report=scope.finish_report();assert!(crate::gpu_scene::take_used());
            eprintln!("local={local} render {:?} counters {:?}",elapsed,report.counters);
            let omitted=report.counters.iter().filter(|c|c.label=="3D local opaque faces omitted from world packet").map(|c|c.sum).sum::<u64>();
            (out,omitted,elapsed)
        };
        let (legacy,none,_)=render(&d,false);assert_eq!(none,0);
        let (local,omitted,_)=render(&d,true);assert!(omitted>0);
        assert_eq!(legacy.pixels,local.pixels,"native raw image parity for exact opaque Booleans");
        editor::feature(&mut d,"soft-shadows.v1");let l=layer_mut(&mut d,&light).light.as_mut().unwrap();l.softness=4.;l.shadow_samples=8;
        let (legacy,_,_)=render(&d,false);let (local,omitted,_)=render(&d,true);assert!(omitted>0);assert_eq!(legacy.pixels,local.pixels,"native soft shadow parity");
        layer_mut(&mut d,&light).light.as_mut().unwrap().shadows=false;
        let (no_shadow,_,_)=render(&d,false);assert!(legacy.pixels.iter().zip(&no_shadow.pixels).any(|(a,b)|a!=b),"fixture must exercise visible shadow");
    }
}
