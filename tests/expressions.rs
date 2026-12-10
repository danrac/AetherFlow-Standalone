use aetherflow_headless::{
    document::{Key, Time, Track},
    editor, evaluate,
    expressions::{self, Expression},
    session::{Command, Session},
    storage,
};
fn expression(source: &str) -> Expression {
    Expression {
        version: 1,
        enabled: true,
        source: source.into(),
    }
}
fn fixture() -> aetherflow_headless::document::Document {
    let mut d = editor::blank();
    editor::feature(&mut d, "scalar-expressions.v1");
    d
}
#[test]
fn scalar_math_links_subframes_and_key_loop_have_known_values() {
    let mut d = fixture();
    let l = &mut d.composition_mut().layers[0];
    l.tracks.clear();
    l.position = [10., 20.];
    l.expressions.insert(
        "positionX".into(),
        expression("value + 100 * sin(2 * pi * time)"),
    );
    l.expressions
        .insert("positionY".into(), expression("positionX + 40"));
    l.expressions
        .insert("rotation".into(), expression("time * 90"));
    let t = Time::new(1, 4).unwrap();
    let (p, _) = evaluate::layer_values(l, t).unwrap();
    assert!((p[0] - 110.).abs() < 1e-9);
    assert!((p[1] - 150.).abs() < 1e-9);
    assert_eq!(evaluate::transform(l, t).unwrap().rotation, 22.5);
    l.tracks.push(Track {
        property: "opacity".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!(0.),
                tangents: None,
            },
            Key {
                time: Time::new(2, 1).unwrap(),
                value: serde_json::json!(1.),
                tangents: None,
            },
        ],
    });
    l.expressions
        .insert("opacity".into(), expression("loop(2)"));
    assert!(
        (evaluate::layer_values(l, Time::new(5, 2).unwrap())
            .unwrap()
            .1
            - 0.25)
            .abs()
            < 1e-9
    );
    l.render_time = Some(Time::new(5, 2).unwrap());
    assert!((evaluate::layer_values(l, t).unwrap().1 - 0.25).abs() < 1e-9);
}
#[test]
fn invalid_cycles_syntax_and_runtime_values_are_safe() {
    let mut d = fixture();
    let l = &mut d.composition_mut().layers[0];
    l.expressions
        .insert("positionX".into(), expression("positionY"));
    l.expressions
        .insert("positionY".into(), expression("positionX"));
    assert!(expressions::validate(l).is_err());
    l.expressions.clear();
    for source in [
        "unknown(1)",
        "sin()",
        "time; import os",
        "1 +",
        "clamp(1,2)",
    ] {
        l.expressions.insert("opacity".into(), expression(source));
        assert!(expressions::validate(l).is_err());
    }
    l.opacity = 0.7;
    l.tracks.clear();
    for source in ["1 / 0", "-1", "2", "clamp(1,2,0)"] {
        l.expressions.insert("opacity".into(), expression(source));
        expressions::validate(l).unwrap();
        assert!(expressions::diagnostic(l, "opacity", Time::new(0, 1).unwrap()).is_err());
        assert_eq!(
            evaluate::layer_values(l, Time::new(0, 1).unwrap())
                .unwrap()
                .1,
            0.7
        );
    }
    l.expressions
        .insert("opacity".into(), expression(&"(".repeat(1025)));
    assert!(expressions::validate(l).is_err());
}
#[test]
fn commands_persist_bypass_undo_and_registry_covers_expression_properties() {
    let mut s = Session::new(editor::blank()).unwrap();
    let before = s.snapshot();
    let id = before.document.composition().layers[0].id.clone();
    let cmd = Command::Expression {
        layer: id.clone(),
        property: "rotation".into(),
        value: Some(expression("45 * time")),
    };
    s.apply(0, &[cmd]).unwrap();
    let after = s.snapshot().document;
    let bytes = serde_json::to_vec(&after).unwrap();
    let reopened = aetherflow_headless::document::Document::parse(&bytes).unwrap();
    assert_eq!(after, reopened);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before.document);
    s.redo(s.revision()).unwrap();
    let mut bypass = expression("45 * time");
    bypass.enabled = false;
    s.apply(
        s.revision(),
        &[Command::Expression {
            layer: id,
            property: "rotation".into(),
            value: Some(bypass),
        }],
    )
    .unwrap();
    assert_eq!(
        evaluate::transform(
            &s.snapshot().document.composition().layers[0],
            Time::new(1, 1).unwrap()
        )
        .unwrap()
        .rotation,
        0.
    );
    let registry = aetherflow_headless::capabilities::registry();
    let entry = registry["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "layer.expression")
        .unwrap();
    assert_eq!(
        entry["parameters"]["properties"]["property"]["enum"],
        serde_json::json!(expressions::PROPERTIES)
    );
    let samples = registry["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "composition.sceneSamples")
        .unwrap();
    assert_eq!(
        samples["parameters"]["properties"]["samples"]["enum"],
        serde_json::json!([1, 4, 16, 64])
    );
    assert!(samples["units"].as_str().unwrap().contains("8×8"));
    let _ = storage::project_bytes(&after, std::path::Path::new("/tmp/expressions.afp")).unwrap();
}
#[test]
fn seeded_variation_is_order_independent() {
    let mut d = fixture();
    let l = &mut d.composition_mut().layers[0];
    l.expressions.insert(
        "rotation".into(),
        expression("100 * noise(floor(time*4) + 17)"),
    );
    let a = expressions::diagnostic(l, "rotation", Time::new(1, 3).unwrap()).unwrap();
    let b = expressions::diagnostic(l, "rotation", Time::new(2, 3).unwrap()).unwrap();
    assert_ne!(a, b);
    assert!((-100.0..=100.0).contains(&a));
    assert_eq!(
        a,
        expressions::diagnostic(l, "rotation", Time::new(1, 3).unwrap()).unwrap()
    );
}

#[test]
fn effect_parameter_formulas_sample_seconds_and_preserve_authored_values() {
    use aetherflow_headless::{document::Time, effects};
    let mut effect = effects::default_effect(effects::ROUGHEN_EDGES_ID);
    effects::set_parameter_expression(&mut effect, "evolution", "time * 10").unwrap();
    let at = Time::new(3, 2).unwrap();
    assert_eq!(
        effects::parameter(&effects::animated(&effect, at), "evolution"),
        15.
    );
    assert_eq!(effects::parameter(&effect, "evolution"), 0.);
    let bytes = serde_json::to_vec(&effect).unwrap();
    let mut reloaded = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        effects::parameter(&effects::animated(&reloaded, at), "evolution"),
        15.
    );
    assert!(effects::set_parameter_expression(&mut reloaded, "complexity", "time * 10").is_err());
    assert!(effects::set_parameter_expression(&mut reloaded, "evolution", "positionX").is_err());
    effects::set_parameter_expression(&mut reloaded, "evolution", "time / 0").unwrap();
    assert_eq!(
        effects::parameter(&effects::animated(&reloaded, at), "evolution"),
        0.
    );
    effects::set_parameter_expression(&mut reloaded, "evolution", "").unwrap();
    assert!(reloaded.expressions.is_empty());
}
