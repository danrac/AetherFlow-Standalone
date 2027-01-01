use aetherflow_headless::{
    document::{Document, Time},
    editor, geometry, primitives, render,
    session::{Command, Session},
    shape_contents, workflows as wf,
};
fn at(n: i64) -> Time {
    Time::new(n, 1).unwrap()
}
#[test]
fn profile_session_and_graph() {
    let (d, shape, _) = shape_contents::create_item_layer(&editor::blank(), false).unwrap();
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(
        s.revision(),
        &[Command::ExtrudeShape {
            shape: shape.clone(),
            depth: 20.,
        }],
    )
    .unwrap();
    let initial = s.snapshot().document;
    let item = initial
        .assets
        .iter()
        .find(|a| geometry::recipe(a).is_some())
        .unwrap();
    let mut p = item.primitive.clone().unwrap();
    let geometry::Geometry::Shape(g) = p.geometry.as_mut().unwrap() else {
        panic!()
    };
    g.edit_depth(at(0), 20., true).unwrap();
    g.edit_depth(at(2), 80., true).unwrap();
    let keyed = primitives::edit_source(&initial, &item.id, item.name.clone(), p).unwrap();
    s.apply(
        s.revision(),
        &[Command::ReplaceDocument {
            document: keyed.clone(),
        }],
    )
    .unwrap();
    let reopened = Document::parse(&keyed.serialize().unwrap()).unwrap();
    let sample = |d: &Document| {
        let a = d.assets.iter().find(|a| a.id == item.id).unwrap();
        primitives::source_geometry_at(d, a, at(1)).unwrap()
    };
    let m = sample(&reopened);
    assert_eq!((m.0.len(), m.1.len()), (8, 12));
    assert_eq!(m.0[4][2], -50.);
    let mut w = wf::new_workflow("model", "Model");
    let mut obj = wf::new_node(&w, "object");
    wf::bind(&reopened, &mut obj, &item.id).unwrap();
    w.nodes.push(obj);
    let mut output = wf::new_node(&w, "geometry_output");
    let sink = output.id.clone();
    output.inputs[0] = Some(wf::Link {
        node: w.nodes[0].id.clone(),
        port: "Geometry".into(),
    });
    w.nodes.push(output);
    let (built, _) = wf::build(&reopened, &w, &sink).unwrap();
    assert!(built
        .composition()
        .layers
        .iter()
        .any(|l| l.scene_3d && l.source.as_ref() == Some(&item.id)));
    assert_eq!(sample(&built), m);
    let mut changed = keyed.clone();
    let profile = changed
        .assets
        .iter_mut()
        .find(|a| a.id == shape)
        .unwrap()
        .path_geometry
        .as_mut()
        .unwrap();
    for point in &mut profile.points {
        point[0] *= 0.75;
    }
    s.apply(
        s.revision(),
        &[Command::ReplaceDocument {
            document: changed.clone(),
        }],
    )
    .unwrap();
    assert_ne!(sample(&changed), m);
    for expected in [keyed, initial, d] {
        s.undo(s.revision()).unwrap();
        assert_eq!(s.snapshot().document, expected);
    }
}
#[test]
fn profile_render_proof() {
    let (mut d, shape, layer) = shape_contents::create_item_layer(&editor::blank(), true).unwrap();
    for l in &mut d.composition_mut().layers {
        if l.id == layer {
            l.visible = false;
        }
    }
    let mut images = vec![];
    for depth in [16., 140.] {
        let (doc, _) = geometry::add(&d, &shape, depth).unwrap();
        let reopened = Document::parse(&doc.serialize().unwrap()).unwrap();
        let image = render::at_frame(&doc, 0).unwrap();
        assert_eq!(image.pixels, render::at_frame(&reopened, 0).unwrap().pixels);
        if let Some(dir) = std::env::var_os("AF_GEOMETRY_PROOFS") {
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("extrude-{depth}.png")),
                render::png_bytes(&image).unwrap(),
            )
            .unwrap();
        }
        images.push(image.pixels);
    }
    assert_ne!(images[0], images[1]);
}

