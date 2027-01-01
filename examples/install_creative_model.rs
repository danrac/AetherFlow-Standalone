//! Developer/operator entry into the same pinned Runtime Manager installer; no inference.
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let (root, model) = match args.as_slice() {
        [root] => (root, aetherflow_headless::runtime_locations::creative_models::MODEL),
        [root, model] => (root, model.to_str().ok_or("Model identifier must be UTF-8")?),
        _ => return Err("usage: install_creative_model <existing canonical model-library-root> [enrolled model identifier]".into()),
    };
    let report = aetherflow_headless::runtime_locations::creative_models::install_model_at(
        std::path::Path::new(root),
        model,
    )?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    );
    Ok(())
}
