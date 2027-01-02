//! Exact shipped distort effects: authored controls are validated before
//! preview-space conversion, including the legacy serialized IDs.
use aetherflow_headless as af;
use af::{
    document::{Effect, Key, Time, Track},
    editor, effects, gpu_effects,
    node_graph::{self, Graph},
    render,
};
use std::{collections::BTreeSet, path::Path};

const KINDS: [(&str, &str, &str); 3] = [
    (
        "turbulence_distort",
        "com.aetherflow.builtin.turbulence-distort",
        "external-builtin-turbulence_distort",
    ),
    (
        "fractal_distort",
        "com.aetherflow.builtin.fractal-distort",
        "external-builtin-fractal_distort",
    ),
    (
        "wave",
        "com.aetherflow.builtin.wave-distort",
        "external-builtin-wave",
    ),
];
const MARKERS: [&str; 3] = [
    "__afs_distort_preview_scale",
    "__afs_distort_preview_scale_x",
    "__afs_distort_preview_scale_y",
];

fn effect(kind: &str) -> Effect {
    let mut e = effects::default_effect(kind);
    e.id = Some("distort-preview-regression".into());
    e.amount = 8.;
    e.params.insert("scale".into(), 7.);
    e.params.insert("speed".into(), 0.2);
    e.params.insert("seed".into(), 31.);
    e
}

#[test]
fn authored_distort_schema_refuses_subminimum_and_internal_markers() {
    let _registry = enroll();
    for (legacy, canonical, _) in KINDS {
        for kind in [legacy, canonical] {
            let e = effect(kind);
            assert!(effects::valid(&e), "{kind}");
            let mut bad = e.clone();
            bad.params.insert("scale".into(), 1.75);
            assert!(!effects::valid(&bad), "{kind} authored scale validation");
            for key in MARKERS {
                let mut bad = e.clone();
                bad.params.insert(key.into(), 0.25);
                assert!(!effects::valid(&bad), "{kind} must not serialize {key}");
            }
        }
    }
}

struct Registry(std::path::PathBuf);
impl Drop for Registry {
    fn drop(&mut self) {
        let empty = self.0.join("empty");
        let _ = std::fs::create_dir(&empty);
        let _ = af::plugin_api::configure_external_effects(empty, BTreeSet::new());
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn enroll() -> Registry {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let isolated =
        std::env::temp_dir().join(format!("afs-distort-preview-scale-{}", std::process::id()));
    std::fs::create_dir(&isolated).unwrap();
    for (_, _, folder) in KINDS {
        let dst = isolated.join(folder);
        std::fs::create_dir(&dst).unwrap();
        for entry in std::fs::read_dir(source.join(folder)).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                std::fs::copy(entry.path(), dst.join(entry.file_name())).unwrap();
            }
        }
    }
    af::plugin_api::configure_external_effects(
        &isolated,
        KINDS
            .into_iter()
            .map(|(_, id, _)| id.to_owned())
            .collect::<BTreeSet<_>>(),
    )
    .unwrap();
    Registry(isolated)
}
fn fixture() -> af::document::Document {
    let mut d = editor::blank();
    af::precision::set(&mut d, 32).unwrap();
    let c = d.composition_mut();
    c.width = 17;
    c.height = 11;
    c.duration = Time::new(3, 1).unwrap();
    let l = &mut c.layers[0];
    l.source = None;
    l.position = [3., 2.];
    l.size = [10., 6.];
    l.color_linear = [0.2, 0.7, 0.4, 1.];
    l.tracks.clear();
    editor::feature(&mut d, "image-effects.v1");
    editor::feature(&mut d, "effect-identities.v1");
    editor::feature(&mut d, "color-effects.v1");
    d.validate().unwrap();
    d
}
fn graph_doc(source: &af::document::Document, mut e: Effect) -> af::document::Document {
    let mut d = source.clone();
    let mut g = Graph::default();
    let mut n = node_graph::new_node(&g, "source");
    n.layer = Some(d.composition().layers[0].id.clone());
    let src = n.id.clone();
    g.nodes.push(n);
    let mut n = node_graph::new_node(&g, "effect");
    n.source = Some(src);
    e.id = None;
    n.effect = Some(e);
    let id = n.id.clone();
    g.nodes.push(n);
    let mut out = node_graph::new_node(&g, "output");
    out.source = Some(id);
    g.nodes.push(out);
    g.enabled = true;
    node_graph::store(&mut d, &g);
    d.validate().unwrap();
    d
}

