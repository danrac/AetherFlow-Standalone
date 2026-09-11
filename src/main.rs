use aetherflow_headless::{error, render, storage, Result};
use std::{env, path::Path};
fn run() -> Result<()> {
    let args: Vec<String> = env::args().collect();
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
    let doc = storage::open(Path::new(&args[2]))?;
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
        let image = render::at_frame(&doc, n)?;
        let target = out.join(format!("frame-{n:04}.png"));
        storage::atomic_write(&target, &render::png_bytes(&image)?, storage::Fault::None)?;
        let report = serde_json::to_vec_pretty(&image)
            .map_err(|e| error("REPORT_ERROR", "pixels", &e.to_string()))?;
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
