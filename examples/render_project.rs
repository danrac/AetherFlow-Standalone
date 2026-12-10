//! Render a project composition to a PNG for a quick visual check.
use aetherflow_headless::{evaluate, export, render, roto, storage, workflows};
use std::path::Path;
use std::sync::atomic::AtomicBool;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    aetherflow_headless::app_profile::validate_startup()?;
    let process_args = std::env::args_os().collect::<Vec<_>>();
    aetherflow_headless::plugin_api::initialize_plugin_execution_policy_for_process(&process_args)?;
    aetherflow_headless::plugin_api::configure_external_effects_from_user_preferences()?;
    let args = process_args
        .into_iter()
        .filter(|argument| {
            !matches!(
                argument.to_str(),
                Some("--plugin-sandbox=required" | "--plugin-sandbox=legacy")
            )
        })
        .collect::<Vec<_>>();

    let project = args
        .get(1)
        .map(|value| Path::new(value).to_path_buf())
        .unwrap_or_else(|| "out/prototype/displacement-demo/displacement-composition.afp".into());
    let output = args
        .get(2)
        .map(|value| Path::new(value).to_path_buf())
        .unwrap_or_else(|| "out/prototype/displacement-demo/composition.png".into());

    let mut document = storage::open(&project)?;
    if let Some(migrated) = workflows::reconcile_graph_output_instances_for_open(&document)
        .map_err(|message| {
            aetherflow_headless::error("INVALID_WORKFLOW_BRIDGE", "project", &message)
        })?
    {
        document = migrated;
    }
    let time = evaluate::frame_time(document.composition(), 0)?;
    roto::preflight(&document, 0, 0)?;
    let frame = render::at_time_gpu_cancelable(&document, time, &|| false)?;
    let cancelled = AtomicBool::new(false);
    let png = export::gpu_image_bytes(
        &frame,
        export::ImageFormat::Png8,
        aetherflow_headless::provenance::get(&document).as_ref(),
        &cancelled,
    )?;
    storage::atomic_write(&output, &png, storage::Fault::None)?;
    println!("{}", output.display());
    Ok(())
}
