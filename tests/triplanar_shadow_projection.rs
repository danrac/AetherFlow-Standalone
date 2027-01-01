use aetherflow_headless as af;
use af::{document::{Document,Time},editor,lighting,mesh_texture,primitives,scene_lights,text3d::materials,workflows as wf};
fn fixture()->(Document,String,String,String,String){
 let mut d=editor::blank();
 let mut source=d.composition().clone();source.id="material-shader-source".into();source.name="Shared opaque shader source".into();source.width=32;source.height=32;
 let l=&mut source.layers[0];l.id="material-shader-solid".into();l.position=[0.,0.];l.size=[32.,32.];l.color_linear=[0.85,0.55,0.32,1.];l.tracks.clear();source.layer_order=vec![l.id.clone()];
 // Full frame solid with optional alpha edit below, not a generated image.
 {let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();}
 d.compositions.push(source);editor::feature(&mut d,"composition-instances.v1");
 let(mut d,receiver)=primitives::add(&d,"cube").unwrap();let t=d.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap().object_transform.as_mut().unwrap();t.position=[160.,120.,-100.];t.scale=[2.4,1.8,0.02];
 let(mut d,caster)=primitives::add(&d,"cube").unwrap();let t=d.composition_mut().layers.iter_mut().find(|l|l.id==caster).unwrap().object_transform.as_mut().unwrap();t.position=[160.,110.,0.];t.scale=[0.45;3];
 let(mut d,light)=scene_lights::create(&d,scene_lights::Kind::Point).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().position=[240.,50.,170.];let s=l.light.as_mut().unwrap();s.distance=500.;s.intensity=4.;s.shadows=true;
 let mut w=wf::new_workflow("shared-shadow-material","Shared UV/Triplanar material");w.width=32;w.height=32;
 let mut n=wf::new_node(&w,"composition");wf::bind(&d,&mut n,"material-shader-source").unwrap();let base=n.id.clone();w.nodes.push(n);
 let mut n=wf::new_node(&w,"material");n.material.as_mut().unwrap().smooth=false;n.material.as_mut().unwrap().color=[1.;3];n.inputs[0]=Some(wf::Link{node:base,port:"Layer".into()});let mat=n.id.clone();w.nodes.push(n);
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();
 d=materials::set(&d,"same-map",Some(materials::Material{name:"Same shared graph material".into(),surface:lighting::Surface::default(),graph:Some(materials::GraphSource{workflow:"shared-shadow-material".into(),node:mat.clone()})})).unwrap();
 d=materials::assign(&d,&[receiver.clone(),caster.clone()],None,"same-map").unwrap();d.validate().unwrap();(d,receiver,caster,light,mat)
}
fn projection(d:&Document,mat:&str,triplanar:bool)->Document{let mut d=d.clone();let mut b=wf::read(&d).unwrap();b.workflows[0].nodes.iter_mut().find(|n|n.id==mat).unwrap().material.as_mut().unwrap().mapping.projection=if triplanar{mesh_texture::Projection::Triplanar}else{mesh_texture::Projection::Uv};wf::store(&mut d,&b).unwrap();d.validate().unwrap();d}
fn without_shadow(d:&Document,light:&str)->Document{let mut d=d.clone();d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap().light.as_mut().unwrap().shadows=false;d}
fn count(a:&[[f32;4]],b:&[[f32;4]])->usize{a.iter().zip(b).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.002)).count()}
fn cpu(d:&Document)->Vec<[f32;4]>{let c=d.composition();let mut pixels=vec![[0.;4];(c.width*c.height)as usize];let layers=c.layers.iter().collect::<Vec<_>>();af::scene3d::composite_cpu(d,&layers,Time::new(0,1).unwrap(),&mut pixels,0).unwrap();pixels}
fn check(draw:impl Fn(&Document)->Vec<[f32;4]>){
 let(d,r,c,light,mat)=fixture();let tr=projection(&d,&mat,true);
 let uv=lighting::surface(&d,&c).unwrap();assert!(!uv.mapping.triplanar());assert_eq!(uv,lighting::surface(&d,&r).unwrap());assert!(uv.maps.workflow.contains_key("Image"));
 let a=draw(&d);let b=draw(&without_shadow(&d,&light));let x=draw(&tr);let y=draw(&without_shadow(&tr,&light));
 let uv_shadows=count(&a,&b);let tri_shadows=count(&x,&y);println!("Shared same Material actual receiving shadow pixels: UV {uv_shadows}, Triplanar {tri_shadows}");
 assert!(tri_shadows>20,"actual existing native Triplanar control must cast");
 assert!(a.iter().any(|p|p[3]>0.99&&p[0]>0.01),"UV graph material is actually visible");
 if std::env::var_os("AF_EXPECT_LEGACY_UV_SHADOW").is_some(){assert_eq!(uv_shadows,0,"frozen Review63 reproduction");}
 else{assert!(uv_shadows>20);assert_eq!(uv_shadows,tri_shadows);}
 // Transparent graph base must remain excluded for the UV opaque caster tier.
 let mut transparent=d.clone();transparent.compositions.iter_mut().find(|c|c.id=="material-shader-source").unwrap().layers[0].color_linear[3]=0.5;
 let a=draw(&transparent);let b=draw(&without_shadow(&transparent,&light));assert_eq!(count(&a,&b),0,"partially transparent graph cannot become an opaque caster");
}
#[test]fn actual_cpu_same_graph_material_shadows(){check(cpu)}
#[test]#[ignore="Native Metal lease required"]fn actual_metal_same_graph_material_shadows(){check(|d|af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap().pixels)}
