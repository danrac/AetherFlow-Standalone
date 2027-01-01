use aetherflow_headless::{document::{Document,Time},editor,gpu_scene,lighting,primitives,precision,render};
use std::{f64::consts::{PI,TAU}};
type V=[f64;3];
type P=[f32;4];
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn mul(a:V,k:f64)->V{a.map(|v|v*k)}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(x,y)|x*y).sum()}
fn unit(a:V)->V{mul(a,1./dot(a,a).sqrt().max(1e-12))}
fn rot(a:V,theta:f64)->V{let(s,c)=theta.to_radians().sin_cos();[a[0]*c+a[2]*s,a[1],a[2]*c-a[0]*s]}
fn f(c:f64,metal:f64,ior:f64,cos:f64)->f64{let f0=(1.-metal)*((ior-1.)/(ior+1.)).powi(2)+c*metal;f0+(1.-f0)*(1.-cos.clamp(0.,1.)).powi(5)}
fn direct(c:f64,metal:f64,rough:f64,ior:f64,n:V,v:V,l:V)->f64{
 let nv=dot(n,v).max(0.);let nl=dot(n,l).max(0.);if nv==0.||nl==0.{return 0.}
 let h=unit(add(v,l));let nh=dot(n,h).max(0.);let a2=rough.max(0.08).powi(4);
 let d=a2/(PI*(1.+nh*nh*(a2-1.)).powi(2));let g=|x:f64|2.*x/(x+(a2+(1.-a2)*x*x).sqrt());
 let fres=f(c,metal,ior,dot(v,h));((1.-fres)*(1.-metal)*c/PI+fres*d*g(nv)*g(nl)/(4.*nv*nl))*nl
}
#[derive(Clone,Copy)]struct Case {label:&'static str, angle:f64, side:f64, receiver_pbr:bool, emitter:bool, rough:f64}
const W:usize=128; const H:usize=96;const FOCAL:f64=192.;const CENTER:V=[64.,48.,0.];
const ROI:usize=6;const RECEIVER:V=[102.4,102.4,1.024];
const PANEL:V=[1.024,102.4,30.];const RC:f64=0.65;const PC:f64=0.68;const METAL:f64=0.68;const IOR:f64=1.5;
const LIGHT:V=[-0.8,0.,0.6];const LIGHT_INT:f64=0.8;
fn cases()->[Case;7]{[
 Case{label:"matte-emitter",angle:0.,side:1.,receiver_pbr:false,emitter:true,rough:1.},
 Case{label:"pbr-emitter-face-on",angle:0.,side:1.,receiver_pbr:true,emitter:true,rough:1.},
 Case{label:"pbr-emitter-grazing-opposite",angle:77.,side:1.,receiver_pbr:true,emitter:true,rough:1.},
 Case{label:"pbr-emitter-grazing-same",angle:77.,side:-1.,receiver_pbr:true,emitter:true,rough:1.},
 Case{label:"glossy-relay-broad",angle:0.,side:1.,receiver_pbr:false,emitter:false,rough:0.5},
 Case{label:"glossy-relay-bevel",angle:0.,side:1.,receiver_pbr:false,emitter:false,rough:0.34},
 Case{label:"glossy-relay-narrow",angle:0.,side:1.,receiver_pbr:false,emitter:false,rough:0.18},
]}
fn box_hit(o:V,d:V,c:V,r:V)->Option<(f64,V)>{
 let mut near=0.;let mut far=1e12f64;let mut norm=[0.;3];
 for k in 0..3{
  if d[k].abs()<1e-12 {if (o[k]-c[k]).abs()>r[k]{return None;}continue;}
  let a=(c[k]-r[k]-o[k])/d[k];let b=(c[k]+r[k]-o[k])/d[k];
  if a.min(b)>near{near=a.min(b);norm=[0.;3];norm[k]=if a<b{-1.}else{1.};}
  far=far.min(a.max(b));
 }
 (near<far&&near>0.01).then_some((near,norm))
}
fn panel_center(c:Case)->V{[30.*c.side,0.,45.]}
fn primary(c:Case,x:usize,y:usize)->Option<(V,V)>{
 let cam=rot([0.,0.,FOCAL],-c.angle);
 let dir=rot(unit([x as f64+0.5-64.,y as f64+0.5-48.,-FOCAL]),-c.angle);
 let (t,n)=box_hit(cam,dir,[0.;3],RECEIVER)?;
 if n[2] < 0.99{return None;}
 if box_hit(cam,dir,panel_center(c),PANEL).is_some_and(|(p,_)|p<t){return None;}
 Some((add(cam,mul(dir,t)),mul(dir,-1.)))
}
// Independent quadrature over cosine-distributed solid angle, not the GPU's
// spiral stream. Slab boxes, local scene coordinates and analytic GGX form.
fn reference(c:Case)->(usize,f64,f64,f64){
 let mut count=0;let(mut old,mut corrected,mut max):(f64,f64,f64)=(0.,0.,0.);
 const NU:usize=128;const NP:usize=256;const NS:f64=(NU*NP)as f64;
 let normal=[0.,0.,1.];
 for y in H/2-ROI..H/2+ROI {for x in W/2-ROI..W/2+ROI {
  let Some((p,v))=primary(c,x,y) else{continue;};count+=1;
  let mut mean=0.;let mut expected=0.;
  for u_i in 0..NU{let u=(u_i as f64+0.5)/NU as f64;
    for p_i in 0..NP {let phi=TAU*(p_i as f64+0.5*(1.+(u_i%2)as f64))/NP as f64;
      let d=[u.sqrt()*phi.cos(),u.sqrt()*phi.sin(),(1.-u).sqrt()];
      let Some((_,n))=box_hit(add(p,mul(normal,0.01)),d,panel_center(c),PANEL) else{continue;};
      let rad=if c.emitter{1.}else{LIGHT_INT*direct(PC,METAL,c.rough,IOR,n,mul(d,-1.),LIGHT)};
      let legacy=if c.receiver_pbr{RC*(1.-f(RC,0.,IOR,dot(normal,v)))}else{RC};
      let physical=if c.receiver_pbr{RC*(1.-f(RC,0.,IOR,dot(v,unit(add(v,d)))))}else{RC};
      mean+=rad*legacy/NS;
      expected+=rad*physical/NS;
      max=max.max(rad*physical);
    }
  }
  old+=mean;corrected+=expected;
 }}
 (count,old/count as f64,corrected/count as f64,max)
}
fn box_add(doc:&mut Document,center:V,extent:V,angle:f64,s:lighting::Surface,l:lighting::Light){
 let(mut d,id)=primitives::add(doc,"cube").unwrap();
 let layer=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
 let k=layer.size[0].min(layer.size[1])*0.32;
 let t=layer.object_transform.as_mut().unwrap();
 t.position=add(CENTER,rot(center,angle));t.rotation=[0.,angle,0.];t.scale=extent.map(|v|v/k);
 lighting::set(&mut d,&id,s,l).unwrap();*doc=d;
}
fn fixture(c:Case)->Document {
 let mut d=editor::blank();let q=d.composition_mut();q.layers.clear();q.layer_order.clear();q.width=W as u32;q.height=H as u32;q.scene_samples=1;
 let l=lighting::Light{ambient:0.,intensity:if c.emitter{0.}else{LIGHT_INT},direction:rot(LIGHT,c.angle),color:[1.;3],fill:None,..Default::default()};
 box_add(&mut d,[0.;3],RECEIVER,c.angle,lighting::Surface{model:if c.receiver_pbr{lighting::Model::MetallicRoughness}else{lighting::Model::Conventional},color:[RC;3],ior:IOR,roughness:1.,specular:0.,..Default::default()},l.clone());
 box_add(&mut d,panel_center(c),PANEL,c.angle,lighting::Surface{model:if c.emitter{lighting::Model::Conventional}else{lighting::Model::MetallicRoughness},color:if c.emitter{[1.;3]}else{[PC;3]},emission:if c.emitter{1.}else{0.},metallic:if c.emitter{0.}else{METAL},ior:IOR,roughness:c.rough,specular:0.,..Default::default()},l);
 editor::feature(&mut d,"render-engine-properties.v1");precision::set(&mut d,32).unwrap();
 let s=&mut d.composition_mut().render_engine.final_render;
 s.environment_diffuse=false;s.environment_reflections=false;s.geometry_ao=false;s.scene_reflections=false;s.scene_refraction=false;s.direct_shadows=false;s.diffuse_bounce_depth=1;
 d.validate().unwrap();d
}
fn draw_capture(d:&Document,label:Option<&str>)->Vec<P> {
    d.validate().unwrap();
    gpu_scene::take_used();
    let f=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap();
    let image=f.readback_image().unwrap();
    assert!(gpu_scene::take_used());
    assert!(image.pixels.iter().flatten().all(|v|v.is_finite()));
    if let (Some(label),Some(dir))=(label,std::env::var_os("AF_DIRECTIONAL_GUARD_PROOFS")){
        let dir=std::path::PathBuf::from(dir);
        std::fs::write(dir.join(format!("{label}.png")),render::png_bytes(&image).unwrap()).unwrap();
        let packed:Vec<u8>=image.pixels.iter().flat_map(|p|p.iter().flat_map(|v|v.to_le_bytes())).collect();
        std::fs::write(dir.join(format!("{label}.raw")),packed).unwrap();
        let project=dir.join(format!("{label}.afp"));
        aetherflow_headless::storage::SaveTarget::new(project).unwrap().save(d,aetherflow_headless::storage::Fault::None).unwrap();
    }
    image.pixels
}
fn draw(d:&Document)->Vec<P>{draw_capture(d,None)}
fn enable(d:&mut Document){
    d.composition_mut().render_engine.final_render.directional_diffuse_transport=true;
    editor::feature(d,"directional-diffuse-transport.v1");
}
fn mean(c:Case,b:&[P],a:&[P])->f64{
    let mut d=Vec::new();
    for y in H/2-ROI..H/2+ROI{for x in W/2-ROI..W/2+ROI{
        if primary(c,x,y).is_some(){d.push((a[y*W+x][0]-b[y*W+x][0])as f64);}
    }}
    d.iter().sum::<f64>()/d.len()as f64
}
#[test]
fn directional_contract_requires_feature_and_is_independent_of_gi_and_preview(){
    let mut d=fixture(cases()[0]);
    let old=d.serialize().unwrap();
    assert!(!String::from_utf8_lossy(&old).contains("directionalDiffuseTransport"));
    d.composition_mut().render_engine.final_render.directional_diffuse_transport=true;
    assert!(d.validate().is_err());
    enable(&mut d);
    assert!(!d.composition().render_engine.preview.directional_diffuse_transport);
    d.validate().unwrap();
    let reopened=aetherflow_headless::storage::parse_project(&d.serialize().unwrap()).unwrap();
    assert_eq!(reopened,d);
}
#[test]
#[ignore="native GPU analytic energy comparison, no image filtering"]
fn corrected_grazing_diffuse_energy_and_exact_matte_and_direct_only(){
    for c in cases().into_iter().take(4) {
        let mut d=fixture(c);
        let (_,legacy,physical,_)=reference(c);
        let off=draw(&d);
        enable(&mut d);
        assert_eq!(off,draw(&d),"directional setting must do nothing while GI is disabled");
        d.composition_mut().render_engine.final_render.diffuse_bounce=true;
        d.composition_mut().render_engine.final_render.transport_samples=16;
        let fixed=draw(&d);
        let measured=mean(c,&off,&fixed);
        eprintln!("{} target {physical:.8}, measured {measured:.8}, old {legacy:.8}",c.label);
        assert!((measured/physical-1.).abs()<0.07);
        let mut old=d.clone();old.composition_mut().render_engine.final_render.directional_diffuse_transport=false;
        let old_pixels=draw(&old);
        if !c.receiver_pbr{assert_eq!(old_pixels,fixed,"matte first-bounce must remain raw-exact");}
        if c.angle>70. {let old_mean=mean(c,&off,&old_pixels);assert!((old_mean/physical-1.).abs()>0.2);}
    }
}
#[test]
#[ignore="native GPU variance/energy test: physically narrow glossy relay is not a firefly clamp"]
fn directional_does_not_clip_genuine_glossy_secondary_paths(){
 for c in cases().into_iter().skip(4) {
    let mut d=fixture(c);let off=draw(&d);d.composition_mut().render_engine.final_render.diffuse_bounce=true;d.composition_mut().render_engine.final_render.transport_samples=16;
    let a=draw(&d);enable(&mut d);let b=draw(&d);
    // The visible PBR relay also has its own GI corrected. Compare only
    // the known conventional receiving pixels and don't conflate its
    // legitimate changed shading with clipped secondary radiance.
    for y in H/2-ROI..H/2+ROI{for x in W/2-ROI..W/2+ROI{if primary(c,x,y).is_some(){assert_eq!(a[y*W+x],b[y*W+x],"secondary relay receiver pixel {x},{y}");}}}
    let measured=mean(c,&off,&b);let (_,_,reference,max)=reference(c);
    eprintln!("{} native {measured:.8}, reference {reference:.8}, true peak {max:.8}",c.label);
    assert!(measured>0.);
 }
}

