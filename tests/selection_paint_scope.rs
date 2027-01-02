use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,scene3d};
use std::sync::Arc;
#[test]
fn scoped_book_reuses_only_exact_borrow_and_recovers_after_nested_scope_edit_unwind(){
    let mut d=af::editor::blank();let mut b=wf::read(&d).unwrap();b.workflows[0].name="Before".into();wf::store(&mut d,&b).unwrap();
    let mut other=d.clone();let mut b2=b.clone();b2.workflows[0].name="Other".into();wf::store(&mut other,&b2).unwrap();
    wf::with_material_book_scope(&d,|owner|{
        let a=wf::shared_book(owner).unwrap();let a2=wf::shared_book(owner).unwrap();assert!(Arc::ptr_eq(&a,&a2));
        assert_eq!(a.workflows[0].name,"Before");
        wf::with_material_book_scope(&other,|inner|{
            let v=wf::shared_book(inner).unwrap();assert_eq!(v.workflows[0].name,"Other");
            assert_eq!(wf::shared_book(owner).unwrap().workflows[0].name,"Before");
        });
        assert!(Arc::ptr_eq(&a,&wf::shared_book(owner).unwrap()));
        let _=std::panic::catch_unwind(||wf::with_material_book_scope(&other,|_|panic!("test unwind")));
        assert!(Arc::ptr_eq(&a,&wf::shared_book(owner).unwrap()));
    });
    // Edit the same variable at the same address after paint; no pointer-based
    // cache may survive the immutable scope or skip existing exact validation.
    b.workflows[0].name="After".into();wf::store(&mut d,&b).unwrap();
    wf::with_material_book_scope(&d,|new_doc|assert_eq!(wf::shared_book(new_doc).unwrap().workflows[0].name,"After"));
    wf::store(&mut d,&b2).unwrap();assert_eq!(wf::shared_book(&d).unwrap().workflows[0].name,"Other");
}

fn old_project(doc: &Document, mut p: [f64; 3], time: Time) -> af::Result<Option<[f64; 2]>> {
    let c = doc.composition();
    let default = c.width.max(c.height) as f64 * 1.5;
    let camera = c
        .layers
        .iter()
        .find(|l| l.camera.is_some() && af::evaluate::layer_active(l, time));
    let object = camera
        .map(|l| af::rigging::evaluated_transform(doc,l,time))
        .transpose()?
        .flatten();
    let position = object.as_ref().map_or(
        {let [w,h]=c.default_camera_reference.map(|v|v.map(f64::from)).unwrap_or([f64::from(c.width),f64::from(c.height)]);[w*0.5,h*0.5,w.max(h)*1.5]},
        |o| o.position,
    );
    let focal = camera
        .and_then(|l| l.camera.as_ref())
        .map_or(default, |c| c.zoom);
    let projection_offset = camera
        .and_then(|l| l.camera.as_ref())
        .map_or([0.; 2], |camera| camera.projection_offset);
    for i in 0..3 {
        p[i] -= position[i];
    }
    if let Some(object) = object {
        for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate().rev() {
            let (s, c) = (-object.rotation[axis]).to_radians().sin_cos();
            let x = p[a] * c - p[b] * s;
            p[b] = p[a] * s + p[b] * c;
            p[a] = x;
        }
    }
    if p[2] > -1. {
        return Ok(None);
    }
    Ok(Some([
        c.width as f64 * 0.5 + projection_offset[0] + p[0] * focal / -p[2],
        c.height as f64 * 0.5 + projection_offset[1] + p[1] * focal / -p[2],
    ]))
}
#[test]
fn batch_projector_matches_exact_prior_implicit_explicit_rotated_lens_offset_and_changed_pose(){
    let d=af::editor::blank();let t=Time::new(0,1).unwrap();
    let (mut active,id)=scene3d::add_camera(&d).unwrap();let l=active.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    l.camera.as_mut().unwrap().projection_offset=[17.25,-9.75];
    l.object_transform.as_mut().unwrap().rotation=[5.,12.,-3.];
    let verify=|doc:&Document,time:Time|{
        let p=scene3d::SelectionProjection::new(doc,time).unwrap();
        for x in [[0.,0.,0.],[900.,540.,-1200.],[2000.,1200.,-8000.],[100.,200.,20000.]]{assert_eq!(p.project(x),old_project(doc,x,time).unwrap());}
    };
    verify(&d,t);verify(&active,t);let old=scene3d::SelectionProjection::new(&active,t).unwrap().project([900.,540.,-1200.]);
    active.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position[0]+=100.;
    verify(&active,t);assert_ne!(scene3d::SelectionProjection::new(&active,t).unwrap().project([900.,540.,-1200.]),old);
}
