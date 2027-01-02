use aetherflow_headless as af;
use af::{document::{Document,Time},editor,scene3d,session::{Session,Command},session::scoped::CompositionPatch};
fn fixture(explicit:bool)->Document{
    let mut d=editor::blank();
    {let c=d.composition_mut();c.width=1920;c.height=1080;c.layers.clear();c.layer_order.clear();}
    let (mut d,id)=af::primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    let pose=l.object_transform.as_mut().unwrap();pose.position=[1170.,405.,200.];pose.rotation=[14.,26.,0.];pose.scale=[0.7;3];
    if explicit {
        let(mut v,id)=scene3d::create_camera(&d).unwrap();
        let l=v.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        l.camera.as_mut().unwrap().projection_offset=[64.,-37.];
        l.tracks.push(serde_json::from_value(serde_json::json!({"property":"objectPositionX","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":960},{"time":{"num":1,"den":1},"value":1000}]})).unwrap());
        editor::feature(&mut v,"animated-3d.v1");
        editor::feature(&mut v,"separate-dimensions.v1");
        d=v;
    }
    d.validate().unwrap();d
}
fn ui_resize(s:&mut Session,w:u32,h:u32)->af::Result<()>{
    let c=s.document().composition();let command=Command::CompositionSettings{name:c.name.clone(),width:w,height:h,fps:c.fps,duration:c.duration};s.apply(s.revision(),&[command]).map(|_|())
}
fn mcp_resize(s:&mut Session,w:u32,h:u32)->af::Result<()>{
    let command=Command::UpdateComposition{composition:s.document().composition().id.clone(),patch:CompositionPatch{width:Some(w),height:Some(h),..Default::default()}};s.apply(s.revision(),&[command]).map(|_|())
}
fn assert_projection(a:&Document,b:&Document){
    for p in [[1170.,405.,200.],[840.,520.,-80.],[1220.,360.,660.],[960.,540.,0.]] {
        for t in [Time::new(0,1).unwrap(),Time::new(1,2).unwrap()] {
        let x=scene3d::project_point(a,p,t).unwrap().unwrap();let y=scene3d::project_point(b,p,t).unwrap().unwrap();
        for (i,(w,h)) in [(a.composition().width,b.composition().width),(a.composition().height,b.composition().height)].into_iter().enumerate(){
            assert!((x[i]/f64::from(w)-y[i]/f64::from(h)).abs()<1e-12,"{p:?}: {x:?} vs {y:?}");
        }
        }
    }
}
#[test]
fn same_aspect_both_transactions_preserve_explicit_and_implicit_camera_and_history(){
    for explicit in [false,true]{
        let original=fixture(explicit);
        let mut ui=Session::new(original.clone()).unwrap();ui_resize(&mut ui,3840,2160).unwrap();
        let resized=ui.document().clone();
        let mut api=Session::new(original.clone()).unwrap();mcp_resize(&mut api,3840,2160).unwrap();
        assert_eq!(api.document(),&resized);
        assert_projection(&original,&resized);
        assert_eq!(resized.composition().default_camera_reference,Some([1920,1080]));
        for l in &original.composition().layers{
            let n=resized.composition().layers.iter().find(|n|n.id==l.id).unwrap();
            assert_eq!(l.object_transform,n.object_transform);assert_eq!(l.tracks,n.tracks);
            if let Some(old)=&l.camera {let next=n.camera.as_ref().unwrap();assert_eq!(next.zoom,old.zoom*2.);assert_eq!(next.projection_offset,old.projection_offset.map(|x|x*2.));assert_eq!(next.depth_of_field,old.depth_of_field);}
            else{assert_eq!(l,n);}
        }
        let reopened=Document::parse(&resized.serialize().unwrap()).unwrap();assert_eq!(reopened,resized);assert_projection(&original,&reopened);
        ui.undo(ui.revision()).unwrap();assert_eq!(ui.document(),&original);ui.redo(ui.revision()).unwrap();assert_eq!(ui.document(),&resized);
        mcp_resize(&mut ui,1920,1080).unwrap();assert_projection(&original,ui.document());assert_eq!(ui.document().composition().default_camera_reference,None);
    }
}
#[test]
fn aspect_change_and_overflow_keep_legacy_or_refuse_atomically(){
    let mut s=Session::new(fixture(true)).unwrap();let original=s.document().clone();
    mcp_resize(&mut s,1920,1200).unwrap();let c=s.document().composition();assert_eq!(c.default_camera_reference,None);
    assert_eq!(c.layers,original.composition().layers);
    let mut d=fixture(true);d.composition_mut().layers.iter_mut().find(|l|l.camera.is_some()).unwrap().camera.as_mut().unwrap().zoom=90000.;
    let mut s=Session::new(d.clone()).unwrap();assert!(ui_resize(&mut s,3840,2160).is_err());assert_eq!(s.document(),&d);
}
#[test]
#[ignore="exclusive real native Metal UHD and HD silhouette framing"]
fn actual_native_hd_uhd_camera_framing(){
    for explicit in [false,true]{
        let original=fixture(explicit);
        let mut s=Session::new(original.clone()).unwrap();ui_resize(&mut s,3840,2160).unwrap();
        // The render is actual native GPU at each authored raster; compare
        // silhouette extent in normalized frame units, not impossible AA bytes.
        let draw=|d:&Document|af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
        let bbox=|im:&af::render::Image|{let mut lo=[im.width,im.height];let mut hi=[0,0];let mut count=0;
            for y in 0..im.height {for x in 0..im.width {if im.pixels[(y*im.width+x)as usize][3]>0.5{count+=1;lo[0]=lo[0].min(x);lo[1]=lo[1].min(y);hi[0]=hi[0].max(x);hi[1]=hi[1].max(y);}}}
            assert!(count>100&&lo[0]>0&&lo[1]>0&&hi[0]+1<im.width&&hi[1]+1<im.height,"{lo:?} {hi:?}");[lo[0] as f64/im.width as f64,lo[1] as f64/im.height as f64,(hi[0]+1)as f64/im.width as f64,(hi[1]+1)as f64/im.height as f64]};
        let a=draw(&original);let b=draw(s.document());assert_eq!([a.width,a.height],[1920,1080]);assert_eq!([b.width,b.height],[3840,2160]);
        let x=bbox(&a);let y=bbox(&b);assert!(x.iter().zip(y).all(|(a,b)|(a-b).abs()<0.002),"explicit={explicit}: {x:?} {y:?}");
    }
}