#[test]
#[ignore="native mapped nearly tangent normal must not trace through a thin opaque relay"]
fn directional_deeper_geometric_guard_on_actual_normal_mapped_relay(){
    let root=std::env::var_os("AF_DIRECTIONAL_GUARD_PROOFS").map(std::path::PathBuf::from).unwrap_or_else(||std::env::temp_dir().join(format!("af-directional-guard-{}",std::process::id())));
    std::fs::create_dir_all(&root).unwrap();
    let map=root.join("tangent.png");
    image::RgbImage::from_pixel(16,16,image::Rgb([255,128,128])).save(&map).unwrap();
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=W as u32;c.height=H as u32;
    let dark=lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()};
    box_add(&mut d,[0.;3],RECEIVER,0.,lighting::Surface{color:[0.75;3],specular:0.,..Default::default()},dark.clone());
    // A very thin completely opaque partition with a nearly tangent normal
    // texture. All primary receiver-to-emitter paths intersect the front
    // of the partition. The guard must reject deeper rays into that face.
    box_add(&mut d,[30.,0.,45.],[0.001,120.,100.],0.,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.75;3],roughness:1.,specular:0.,..Default::default()},dark.clone());
    let relay=d.composition().layers.last().unwrap().id.clone();
    box_add(&mut d,[45.,0.,40.],[0.2,30.,20.],0.,lighting::Surface{color:[1.;3],emission:4.,specular:0.,..Default::default()},dark.clone());
    d.assets.push(aetherflow_headless::media::import(&map,&root.join("Media"),"tangent".into()).unwrap());
    editor::feature(&mut d,"media-sources.v1");
    let mut s=lighting::surface(&d,&relay).unwrap();s.maps.normal=Some("tangent".into());lighting::set(&mut d,&relay,s,dark).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");editor::feature(&mut d,"mapped-secondary-materials.v1");precision::set(&mut d,32).unwrap();
    let gi=&mut d.composition_mut().render_engine.final_render;gi.mapped_secondary=true;gi.diffuse_bounce=true;gi.transport_samples=16;gi.environment_diffuse=false;gi.environment_reflections=false;gi.direct_shadows=false;gi.scene_reflections=false;
    let roi=|a:&[P]|{let mut x=Vec::new();for y in H/2-ROI..H/2+ROI{for i in W/2-ROI..W/2+ROI{x.push(a[y*W+i][0]as f64);}}x.iter().sum::<f64>()/x.len()as f64};
    let one=draw_capture(&d,Some("normal-guard-one-bounce"));assert_eq!(roi(&one),0.,"opaque relay blocks all direct GI rays");
    d.composition_mut().render_engine.final_render.diffuse_bounce_depth=2;
    let legacy=draw_capture(&d,Some("normal-guard-legacy-two-bounce"));enable(&mut d);let corrected=draw_capture(&d,Some("normal-guard-corrected-two-bounce"));
    eprintln!("thin opaque normal-mapped partition: legacy 2-bounce {}, guarded 2-bounce {}",roi(&legacy),roi(&corrected));
    assert_eq!(roi(&corrected),0.);
    assert!(roi(&legacy)>0.00001,"fixture must expose a true deeper mapped-normal leak");
}

