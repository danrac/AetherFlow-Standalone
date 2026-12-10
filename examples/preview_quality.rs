//! Actual mesh-GPU preview resolution and timing evidence. No external footage.
use aetherflow_headless::{document::Time, editor, gpu_scene, primitives, render};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut d = editor::blank();
    d.composition_mut().width = 1920;
    d.composition_mut().height = 1080;
    d.composition_mut().layers[0].size = [1920., 1080.];
    let (d, _) = primitives::add(&d, "cube")?;
    let before = d.clone();
    let t = Time::new(0, 1)?;
    let mut rows = vec![];
    std::fs::create_dir_all("out/gpu/preview-quality")?;
    for q in [1u32, 2, 4] {
        let size = [1920 / q, 1080 / q];
        let mut timings = vec![];
        for n in 0..4 {
            gpu_scene::take_used();
            let start = std::time::Instant::now();
            let im = if q == 1 {
                render::at_time(&d, t)?
            } else {
                render::viewport(&d, t, [0.; 2], 1. / q as f64, size)?
            };
            let ms = start.elapsed().as_secs_f64() * 1000.;
            assert!(gpu_scene::take_used(), "Metal mesh processing NOT RUN");
            assert_eq!([im.width, im.height], size);
            assert!(im.pixels.iter().flatten().all(|v| v.is_finite()));
            if n > 0 {
                timings.push(ms);
            }
            if n == 3 {
                image::save_buffer(
                    format!("out/gpu/preview-quality/{q}.png"),
                    &render::rgba8(&im),
                    im.width,
                    im.height,
                    image::ColorType::Rgba8,
                )?;
            }
            if n == 0 {
                rows.push(serde_json::json!({"divisor":q,"dimensions":size,"firstCompletedMs":ms}));
            }
        }
        timings.sort_by(f64::total_cmp);
        let row = rows.last_mut().unwrap();
        row["warmMedianMs"] = serde_json::json!(timings[1]);
        row["warmSamplesMs"] = serde_json::json!(timings);
    }
    assert_eq!(d, before);
    let report = serde_json::json!({"status":"pass","fixture":"single native cube, 1920x1080, 4 coverage samples","backend":"actual GPU mesh plus CPU compositing and readback","timingIncludes":"scene setup, GPU submission/completion, readback, CPU composition; excludes texture display, PNG and decode","4k":"NOT RUN: current document pixel limit is 2073600","cases":rows});
    std::fs::write(
        "out/gpu/preview-quality/report.json",
        serde_json::to_vec_pretty(&report)?,
    )?;
    println!("{report}");
    Ok(())
}
