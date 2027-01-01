use aetherflow_headless::{
    curve3d::{self, Curve, Knot},
    document::{Document, Time},
    editor,
    geometry::{self, Evaluated, Geometry},
    modeling_nodes::Settings,
    procedural_geometry::Region,
    profile_solid::{self, Axis, Form, Solid},
    render,
    session::{Command, Session},
    shape_contents, storage, workflows as wf,
};
fn t(s: i64) -> Time {
    Time::new(s, 1).unwrap()
}
fn fixture() -> (Document, String, String) {
    let (d, shape, _) =
        shape_contents::create_item_layer_at(&editor::blank(), false, [0., 0.], [40., 20.])
            .unwrap();
    let (mut d, layer) = curve3d::create(&d).unwrap();
    let guide = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == layer)
        .unwrap()
        .source
        .clone()
        .unwrap();
    for l in &mut d.composition_mut().layers {
        l.visible = false;
    }
    let mut end = Knot::new(2, [60., 80., 100.]);
    end.edit(2, 100., t(0), true).unwrap();
    end.edit(2, 200., t(2), true).unwrap();
    curve3d::store(
        &mut d,
        &guide,
        Curve {
            closed: false,
            up: [0., 1., 0.],
            knots: vec![Knot::new(1, [-60., -80., -100.]), end],
        },
    )
    .unwrap();
    d.validate().unwrap();
    (d, shape, guide)
}
fn recipe(shape: &str, guide: &str, form: Form) -> Solid {
    Solid {
        shape: shape.to_owned(),
        guide: matches!(form, Form::Sweep { .. }).then(|| guide.to_owned()),
        form, metric_uvs:false, edge_relief:false,linear_levels:None,fine_relief:false,
    }
}
fn volume(e: &Evaluated) -> f64 {
    let (vertices, faces) = e.mesh.as_ref();
    let mut edges = std::collections::BTreeMap::new();
    let mut volume = 0.;
    for &[a, b, c] in faces {
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let pair = edges.entry((u.min(v), u.max(v))).or_insert([0, 0]);
            pair[usize::from(u < v)] += 1;
        }
        let [[x, y, z], [a, b, c], [u, v, w]] = [a, b, c].map(|i| vertices[i].map(f64::from));
        volume += (x * (b * w - c * v) - y * (a * w - c * u) + z * (a * v - b * u)) / 6.;
    }
    assert!(edges.values().all(|e| *e == [1, 1]));
    assert!(e.uvs.iter().all(Option::is_some));
    assert!(volume > 0.);
    volume
}
#[test]
fn straight_spatial_sweep_holds_indices_during_edit_and_reopen() {
    let (d, shape, guide) = fixture();
    let solid = recipe(
        &shape,
        &guide,
        Form::Sweep {
            segments: 12,
            scale: 0.5,
        },
    );
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(
        s.revision(),
        &[Command::ProfileSolid {
            solid: solid.clone(),
        }],
    )
    .unwrap();
    let reread = storage::parse_project(&s.document().serialize().unwrap()).unwrap();
    let g = reread.assets.iter().find_map(geometry::recipe).unwrap();
    assert_eq!(g, &Geometry::Solid(solid));
    let a = geometry::evaluate(&reread, g, t(0)).unwrap();
    let b = geometry::evaluate(&reread, g, t(2)).unwrap();
    assert_eq!(a.mesh.1, b.mesh.1);
    assert_ne!(a.mesh.0, b.mesh.0);
    assert_eq!(a.mesh.0.len(), 52);
    assert_eq!(a.mesh.1.len(), 100);
    for (mesh, dz) in [(a, 200f64), (b, 300.)] {
        let expected = 200. * 200f64.hypot(dz);
        assert!((volume(&mesh) / expected - 1.).abs() < 1e-5);
    }
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, d);
}
#[test]
fn revolution_axes_weld_and_cap_at_partial_turns() {
    let (d, shape, guide) = fixture();
    for axis in [Axis::X, Axis::Y] {
        for degrees in [180., 360.] {
            let solid = recipe(
                &shape,
                &guide,
                Form::Revolve {
                    axis,
                    offset: 60.,
                    degrees,
                    segments: 16,
                },
            );
            let e = profile_solid::evaluate(&d, &solid, t(0)).unwrap();
            let full = degrees == 360.;
            assert_eq!(e.mesh.0.len(), if full { 64 } else { 68 });
            assert_eq!(e.mesh.1.len(), if full { 128 } else { 132 });
            assert_eq!(
                e.regions.iter().filter(|r| **r != Region::Side).count(),
                if full { 0 } else { 4 }
            );
            let expected = 800. * 60. * 16. * (degrees.to_radians() / 16.).sin();
            assert!((volume(&e) / expected - 1.).abs() < 1e-5);
        }
    }
}
#[test]
fn convex_chamfer_material_seams_and_limits() {
    let (mut d, shape, guide) = fixture();
    let bevel = recipe(
        &shape,
        &guide,
        Form::Bevel {
            depth: 20.,
            width: 4.,
        },
    );
    let e = profile_solid::evaluate(&d, &bevel, t(0)).unwrap();
    assert_eq!(e.mesh.0.len(), 16);
    assert_eq!(e.mesh.1.len(), 28);
    // Integrate the two bevel bands using the exact midpoint rule for a quadratic (Simpson).
    let expected = 12. * 800. + 2. * 4. / 6. * (800. + 4. * 36. * 16. + 32. * 12.);
    assert!((volume(&e) - expected).abs() < 1e-5);
    for bad in [
        Form::Bevel {
            depth: 100.,
            width: 11.,
        },
        Form::Bevel {
            depth: 8.,
            width: 4.,
        },
        Form::Revolve {
            axis: Axis::Y,
            offset: 20.,
            degrees: 180.,
            segments: 16,
        },
        Form::Sweep {
            segments: 129,
            scale: 0.1,
        },
    ] {
        assert!(profile_solid::evaluate(&d, &recipe(&shape, &guide, bad), t(0)).is_err());
    }
    let profile = d
        .assets
        .iter_mut()
        .find(|a| a.id == shape)
        .unwrap()
        .path_geometry
        .as_mut()
        .unwrap();
    profile.points = [
        [0., 0.],
        [20., 0.],
        [20., 10.],
        [40., 10.],
        [40., 20.],
        [0., 20.],
    ]
    .into_iter()
    .flat_map(|q| [q; 3])
    .collect();
    assert!(profile_solid::evaluate(&d, &bevel, t(0)).is_err());
}
fn graph(d: &Document, solid: &Solid) -> (Document, wf::Workflow) {
    let mut w = wf::new_workflow("profile-tools", "Profile tools");
    w.width = d.composition().width;
    w.height = d.composition().height;
    let mut shape = wf::new_node(&w, "project_source");
    wf::bind(d, &mut shape, &solid.shape).unwrap();
    w.nodes.push(shape);
    if let Some(id) = &solid.guide {
        let mut guide = wf::new_node(&w, "curve_guide");
        wf::bind(d, &mut guide, id).unwrap();
        w.nodes.push(guide);
    }
    let kind = match solid.form {
        Form::Fill=>"fill_profile",
        Form::Sweep { .. } => "sweep_profile",
        Form::Revolve { .. } => "revolve_profile",
        Form::Bevel { .. } => "bevel_profile",
        Form::RoundedBevel { .. } if solid.fine_relief => "rounded_cap_bevel_profile",
        Form::RoundedBevel { .. } => "rounded_bevel_profile",
    };
    let mut node = wf::new_node(&w, kind);
    node.modeling = Some(Settings::Surface { form: solid.form });
    let key = node.id.clone();
    w.nodes.push(node);
    for (i, port) in ["Profile", "Curve3D"]
        .into_iter()
        .take(if solid.guide.is_some() { 2 } else { 1 })
        .enumerate()
    {
        let source = w.nodes[i].id.clone();
        wf::connect(
            &mut w,
            &key,
            i,
            Some(wf::Link {
                node: source,
                port: port.into(),
            }),
        )
        .unwrap();
    }
    let out = wf::new_node(&w, "geometry_output");
    let end = out.id.clone();
    w.nodes.push(out);
    wf::connect(
        &mut w,
        &end,
        0,
        Some(wf::Link {
            node: key,
            port: "Geometry".into(),
        }),
    )
    .unwrap();
    let (built, _) = wf::build(d, &w, &end).unwrap();
    (built, w)
}
#[test]
#[ignore = "Native GPU and geometry hardware lease"]
fn transported_guide_and_profile_graph_gpu_parity() {
    let (mut d, shape, guide) = fixture();
    curve3d::store(&mut d, &guide, Curve::default()).unwrap();
    for (label, form) in [
        (
            "sweep",
            Form::Sweep {
                segments: 64,
                scale: 0.3,
            },
        ),
        (
            "turn",
            Form::Revolve {
                axis: Axis::Y,
                offset: 90.,
                degrees: 280.,
                segments: 48,
            },
        ),
        (
            "bevel",
            Form::Bevel {
                depth: 36.,
                width: 4.,
            },
        ),
    ] {
        let solid = recipe(&shape, &guide, form);
        let (direct, _) = geometry::add_recipe(&d, Geometry::Solid(solid.clone())).unwrap();
        let (built, w) = graph(&d, &solid);
        let bytes = built.serialize().unwrap();
        let reopened = storage::parse_project(&bytes).unwrap();
        assert_eq!(wf::read(&reopened).unwrap().workflows[0], w);
        let image = |doc: &Document| {
            render::at_time_gpu_cancelable(doc, t(0), &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
        };
        let frame = image(&reopened);
        assert!(frame.pixels.iter().filter(|p| p[3] > 0.5).count() > 100);
        assert!(image(&direct).pixels == frame.pixels);
        if let Some(dir) = std::env::var_os("AF_GEOMETRY_PROOFS") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(
                dir.join(format!("{label}.png")),
                render::png_bytes(&frame).unwrap(),
            )
            .unwrap();
            std::fs::write(dir.join(format!("{label}.afp")), bytes).unwrap();
        }
    }
}
#[test]
fn closed_rail_holonomy_weld_and_budget_rejection() {
    let (mut d, shape, guide) = fixture();
    let mut knots = Vec::new();
    for i in 0..4 {
        let a = i as f64 * std::f64::consts::FRAC_PI_2;
        let (s, c) = a.sin_cos();
        let mut k = Knot::new(i + 1, [100. * c, 100. * s, 0.]);
        k.outgoing = [-55.2285 * s, 55.2285 * c, 0.];
        k.incoming = k.outgoing.map(|x| -x);
        knots.push(k);
    }
    curve3d::store(
        &mut d,
        &guide,
        Curve {
            closed: true,
            up: [0., 0., 1.],
            knots,
        },
    )
    .unwrap();
    let turn = recipe(
        &shape,
        &guide,
        Form::Sweep {
            segments: 32,
            scale: 0.5,
        },
    );
    let e = profile_solid::evaluate(&d, &turn, t(0)).unwrap();
    assert_eq!(e.mesh.0.len(), 128);
    assert_eq!(e.mesh.1.len(), 256);
    assert!(e.regions.iter().all(|r| *r == Region::Side));
    assert!(volume(&e) > 0.);
    let a = d.assets.iter_mut().find(|a| a.id == shape).unwrap();
    let p = a.path_geometry.as_mut().unwrap();
    p.points = (0..130)
        .flat_map(|i| {
            let angle = std::f64::consts::TAU * (i as f64) / 130.;
            [[20. + angle.cos() * 10., 10. + angle.sin() * 10.]; 3]
        })
        .collect();
    let costly = recipe(
        &shape,
        &guide,
        Form::Revolve {
            axis: Axis::X,
            offset: 100.,
            degrees: 360.,
            segments: 256,
        },
    );
    let err = profile_solid::evaluate(&d, &costly, t(0)).err().unwrap();
    assert!(err.to_string().contains("budget"));
}