fn denoise_enable(d:&mut Document){
    editor::feature(d,"diffuse-gi-denoise.v1");
    d.composition_mut().render_engine.final_render.diffuse_gi_denoise=true;
}
#[test]
fn gi_denoise_contract_opt_in_refuses_two_active_denoisers(){
    let mut d=fixture(cases()[0]);
    assert!(!String::from_utf8_lossy(&d.serialize().unwrap()).contains("diffuseGiDenoise"));
    d.composition_mut().render_engine.final_render.diffuse_gi_denoise=true;
    assert!(d.validate().is_err());denoise_enable(&mut d);d.validate().unwrap();
    assert!(!d.composition().render_engine.preview.diffuse_gi_denoise);
    assert_eq!(aetherflow_headless::storage::parse_project(&d.serialize().unwrap()).unwrap(),d);
    let q=&mut d.composition_mut().render_engine.final_render;
    q.diffuse_bounce=true;q.reflection_denoise=true;q.scene_reflections=true;
    assert!(d.validate().is_err(),"do not silently replace the existing reflection denoiser");
    d.composition_mut().render_engine.final_render.scene_reflections=false;
    d.validate().unwrap();
}
fn moments(c:Case,b:&[P],a:&[P])->(f64,f64,f64){
    let mut values=Vec::new();for y in H/2-ROI..H/2+ROI{for x in W/2-ROI..W/2+ROI{
        if primary(c,x,y).is_some(){values.push((a[y*W+x][0]-b[y*W+x][0])as f64);}
    }}
    let m=values.iter().sum::<f64>()/values.len()as f64;
    let sd=(values.iter().map(|v|(v-m).powi(2)).sum::<f64>()/values.len()as f64).sqrt();
    (m,sd,values.iter().copied().fold(0.,f64::max))
}
#[test]
#[ignore="native GI-only reconstruction, measured raw HDR energy, alpha, and true glossy variance"]
fn native_gi_filter_preserves_raw_scene_energy_and_suppresses_variance(){
    for c in [cases()[0],cases()[3],cases()[6]] {
        let mut d=fixture(c);enable(&mut d);let off=draw(&d);denoise_enable(&mut d);
        assert_eq!(off,draw(&d),"GI denoise must be a no-op when GI is disabled");
        {let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=true;q.transport_samples=16;q.diffuse_gi_denoise=false;}
        let raw=draw_capture(&d,Some(&format!("{}-raw-16",c.label)));
        denoise_enable(&mut d);let filtered=draw_capture(&d,Some(&format!("{}-filtered-16",c.label)));
        assert!(raw.iter().zip(&filtered).all(|(x,y)|x[3]==y[3]));
        // Native image is explicit 32-bpc HDR, so no gamma, quantization or
        // clipped highlight code is part of the energy measurement.
        for channel in 0..3{
            let raw_sum=raw.iter().zip(&off).map(|(a,b)|(a[channel]-b[channel])as f64).sum::<f64>();
            let filtered_sum=filtered.iter().zip(&off).map(|(a,b)|(a[channel]-b[channel])as f64).sum::<f64>();
            eprintln!("{} channel {channel}: raw GI sum {raw_sum:.9}, filtered sum {filtered_sum:.9}",c.label);
            assert!((raw_sum-filtered_sum).abs()<0.0002+1e-6*raw_sum.abs(),"aggregate energy changed");
        }
        let r=moments(c,&off,&raw);let f=moments(c,&off,&filtered);
        eprintln!("{} ROI raw mean/sd/peak {r:?}, filtered {f:?}",c.label);
        // A 77-degree grazing slab has large reciprocal depth gradients: the
        // deliberately conservative geometric guide limits neighbor exchange.
        // Require variance to fall there, but use the flat receiver as the
        // strong smoothing oracle rather than relax edge/depth safety.
        assert!(f.1<r.1*if c.angle>70.{0.99}else{0.8},"GI-only exchange must materially reduce random variance");
        if c.label=="glossy-relay-narrow"{assert!(f.2<r.2*0.8,"large true specular hits spread energy, no clip");}
        // No energy may be introduced into pixels not occupied by a 3D winner.
        assert!(raw.iter().zip(filtered).all(|(r,f)|r[3]>0.99||*r==f));
    }
}