#[test]
#[ignore = "requires actual native GPU; exact preview target, timeline and custom graph"]
fn native_distort_minimums_and_animation_survive_real_preview_sizes() {
    let _registry = enroll();
    let source = fixture();
    for (legacy, canonical, _) in KINDS {
        for kind in [legacy, canonical] {
            let mut e = effect(kind);
            e.animation.insert(
                "scale".into(),
                Track {
                    property: "scale".into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        Key {
                            time: Time::new(0, 1).unwrap(),
                            value: 2.0.into(),
                            tangents: None,
                        },
                        Key {
                            time: Time::new(1, 1).unwrap(),
                            value: 7.0.into(),
                            tangents: None,
                        },
                        Key {
                            time: Time::new(2, 1).unwrap(),
                            value: 9.0.into(),
                            tangents: None,
                        },
                    ],
                },
            );
            assert!(effects::valid(&e));
            let mut timeline = source.clone();
            timeline.composition_mut().layers[0].effects = vec![e.clone()];
            timeline.validate().unwrap();
            let graph = graph_doc(&source, e.clone());
            for doc in [&timeline, &graph] {
                let saved = doc.serialize().unwrap();
                for i in [0, 1, 2] {
                    let time = Time::new(i, 1).unwrap();
                    let full = render::at_time_gpu_preview_cancelable(doc, time, 1, &|| false)
                        .unwrap()
                        .readback_image()
                        .unwrap();
                    let ordinary = render::at_time_gpu_cancelable(doc, time, &|| false)
                        .unwrap()
                        .readback_image()
                        .unwrap();
                    assert_eq!(
                        full.pixels, ordinary.pixels,
                        "{kind} Full authored preview unchanged"
                    );
                    for div in [2, 4] {
                        let image =
                            render::at_time_gpu_preview_cancelable(doc, time, div, &|| false)
                                .unwrap()
                                .readback_image()
                                .unwrap();
                        let expected = (17u32.div_ceil(div), 11u32.div_ceil(div));
                        assert_eq!(
                            (image.width, image.height),
                            expected,
                            "{kind} real reduced raster"
                        );
                        assert!(
                            image.pixels.iter().flatten().all(|v| v.is_finite()),
                            "{kind} finite native pixels"
                        );
                    }
                }
                assert_eq!(
                    doc.serialize().unwrap(),
                    saved,
                    "{kind} authored/animated effect unchanged"
                );
            }
            // The graph effect reads actual target-sized source. At scale7,
            // manually evaluate the already-scaled uniforms with the exact
            // original stock shader's explicit runtime min(scale,2) bound.
            let time = Time::new(1, 1).unwrap();
            for div in [1, 2, 4] {
                let target =
                    render::RenderTarget::for_composition(source.composition(), div).unwrap();
                let factor = target.pixel_control_scale();
                let mut expected =
                    render::at_time_gpu_preview_cancelable(&source, time, div, &|| false)
                        .unwrap()
                        .readback_image()
                        .unwrap();
                let mut sampled = effects::animated(&e, time);
                sampled.amount *= factor;
                sampled.params.insert("scale".into(), (7. * factor).max(2.));
                gpu_effects::apply_effect(&mut expected, &sampled, false, 32, &|| false).unwrap();
                let actual = render::at_time_gpu_preview_cancelable(&graph, time, div, &|| false)
                    .unwrap()
                    .readback_image()
                    .unwrap();
                assert_eq!(
                    actual.pixels, expected.pixels,
                    "{kind} exact manually reduced stock shader oracle @ divisor {div}"
                );
            }
            // Direct worker entry rejects partially present or malformed
            // private markers, and never repairs invalid authored values.
            for bad in [
                {
                    let mut e = effect(kind);
                    e.params.insert(MARKERS[0].into(), 0.25);
                    e
                },
                {
                    let mut e = effect(kind);
                    for k in MARKERS {
                        e.params.insert(k.into(), 0.25);
                    }
                    e.params.insert("scale".into(), 1.75);
                    e
                },
                {
                    let mut e = effect(kind);
                    for k in MARKERS {
                        e.params.insert(k.into(), 0.25);
                    }
                    e.params.insert(MARKERS[0].into(), 0.5);
                    e
                },
            ] {
                let mut img = render::at_time_gpu_preview_cancelable(&source, time, 4, &|| false)
                    .unwrap()
                    .readback_image()
                    .unwrap();
                assert!(
                    gpu_effects::apply_effect(&mut img, &bad, false, 32, &|| false).is_err(),
                    "{kind} malformed private marker must refuse"
                );
            }
        }
    }
}