use aetherflow_headless::{
    modeling_nodes::Settings,
    quad_model::{self as quad, Face, Operation, Step},
};
fn push(w: &mut wf::Workflow, kind: &str, inputs: &[(usize, &str)]) -> usize {
    let mut n = wf::new_node(w, kind);
    if inputs.len()==2&&matches!(kind,"inset_face"|"extrude_face"){
        // Exercise the exact pre-embedded serialized two-port form.
        n.modeling=Some(if kind=="inset_face"{Settings::InsetFace{amount:0.2,faces:None}}else{Settings::ExtrudeFace{amount:48.,faces:None}});n.inputs.resize(2,None);
    }
    assert_eq!(n.inputs.len(), inputs.len());
    for (slot, (id, port)) in n.inputs.iter_mut().zip(inputs) {
        *slot = Some(wf::Link {
            node: w.nodes[*id].id.clone(),
            port: port.to_string(),
        });
    }
    let idx = w.nodes.len();
    w.nodes.push(n);
    idx
}
fn bind(w: &mut wf::Workflow, doc: &Document, id: &str) -> usize {
    let i = push(w, "object", &[]);
    wf::bind(doc, &mut w.nodes[i], id).unwrap();
    i
}
fn value(doc: &Document) -> std::sync::Arc<geometry::Evaluated> {
    let item = doc.assets.iter().find_map(geometry::recipe).unwrap();
    geometry::evaluate(doc, item, at(0)).unwrap()
}
#[test]
fn graph_profile_matches_direct_source_and_rejects_trim() {
    let (mut d, id, _) = shape_contents::create_item_layer(&editor::blank(), true).unwrap();
    let mut w = wf::new_workflow("model", "Model");
    let shape = bind(&mut w, &d, &id);
    let extrusion = push(&mut w, "profile_extrude", &[(shape, "Profile")]);
    let sink = push(&mut w, "geometry_output", &[(extrusion, "Geometry")]);
    let build = |d: &Document| wf::build(d, &w, &w.nodes[sink].id);
    let (graph, _) = build(&d).unwrap();
    let (direct, _) = geometry::add(&d, &id, 64.).unwrap();
    let a = value(&graph);
    let b = value(&direct);
    assert_eq!(a.mesh, b.mesh);
    assert_eq!(a.uvs, b.uvs);
    assert_eq!(a.normals, b.normals);
    let p = d
        .assets
        .iter_mut()
        .find(|a| a.id == id)
        .unwrap()
        .path_geometry
        .as_mut()
        .unwrap();
    shape_contents::append_modifier(
        p,
        shape_contents::Operator::Trim {
            start: 0.,
            end: 75.,
            offset: 0.,
        },
    );
    assert!(geometry::add(&d, &id, 64.).is_err());
    assert!(build(&d).is_err());
}
fn smooth(levels: u8, crease: f64) -> Step {
    Step {
        id: "smooth".into(),
        op: Operation::Smooth {
            levels,
            smoothing: 1.,
            crease,
        },
    }
}
#[test]
fn catmull_clark_stencil_and_guard() {
    let rounded = quad::evaluate(2., &[smooth(1, 0.)]).unwrap();
    assert_eq!((rounded.mesh.0.len(), rounded.mesh.1.len()), (26, 48));
    for v in rounded.mesh.0[0] {
        assert!((v + 5. / 9.).abs() < 1e-6);
    }
    assert_eq!(
        quad::evaluate(2., &[smooth(1, 1.)]).unwrap().mesh.0[0],
        [-1.; 3]
    );
    assert!(quad::evaluate(2., &[smooth(7, 0.)]).is_err());
    assert!(quad::evaluate(
        2.,
        &[
            Step {
                id: "inset".into(),
                op: Operation::Inset {
                    faces: vec![Face::Top],
                    amount: 0.2
                }
            },
            smooth(6, 0.)
        ]
    )
    .is_err());
}
#[test]
fn typed_cube_chain_lineage_and_undo() {
    let (d, layer) = primitives::add(&editor::blank(), "cube").unwrap();
    let id = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == layer)
        .unwrap()
        .source
        .clone()
        .unwrap();
    let mut w = wf::new_workflow("model", "Model");
    let cube = bind(&mut w, &d, &id);
    let faces = push(&mut w, "face_selection", &[(cube, "Geometry")]);
    let inset = push(
        &mut w,
        "inset_face",
        &[(cube, "Geometry"), (faces, "Face Selection")],
    );
    let extrude = push(
        &mut w,
        "extrude_face",
        &[(inset, "Geometry"), (faces, "Face Selection")],
    );
    let rounded = push(&mut w, "smooth_subdivision", &[(extrude, "Geometry")]);
    let sink = push(&mut w, "geometry_output", &[(rounded, "Geometry")]);
    let build = |w: &wf::Workflow| wf::build(&d, w, &w.nodes[sink].id);
    let (graph, _) = build(&w).unwrap();
    let data = value(&graph);
    assert_eq!(data.mesh.1.len(), 14 * 2 * 16);
    assert_eq!(
        data.lineage
            .iter()
            .filter(|x| x.root == Face::Top && x.generated.is_none())
            .count(),
        32
    );
    for op in [inset, extrude] {
        assert_eq!(
            data.lineage
                .iter()
                .filter(|x| x
                    .generated
                    .as_ref()
                    .is_some_and(|(id, _)| id == &w.nodes[op].id))
                .count(),
            128
        );
    }
    let steps = vec![
        Step {
            id: w.nodes[inset].id.clone(),
            op: Operation::Inset {
                faces: vec![Face::Top],
                amount: 0.2,
            },
        },
        Step {
            id: w.nodes[extrude].id.clone(),
            op: Operation::Extrude {
                faces: vec![Face::Top],
                amount: 48.,
            },
        },
        smooth(2, 0.),
    ];
    let mut session = Session::new(d.clone()).unwrap();
    session
        .apply(
            session.revision(),
            &[Command::ModelCube {
                source: id.clone(),
                steps,
            }],
        )
        .unwrap();
    let direct = session.snapshot().document;
    assert_eq!(value(&direct).mesh, data.mesh);
    let reopened = Document::parse(&direct.serialize().unwrap()).unwrap();
    assert_eq!(value(&reopened).mesh, data.mesh);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, d);
    let mut bad = w.clone();
    let other = bind(&mut bad, &d, &id);
    let foreign = bad.nodes[other].id.clone();
    bad.nodes[faces].inputs[0].as_mut().unwrap().node = foreign;
    assert!(build(&bad).is_err());
    w.nodes[faces].modeling = Some(Settings::FaceSelection {
        faces: vec![Face::Top, Face::Front],
    });
    assert_eq!(value(&build(&w).unwrap().0).mesh.1.len(), 22 * 2 * 16);
}

