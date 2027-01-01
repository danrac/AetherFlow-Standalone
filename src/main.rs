use aetherflow_headless::document::Document;
use aetherflow_headless::{error, evaluate, export, render, storage, Result};
use std::{env, ffi::OsString, path::Path};

fn cli_arguments_without_plugin_policy(args: Vec<OsString>) -> Result<Vec<String>> {
    args.into_iter()
        .filter(|argument| {
            !matches!(
                argument.to_str(),
                Some("--plugin-sandbox=required" | "--plugin-sandbox=legacy")
            )
        })
        .map(|argument| {
            argument.into_string().map_err(|_| {
                error(
                    "USAGE",
                    "arguments",
                    "command-line arguments must be valid UTF-8",
                )
            })
        })
        .collect()
}

fn open_render_document(path: &Path) -> Result<Document> {
    let mut document = storage::open(path)?;
    if let Some(migrated) =
        aetherflow_headless::workflows::reconcile_graph_output_instances_for_open(&document)
            .map_err(|message| error("INVALID_WORKFLOW_BRIDGE", "project", &message))?
    {
        document = migrated;
    }
    Ok(document)
}

fn run() -> Result<()> {
    aetherflow_headless::app_profile::validate_startup()
        .map_err(|e| error("INVALID_TEST_PROFILE", "profile", &e))?;
    aetherflow_headless::plugin_api::initialize_plugin_execution_policy_for_process(
        &env::args_os().collect::<Vec<_>>(),
    )
    .map_err(|e| error("PLUGIN_CONFIGURATION", "policy", &e.to_string()))?;
    aetherflow_headless::plugin_api::configure_external_effects_from_user_preferences()
        .map_err(|e| error("PLUGIN_CONFIGURATION", "effects", &e.to_string()))?;
    let args = cli_arguments_without_plugin_policy(env::args_os().collect())?;
    if args.len() != 7
        || !["render", "sequence"].contains(&args[1].as_str())
        || args[3] != "--frames"
        || args[5] != "--output"
    {
        return Err(error(
            "USAGE",
            "arguments",
            "afs render PROJECT --frames 0,6,12,23 --output DIRECTORY; or afs sequence PROJECT --frames FIRST:LAST --output NEW_DIRECTORY",
        ));
    }
    let mut doc = open_render_document(Path::new(&args[2]))?;
    aetherflow_headless::provenance::attach(&mut doc, Path::new(&args[2]), true);
    if args[1] == "sequence" {
        let (first, last) = args[4]
            .split_once(':')
            .ok_or_else(|| error("INVALID_RANGE", "frames", "expected FIRST:LAST inclusive"))?;
        let parse = |s: &str| {
            s.parse::<i64>()
                .map_err(|_| error("INVALID_RANGE", "frames", "expected integer"))
        };
        let report = aetherflow_headless::export::sequence(
            &doc,
            0,
            Path::new(&args[6]),
            parse(first)?,
            parse(last)?,
            &std::sync::atomic::AtomicBool::new(false),
            |_| {},
        )?;
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        return Ok(());
    }
    let frames: Vec<i64> = args[4]
        .split(',')
        .map(|s| {
            s.parse()
                .map_err(|_| error("INVALID_FRAME", "frames", "expected integer frames"))
        })
        .collect::<Result<_>>()?;
    if frames.len() > 256 || frames.is_empty() {
        return Err(error("LIMIT_EXCEEDED", "frames", "expected 1..256 frames"));
    }
    let out = Path::new(&args[6]);
    std::fs::create_dir_all(out).map_err(|e| error("IO_ERROR", "output", &e.to_string()))?;
    // Validate all times first; an invalid requested frame writes no output frames.
    for n in &frames {
        let t = aetherflow_headless::evaluate::frame_time(doc.composition(), *n)?;
        if !t.compare(doc.composition().duration).is_lt() {
            return Err(error(
                "TIME_OUT_OF_RANGE",
                "frame",
                "frame outside composition",
            ));
        }
    }
    for n in frames {
        aetherflow_headless::provenance::update_range(&mut doc,n,n);
        aetherflow_headless::roto::preflight(&doc, n, n)?;
        let time = evaluate::frame_time(doc.composition(), n)?;
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let frame = render::at_time_gpu_cancelable(&doc, time, &|| false)?;
        let target = out.join(format!("frame-{n:04}.png"));
        storage::atomic_write(
            &target,
            &export::gpu_image_bytes(
                &frame,
                export::ImageFormat::Png8,
                aetherflow_headless::provenance::get(&doc).as_ref(),
                &cancelled,
            )?,
            storage::Fault::None,
        )?;
        let report = serde_json::to_vec_pretty(&serde_json::json!({
            "width": frame.width(),
            "height": frame.height(),
            "time": frame.time(),
            "role": frame.role(),
            "depth": frame.depth(),
            "hdr": frame.hdr(),
        }))
        .map_err(|e| error("REPORT_ERROR", "frame metadata", &e.to_string()))?;
        storage::atomic_write(
            &out.join(format!("frame-{n:04}.json")),
            &report,
            storage::Fault::None,
        )?;
        println!("{}", target.display());
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{}", serde_json::to_string(&e).unwrap());
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{cli_arguments_without_plugin_policy, open_render_document};
    use aetherflow_headless::storage;
    use std::ffi::OsString;

    #[test]
    #[ignore = "native GPU gate: headless CLI loading must render a legacy graph-output instance at its saved transform"]
    fn cli_open_reconciles_legacy_instance_for_gpu_render_without_rewriting_project() {
        use aetherflow_headless::{
            document::{ProjectItem, Time},
            editor, render, workflows as wf,
        };

        let mut doc = editor::blank();
        let target_composition = doc.composition().id.clone();
        {
            let target = doc.composition_mut();
            target.width = 16;
            target.height = 16;
            target.layers.clear();
            target.layer_order.clear();
        }
        let green_id = "cli-migration-green".to_string();
        let blue_id = "cli-migration-blue".to_string();
        for (id, color) in [
            (green_id.clone(), [0., 1., 0., 1.]),
            (blue_id.clone(), [0., 0., 1., 1.]),
        ] {
            doc.assets.push(ProjectItem {
                primitive: None,
                path_geometry: None,
                id: id.clone(),
                name: id.clone(),
                kind: "solid".into(),
                size: [4., 4.],
                color_linear: color,
                shape: None,
                path: None,
                duration: None,
            });
        }
        editor::feature(&mut doc, "project-items.v1");
        let mut workflow = wf::new_workflow("cli-open-migration", "CLI Open Migration");
        workflow.width = 16;
        workflow.height = 16;
        workflow.frames = 1;
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        let mut first = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut first, &green_id).unwrap();
        let first_id = first.id.clone();
        workflow.nodes.push(first);
        let mut second = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut second, &blue_id).unwrap();
        let second_id = second.id.clone();
        workflow.nodes.push(second);
        let composite = wf::new_node(&workflow, "composite");
        let composite_id = composite.id.clone();
        workflow.nodes.push(composite);
        wf::connect_in_document(
            &doc,
            &mut workflow,
            &composite_id,
            0,
            Some(wf::Link {
                node: first_id,
                port: "Layer".into(),
            }),
        )
        .unwrap();
        wf::connect_in_document(
            &doc,
            &mut workflow,
            &composite_id,
            1,
            Some(wf::Link {
                node: second_id,
                port: "Layer".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        doc = wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &composite_id, "Image")
            .unwrap();
        let mut legacy_book = wf::read(&doc).unwrap();
        legacy_book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == composite_id)
            .unwrap()
            .instance
            .offset = [3., 0.];
        doc.extensions
            .insert(wf::EXT.into(), serde_json::to_value(legacy_book).unwrap());

        let path =
            std::env::temp_dir().join(format!("afs-cli-open-migration-{}.afp", std::process::id()));
        let bytes = storage::project_bytes(&doc, &path).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let loaded = open_render_document(&path).unwrap();
        let bridge = wf::timeline_bridges(&loaded).unwrap().bridges.remove(0);
        let wrapper = loaded
            .compositions
            .iter()
            .find(|composition| {
                Some(composition.id.as_str()) == bridge.instance_composition.as_deref()
            })
            .unwrap();
        let inner = wrapper
            .layers
            .iter()
            .find(|layer| Some(layer.id.as_str()) == bridge.instance_layer.as_deref())
            .unwrap();
        assert_eq!(inner.position[0], 3.);
        let frame = render::at_time_gpu_cancelable(&loaded, Time::new(0, 1).unwrap(), &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let alpha_at = |x: usize, y: usize| frame.pixels[y * frame.width as usize + x][3];
        assert!(
            alpha_at(11, 6) > 0.99,
            "translated composite appears at the expected pixel"
        );
        assert!(
            alpha_at(8, 6) < 0.01,
            "old location is clear after translation"
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn strict_policy_argument_is_removed_without_shifting_cli_project_position() {
        let args = [
            "afs",
            "--plugin-sandbox=required",
            "render",
            "project.afp",
            "--frames",
            "0,12",
            "--output",
            "out",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        assert_eq!(
            cli_arguments_without_plugin_policy(args).unwrap(),
            [
                "afs",
                "render",
                "project.afp",
                "--frames",
                "0,12",
                "--output",
                "out"
            ]
        );
    }

    #[test]
    fn legacy_policy_argument_is_removed_but_other_arguments_are_preserved() {
        let args = ["afs", "--plugin-sandbox=legacy", "sequence", "project.afp"]
            .into_iter()
            .map(OsString::from)
            .collect();
        assert_eq!(
            cli_arguments_without_plugin_policy(args).unwrap(),
            ["afs", "sequence", "project.afp"]
        );
    }
}