#[test]
fn rounded_bevel_real_rings_normals_metric_bounds_graph_undo_reopen(){
    let (d,shape,guide)=fixture();
    let mut rounded=recipe(&shape,&guide,Form::RoundedBevel{depth:20.,width:2.,corner_radius:5.,segments:3,corner_segments:3});
    rounded.metric_uvs=true;
    let e=profile_solid::evaluate(&d,&rounded,t(0)).unwrap();
    let n=16;let rings=8;
    assert_eq!(e.mesh.0.len(),n*rings);
    assert_eq!(e.mesh.1.len(),2*n*(rings-1)+2*(n-2));
    assert!(volume(&e)<800.*20.);
    // Analytic shoulder is genuinely curved in position, not merely shading.
    let z=f64::from(e.mesh.0[n][2]);
    assert!((z-(-20.+2.*(1.-(std::f64::consts::PI/6.).cos()))).abs()<1e-5);
    assert!(e.mesh.0.iter().any(|p|p[2]>-2.&&p[2]< -0.01));
    // Identical analytic normal at every occurrence of each welded vertex.
    let mut normals=std::collections::BTreeMap::new();
    let mut uvs=std::collections::BTreeMap::new();
    for (i,f) in e.mesh.1.iter().enumerate(){
        for (j,v) in f.iter().copied().enumerate(){
            let normal=e.normals[i][j];assert!((normal.iter().map(|v|v*v).sum::<f64>()-1.).abs()<1e-8);
            if let Some(old)=normals.insert(v,normal){assert_eq!(old,normal);}
            if e.regions[i]!=Region::Back{
                let uv=e.uvs[i].unwrap()[j];if let Some(old)=uvs.insert(v,uv){assert_eq!(old,uv);}
            }
            if v>=n*(rings-1){assert_eq!(normal,[0.,0.,1.]);}
        }
    }
    assert!(normals.values().any(|v|v[0].abs()>0.1&&v[1].abs()>0.1&&v[2]>0.1));
    let hard=recipe(&shape,&guide,Form::Bevel{depth:20.,width:2.});
    let hard_before=profile_solid::evaluate(&d,&hard,t(0)).unwrap();
    let mut session=Session::new(d.clone()).unwrap();
    session.apply(session.revision(),&[Command::ProfileSolid{solid:rounded.clone()}]).unwrap();
    assert!(session.document().required_features.iter().any(|x|x==profile_solid::ROUNDED_BEVEL_FEATURE));
    let reopened=storage::parse_project(&session.document().serialize().unwrap()).unwrap();
    let actual=geometry::evaluate(&reopened,reopened.assets.iter().find_map(geometry::recipe).unwrap(),t(0)).unwrap();
    assert_eq!(actual.mesh,e.mesh);assert_eq!(actual.normals,e.normals);assert_eq!(actual.uvs,e.uvs);
    let (node_doc,_)=graph(&d,&rounded);
    let actual=geometry::evaluate(&node_doc,node_doc.assets.iter().find_map(geometry::recipe).unwrap(),t(0)).unwrap();
    assert_eq!(actual.mesh,e.mesh);assert_eq!(actual.uvs,e.uvs);assert_eq!(actual.normals,e.normals);
    let mut dense=rounded.clone();dense.fine_relief=true;
    let (node_doc,_)=graph(&d,&dense);assert!(node_doc.required_features.iter().any(|x|x==profile_solid::ROUNDED_CAP_FEATURE));
    let r=node_doc.assets.iter().find_map(geometry::recipe).unwrap();assert!(matches!(r,Geometry::Solid(s) if s.fine_relief));
    assert_eq!(geometry::evaluate(&node_doc,r,t(0)).unwrap().mesh,e.mesh);
    session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,d);
    assert_eq!(profile_solid::evaluate(&d,&hard,t(0)).unwrap().mesh,hard_before.mesh);
    for bad in [
        Form::RoundedBevel{depth:20.,width:2.,corner_radius:20.,segments:3,corner_segments:3},
        Form::RoundedBevel{depth:20.,width:5.,corner_radius:4.,segments:3,corner_segments:3},
        Form::RoundedBevel{depth:20.,width:2.,corner_radius:5.,segments:1,corner_segments:3},
    ]{assert!(profile_solid::evaluate(&d,&recipe(&shape,&guide,bad),t(0)).is_err());}
}