fn paths(d:&mut Document,n:u32){
    editor::feature(d,"diffuse-path-samples.v1");d.composition_mut().render_engine.final_render.diffuse_path_samples=n;
}
#[test]
fn independent_path_budget_requires_feature_is_separate_and_roundtrips(){
    let mut d=fixture(cases()[0]);
    assert!(!String::from_utf8_lossy(&d.serialize().unwrap()).contains("diffusePathSamples"));
    d.composition_mut().render_engine.final_render.diffuse_path_samples=64;
    assert!(d.validate().is_err());paths(&mut d,64);d.validate().unwrap();
    assert_eq!(d.composition().render_engine.final_render.transport_samples,4);
    assert_eq!(d.composition().render_engine.preview.diffuse_path_samples,0);
    for n in [3,9,129,256,u32::MAX] {let mut bad=d.clone();paths(&mut bad,n);assert!(bad.validate().is_err());}
    assert_eq!(aetherflow_headless::storage::parse_project(&d.serialize().unwrap()).unwrap(),d);
    // Binary radical inverse gives full radial stratification for every
    // power-of-two prefix, under any digital xor scramble. This is an
    // independent integer proof of the production WGSL sampling sequence.
    for scramble in [0x00000000u32,0xaabbccdd,0xdeadbeef] {for n in [1u32,2,4,8,16,32,64,128]{
        let mut bins=vec![false;n as usize];
        for i in 0..n {
            let v=((i.reverse_bits()^scramble)>>9)as f64;
            let u=(v+0.5)/8388608.;
            let b=(u*n as f64).floor()as usize;
            assert!(!bins[b]);bins[b]=true;
        }
        assert!(bins.into_iter().all(|x|x));
    }}
}
#[test]
#[ignore="native actual nested GI convergence, genuine glossy HDR and same direct/alpha"]
fn independent_diffuse_samples_converge_without_changing_other_transport(){
    for c in [cases()[0],cases()[3],cases()[6]]{
        let mut d=fixture(c);enable(&mut d);
        let off=draw(&d);paths(&mut d,128);
        assert_eq!(off,draw(&d),"changing GI samples with GI off must leave direct/alpha exact");
        {let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=true;q.transport_samples=9;q.diffuse_gi_denoise=false;}
        let (_,_,expected,_)=reference(c);
        let mut results=Vec::new();
        for count in [16,32,64,128]{
            paths(&mut d,count);
            let raw=draw_capture(&d,Some(&format!("{}-nested-{count}",c.label)));
            let r=moments(c,&off,&raw);
            assert!(raw.iter().zip(&off).all(|(x,y)|x[3]==y[3]));
            eprintln!("{} nested {count}: mean {:.8}, reference {:.8}, sd {:.8}, peak {:.8}",c.label,r.0,expected,r.1,r.2);
            results.push(r);
            if count>=64{
                let mut filtered_doc=d.clone();denoise_enable(&mut filtered_doc);
                let filtered=draw_capture(&filtered_doc,Some(&format!("{}-nested-{count}-filtered",c.label)));
                assert_eq!(filtered,draw(&filtered_doc),"static identical native frame must repeat raw-exact");
                let f=moments(c,&off,&filtered);
                let whole_raw=raw.iter().zip(&off).map(|(a,b)|(a[0]-b[0])as f64).sum::<f64>();
                let whole_filtered=filtered.iter().zip(&off).map(|(a,b)|(a[0]-b[0])as f64).sum::<f64>();
                assert!((whole_raw-whole_filtered).abs()<0.0002+1e-6*whole_raw.abs());
                eprintln!("{} nested {count} filtered: mean {:.8}, sd {:.8}, peak {:.8}, total GI {:.8}->{:.8}",c.label,f.0,f.1,f.2,whole_raw,whole_filtered);
            }
        }
        assert!(results[3].1<results[0].1*0.60,"higher actual diffuse budget should reduce variance");
        assert!((results[3].0/expected-1.).abs()<0.20,"highest sample budget near independent projected integral");
        assert_eq!(d.composition().render_engine.final_render.transport_samples,9);
    }
}
