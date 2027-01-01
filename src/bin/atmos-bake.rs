//! Explicit operator-driven cache job. Never rewrites a project.
use aetherflow_headless::{atmos_cache, storage};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().collect::<Vec<_>>();
    if args.len() != 5
        || !matches!(
            args[1].as_str(),
            "bake-state" | "bake-frame" | "rebuild-state" | "rebuild-frame"
        )
    {
        return Err("Usage: atmos-bake bake-state|bake-frame|rebuild-state|rebuild-frame PROJECT FIRST LAST (inclusive). Set AETHERFLOW_ATMOS_CACHE to an absolute directory.".into());
    }
    let root = atmos_cache::root().ok_or("Set AETHERFLOW_ATMOS_CACHE")?;
    let path = std::path::Path::new(&args[2]);
    let doc = storage::open(path)?;
    let start = args[3].parse::<i64>()?;
    let end = args[4].parse::<i64>()?;
    atmos_cache::bake_range(
        &doc,
        &args[1],
        start,
        end,
        &|| root.join("CANCEL").exists(),
        |f| {
            println!(
                "{} {}/{} frame {} · create {}/CANCEL to stop",
                args[1],
                f - start + 1,
                end - start + 1,
                f,
                root.display()
            )
        },
    )?;
    Ok(())
}
