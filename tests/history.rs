use aetherflow_headless::{
    capabilities, editor,
    session::{Command, Session, HISTORY_LIMIT},
};
#[test]
fn navigation_preserves_redo_rejects_stale_and_is_not_a_new_edit() {
    let mut s = Session::new(editor::blank()).unwrap();
    let id = s.snapshot().document.composition().layers[0].id.clone();
    for value in [0.2, 0.4, 0.6] {
        s.apply(
            s.revision(),
            &[Command::Opacity {
                layer: id.clone(),
                value,
            }],
        )
        .unwrap();
    }
    let revision = s.revision();
    capabilities::history_goto(&mut s, revision, 1).unwrap();
    assert_eq!(s.history().current, 1);
    assert_eq!(s.history().actions.len(), 3);
    assert!(s.can_redo());
    assert!(capabilities::history_goto(&mut s, revision, 3).is_err());
    s.history_goto(s.revision(), 3).unwrap();
    assert_eq!(s.snapshot().document.composition().layers[0].opacity, 0.6);
    s.history_goto(s.revision(), 1).unwrap();
    s.apply(
        s.revision(),
        &[Command::Opacity {
            layer: id,
            value: 0.9,
        }],
    )
    .unwrap();
    assert!(!s.can_redo());
    assert_eq!(s.history().actions.len(), 2);
}
#[test]
fn pointer_group_is_one_action_and_background_edit_is_separate() {
    let mut s = Session::new(editor::blank()).unwrap();
    let id = s.snapshot().document.composition().layers[0].id.clone();
    let original = s.snapshot().document;
    for value in [0.2, 0.4, 0.6] {
        s.apply_grouped(
            s.revision(),
            &[Command::Opacity {
                layer: id.clone(),
                value,
            }],
            Some(100),
        )
        .unwrap();
    }
    assert_eq!(s.history().current, 1);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, original);
    s.redo(s.revision()).unwrap();
    s.apply(
        s.revision(),
        &[Command::Opacity {
            layer: id.clone(),
            value: 0.7,
        }],
    )
    .unwrap();
    assert_eq!(s.history().current, 2);
    s.apply_grouped(
        s.revision(),
        &[Command::Opacity {
            layer: id,
            value: 0.8,
        }],
        Some(100),
    )
    .unwrap();
    assert_eq!(s.history().current, 3);
}
#[test]
fn retained_history_is_bounded_and_noops_keep_redo() {
    let mut s = Session::new(editor::blank()).unwrap();
    let id = s.snapshot().document.composition().layers[0].id.clone();
    for n in 0..80 {
        s.apply_named(
            s.revision(),
            &[Command::Name {
                layer: id.clone(),
                value: format!("Layer {n}"),
            }],
            "Rename test layer",
        )
        .unwrap();
    }
    assert_eq!(s.history().actions.len(), HISTORY_LIMIT);
    assert_eq!(s.history().actions[0], "Rename test layer");
    s.undo(s.revision()).unwrap();
    let before = s.history().actions;
    s.apply(s.revision(), &[]).unwrap();
    assert_eq!(s.history().actions, before);
    assert!(s.can_redo());
    assert!(s.history_goto(s.revision(), HISTORY_LIMIT + 1).is_err());
}

#[test]
fn prepared_transactions_reject_changed_sessions_and_commit_atomically() {
    let mut s = Session::new(editor::blank()).unwrap();
    let id = s.snapshot().document.composition().layers[0].id.clone();
    let commands = [
        Command::Name {
            layer: id.clone(),
            value: "Prepared".into(),
        },
        Command::Opacity {
            layer: id,
            value: 0.5,
        },
    ];
    let edit = capabilities::prepare(&s, s.revision(), &commands).unwrap();
    assert_eq!(s.revision(), 0);
    assert_eq!(edit.summary()["commands"], 2);
    let mut other = Session::new(s.snapshot().document).unwrap();
    assert!(capabilities::commit(&mut other, edit).is_err());
    assert_eq!(other.revision(), 0);
    let edit = capabilities::prepare(&s, s.revision(), &commands).unwrap();
    capabilities::commit(&mut s, edit).unwrap();
    assert_eq!(s.history().current, 1);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, other.snapshot().document);
    let edit = capabilities::prepare(&s, s.revision(), &commands).unwrap();
    s.redo(s.revision()).unwrap();
    assert!(capabilities::commit(&mut s, edit).is_err());
}