#[test]
fn top_is_world_up_and_uv_seams_are_per_corner() {
    let top = quad::evaluate(
        2.,
        &[Step {
            id: "raise".into(),
            op: Operation::Extrude {
                faces: vec![Face::Top],
                amount: 3.,
            },
        }],
    )
    .unwrap();
    let cap: Vec<_> = top
        .lineage
        .iter()
        .enumerate()
        .filter(|(_, f)| f.root == Face::Top && f.generated.is_none())
        .map(|(i, _)| i)
        .collect();
    assert_eq!(cap.len(), 2);
    for i in cap {
        assert!(top.mesh.1[i].iter().all(|&v| top.mesh.0[v][1] == 4.));
    }
    assert!(top.uvs.iter().all(Option::is_some));
    assert_eq!(top.mesh.0.len(), 12);
    assert_eq!(top.mesh.1.len(), 20);
}
#[test]
#[ignore = "Requires the native GPU qualification lease"]
fn native_geometry_gpu_proofs() {
    use aetherflow_headless::{mograph3d, scene_render_settings};
    let t = at(0);
    let proof = |d: &Document, preview: bool, name: &str| {
        let frame = if preview {
            render::at_time_gpu_preview_cancelable(d, t, 1, &|| false)
        } else {
            render::at_time_gpu_cancelable(d, t, &|| false)
        }
        .unwrap();
        let image = frame.readback_image().unwrap();
        assert!(image.pixels.iter().flatten().all(|c| c.is_finite()));
        if let Some(dir) = std::env::var_os("AF_GEOMETRY_PROOFS") {
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("{name}.png")),
                render::png_bytes(&image).unwrap(),
            )
            .unwrap();
        }
        image.pixels
    };
    let (mut d, shape, _) = shape_contents::create_item_layer(&editor::blank(), true).unwrap();
    for l in &mut d.composition_mut().layers {
        l.visible = false;
    }
    let (direct, layer) = geometry::add(&d, &shape, 90.).unwrap();
    let mut w = wf::new_workflow("proof", "Proof");
    w.width = d.composition().width;
    w.height = d.composition().height;
    let src = bind(&mut w, &d, &shape);
    let op = push(&mut w, "profile_extrude", &[(src, "Profile")]);
    w.nodes[op].modeling = Some(Settings::ProfileExtrude {
        depth: 90.,
        animation: None,
        side_tint: [1.; 3],
    });
    let out = push(&mut w, "geometry_output", &[(op, "Geometry")]);
    let (graph, _) = wf::build(&d, &w, &w.nodes[out].id).unwrap();
    let final_pixels = proof(&direct, false, "profile-final");
    assert!(final_pixels.iter().filter(|p| p[3] > 0.5).count() > 100);
    let node_pixels = proof(&graph, false, "profile-node");
    assert_eq!(final_pixels.len(), node_pixels.len());
    let delta = final_pixels
        .iter()
        .flatten()
        .zip(node_pixels.iter().flatten())
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max);
    assert!(
        delta < 0.005,
        "Direct vs graph maximum channel delta {delta}"
    );
    let shaded = proof(&direct, true, "profile-shaded");
    let mut layout = direct.clone();
    scene_render_settings::request_layout_viewport(&mut layout);
    assert!(proof(&layout, true, "profile-layout") != shaded);
    assert!(proof(&layout, false, "profile-final-after-layout") == final_pixels);
    let (instances, _) = mograph3d::create(&direct, &layer).unwrap();
    assert!(proof(&instances, false, "profile-mograph") != final_pixels);
    let (mut cube, base) = primitives::add(&editor::blank(), "cube").unwrap();
    let source = cube
        .composition()
        .layers
        .iter()
        .find(|l| l.id == base)
        .unwrap()
        .source
        .clone()
        .unwrap();
    for l in &mut cube.composition_mut().layers {
        l.visible = false;
    }
    let mut chain = vec![];
    let mut last = None;
    for (name, op) in [
        (
            "inset",
            Operation::Inset {
                faces: vec![Face::Top],
                amount: 0.25,
            },
        ),
        (
            "extrude",
            Operation::Extrude {
                faces: vec![Face::Top],
                amount: 96.,
            },
        ),
        ("smooth", smooth(2, 0.1).op),
    ] {
        chain.push(Step {
            id: name.into(),
            op,
        });
        let (mut result, result_layer) = geometry::add_recipe(
            &cube,
            geometry::Geometry::Cube {
                source: source.clone(),
                steps: chain.clone(),
            },
        )
        .unwrap();
        let pose = result
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == result_layer)
            .unwrap()
            .object_transform
            .as_mut()
            .unwrap();
        pose.scale = [0.65; 3];
        pose.position[1] += 32.;
        pose.rotation = [28., -30., 0.];
        let matched_pose = pose.clone();
        let pixels = proof(&result, false, name);
        if name == "smooth" {
            let mut node_graph = wf::new_workflow("cube-model", "Named top cap");
            node_graph.width = result.composition().width;
            node_graph.height = result.composition().height;
            let base = bind(&mut node_graph, &cube, &source);
            let selection = push(&mut node_graph, "face_selection", &[(base, "Geometry")]);
            let rim = push(
                &mut node_graph,
                "inset_face",
                &[(base, "Geometry"), (selection, "Face Selection")],
            );
            node_graph.nodes[rim].modeling = Some(Settings::InsetFace { amount: 0.25, faces:None });
            let rise = push(
                &mut node_graph,
                "extrude_face",
                &[(rim, "Geometry"), (selection, "Face Selection")],
            );
            node_graph.nodes[rise].modeling = Some(Settings::ExtrudeFace { amount: 96., faces:None });
            let round = push(&mut node_graph, "smooth_subdivision", &[(rise, "Geometry")]);
            node_graph.nodes[round].modeling = Some(Settings::SmoothSubdivision {
                levels: 2,
                smoothing: 1.,
                crease: 0.1,
            });
            let output = push(&mut node_graph, "geometry_output", &[(round, "Geometry")]);
            let (mut compiled, _) =
                wf::build(&cube, &node_graph, &node_graph.nodes[output].id).unwrap();
            compiled.composition_mut().layers[0].object_transform = Some(matched_pose);
            let bytes = compiled.serialize().unwrap();
            let reopened = aetherflow_headless::storage::parse_project(&bytes).unwrap();
            assert_eq!(wf::read(&reopened).unwrap().workflows[0], node_graph);
            assert!(proof(&reopened, false, "cube-nodes") == pixels);
            if let Some(dir) = std::env::var_os("AF_GEOMETRY_PROOFS") {
                std::fs::write(std::path::PathBuf::from(dir).join("cube-nodes.afp"), bytes)
                    .unwrap();
            }
        }
        let w = result.composition().width as usize;
        assert!(pixels[..w]
            .iter()
            .chain(pixels[pixels.len() - w..].iter())
            .all(|p| p[3] == 0.));
        if let Some(old) = last {
            assert!(pixels != old);
        }
        last = Some(pixels);
    }
}

#[test]
#[ignore = "Requires native GPU"]
fn animated_concave_shader_graph_undo_and_lens() {
    use aetherflow_headless::{lighting, scene_render_settings::Lens, storage};
    let (mut d, shape, _) =
        shape_contents::create_item_layer_at(&editor::blank(), false, [180., 80.], [200., 200.])
            .unwrap();
    for l in &mut d.composition_mut().layers {
        l.visible = false;
    }
    let p = d
        .assets
        .iter_mut()
        .find(|a| a.id == shape)
        .unwrap()
        .path_geometry
        .as_mut()
        .unwrap();
    p.points = [
        [0., 0.],
        [80., 0.],
        [80., 125.],
        [200., 125.],
        [200., 200.],
        [0., 200.],
    ]
    .into_iter()
    .flat_map(|v| [v; 3])
    .collect();
    let mut w = wf::new_workflow("typed-model", "Animated L");
    w.width = 640;
    w.height = 360;
    let input = bind(&mut w, &d, &shape);
    let op = push(&mut w, "profile_extrude", &[(input, "Profile")]);
    let sink = push(&mut w, "geometry_output", &[(op, "Geometry")]);
    let mut profile = geometry::Profile::extrusion(shape.clone(), 10.);
    profile.edit_depth(at(0), 10., true).unwrap();
    profile.edit_depth(at(2), 130., true).unwrap();
    let geometry::Modifier::Extrude { animation, .. } = profile.modifiers.remove(0);
    let mut s = Session::new(d.clone()).unwrap();
    let initial = w.clone();
    for edited in [false, true] {
        if edited {
            w.nodes[op].modeling = Some(Settings::ProfileExtrude {
                depth: 10.,
                animation: animation.clone(),
                side_tint: [0.15, 0.6, 0.95],
            });
        }
        let mut next = s.snapshot().document;
        wf::store(
            &mut next,
            &wf::Book {
                version: 1,
                workflows: vec![w.clone()],
            },
        )
        .unwrap();
        s.apply(s.revision(), &[Command::ReplaceDocument { document: next }])
            .unwrap();
    }
    s.undo(s.revision()).unwrap();
    assert_eq!(wf::read(s.document()).unwrap().workflows[0], initial);
    s.redo(s.revision()).unwrap();
    let reopened = storage::parse_project(&s.document().serialize().unwrap()).unwrap();
    assert_eq!(wf::read(&reopened).unwrap().workflows[0], w);
    let (graph, _) = wf::build(&reopened, &w, &w.nodes[sink].id).unwrap();
    let show = |doc: &Document, time: Time, name: &str| {
        let start = std::time::Instant::now();
        let image = render::at_time_gpu_cancelable(doc, time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let count = image.pixels.iter().filter(|p| p[3] > 0.5).count();
        eprintln!(
            "{name} covered={count} native GPU including readback {:.3}ms",
            start.elapsed().as_secs_f64() * 1000.
        );
        assert!(count > 1000);
        assert!(image.pixels.iter().flatten().all(|v| v.is_finite()));
        if let Some(dir) = std::env::var_os("AF_GEOMETRY_PROOFS") {
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("{name}.png")),
                render::png_bytes(&image).unwrap(),
            )
            .unwrap();
        }
        image.pixels
    };
    let mut last = None;
    for sec in 0..=2 {
        let g = graph.assets.iter().find_map(geometry::recipe).unwrap();
        let result = geometry::evaluate(&graph, g, at(sec)).unwrap();
        assert_eq!(result.mesh.1.len(), 20);
        assert_eq!(result.mesh.0[6][2], -(10. + 60. * sec as f32));
        let pixels = show(&graph, at(sec), &format!("concave-{sec}"));
        if let Some(prev) = last {
            assert!(pixels != prev);
        }
        last = Some(pixels);
    }
    if let Some(dir) = std::env::var_os("AF_GEOMETRY_PROOFS") {
        std::fs::write(
            std::path::PathBuf::from(dir).join("concave-animation.afp"),
            graph.serialize().unwrap(),
        )
        .unwrap();
    }
    let mut lens = graph.clone();
    editor::feature(&mut lens, "render-engine-properties.v1");
    lens.composition_mut().render_engine.final_render.lens = Lens {
        radius: 16,
        focus_distance: 230,
        samples: 8,
    };
    assert!(show(&lens, at(2), "concave-lens") != last.unwrap());
    let layer = graph.composition().layers[0].id.clone();
    let mut unsupported = graph.clone();
    let light = lighting::light(&graph);
    let mut surface = lighting::surface(&graph, &layer).unwrap();
    surface.subsurface = 0.25;
    assert!(
        lighting::set(&mut unsupported, &layer, surface, light).is_err()
            || unsupported.validate().is_err()
    );
    for kind in ["mesh_material", "scene"] {
        let mut branch = w.clone();
        let producer = if kind == "scene" {
            let mat = push(&mut branch, "material", &[]);
            branch.nodes[mat].material.as_mut().unwrap().color = [0.9, 0.1, 0.1];
            push(&mut branch, "scene", &[(op, "Geometry"), (mat, "Material")])
        } else {
            let mut n = wf::new_node(&branch, "mesh_material");
            n.inputs[0] = Some(wf::Link {
                node: branch.nodes[op].id.clone(),
                port: "Geometry".into(),
            });
            n.material.as_mut().unwrap().color = [0.1, 0.9, 0.1];
            let index = branch.nodes.len();
            branch.nodes.push(n);
            index
        };
        let out = push(&mut branch, "image_output", &[(producer, "Image")]);
        let (built, _) = wf::build(&d, &branch, &branch.nodes[out].id).unwrap();
        let pixels = show(&built, at(1), kind);
        let channel = |i: usize| pixels.iter().map(|p| p[i]).sum::<f32>();
        if kind == "scene" {
            assert!(channel(0) > channel(1));
        } else {
            assert!(channel(1) > channel(0));
        }
    }
}
#[test]
fn ordered_native_convex_chamfer_and_optional_smooth_preserve_closed_topology(){
    let bevel=Step{id:"bevel".into(),op:Operation::Bevel{width:4.}};
    let extrude=Step{id:"raise".into(),op:Operation::Extrude{faces:vec![Face::Top],amount:48.}};
    let inset=Step{id:"inset".into(),op:Operation::Inset{faces:vec![Face::Top],amount:0.2}};
    let cage=quad::evaluate(204.8,&[extrude.clone(),bevel.clone()]).unwrap();
    assert_eq!(cage.mesh.1.len(),320);
    assert!(cage.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|(id,_)|id=="bevel")));
    let smoothed=quad::evaluate(204.8,&[extrude.clone(),bevel.clone(),smooth(2,0.)]).unwrap();
    assert_eq!(smoothed.mesh.1.len(),5120);assert_ne!(smoothed.mesh,cage.mesh);
    let simple=quad::evaluate(204.8,&[bevel.clone(),smooth(1,0.)]).unwrap();assert_eq!(simple.mesh.1.len(),768);
    // A flat inset does not make the solid concave; a raised inset cap does.
    assert!(quad::evaluate(204.8,&[inset.clone(),bevel.clone()]).is_ok());
    assert!(quad::evaluate(204.8,&[inset,extrude.clone(),bevel.clone()]).is_err());
    assert!(quad::evaluate(204.8,&[smooth(1,0.),bevel.clone()]).is_err());
    assert!(quad::evaluate(204.8,&[bevel.clone(),extrude]).is_err());
    assert!(quad::evaluate(100.,&[Step{id:"wide".into(),op:Operation::Bevel{width:100.}},smooth(2,0.)]).is_err());
    assert!(quad::evaluate(204.8,&[bevel,smooth(6,0.)]).is_err());
}
