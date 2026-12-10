//! Actual GPU evidence for world-space modifier geometry, with CPU agreement.
use aetherflow_headless::{
    document::{Document, Time},
    gpu_scene, modifiers, scene3d,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::parse(include_bytes!("modifier-stack-3d.json"))?;
    let mut reports = Vec::new();
    for source_edit in [false, true] {
        let mut doc = doc.clone();
        if source_edit {
            let item = doc
                .assets
                .iter()
                .find(|a| a.primitive.is_some())
                .unwrap()
                .clone();
            let mut primitive = item.primitive.unwrap();
            primitive.source = Some(aetherflow_headless::primitives::SourceSettings {
                scale: [0.7, 1.4, 0.8],
                color: [0.2, 0.8, 0.3],
            });
            doc =
                aetherflow_headless::primitives::edit_source(&doc, &item.id, item.name, primitive)?;
        }
        for frame in [0, 24, 71] {
            let time = Time::new(frame, 24)?;
            let expanded = modifiers::expand(&doc, time)?;
            let c = expanded.composition();
            let layers: Vec<_> = c.layers.iter().filter(|l| l.scene_3d).collect();
            let mut cpu = vec![[0.; 4]; c.width as usize * c.height as usize];
            scene3d::composite_cpu(&expanded, &layers, time, &mut cpu, 0)?;
            let mut gpu = vec![[0.; 4]; cpu.len()];
            gpu_scene::take_used();
            scene3d::composite(&expanded, &layers, time, &mut gpu, 0)?;
            assert!(
                gpu_scene::take_used(),
                "GPU NOT RUN: {:?}",
                gpu_scene::last_error()
            );
            let mut max = 0f32;
            let mut sum = 0f64;
            let mut coverage = 0;
            for (a, b) in cpu.iter().zip(&gpu) {
                if (a[3] == 0.) != (b[3] == 0.) {
                    coverage += 1;
                    continue;
                }
                for i in 0..4 {
                    let delta = (a[i] - b[i]).abs();
                    max = max.max(delta);
                    sum += delta as f64;
                }
            }
            let mean = sum / (cpu.len() * 4) as f64;
            assert!(
                coverage as f64 / cpu.len() as f64 <= 0.001 && max <= 0.002 && mean <= 0.00005,
                "frame {frame}: coverage={coverage} max={max} mean={mean}"
            );
            assert!(gpu.iter().filter(|p| p[3] > 0.).count() > 1000);
            reports.push(serde_json::json!({"sourceEdit":source_edit,"frame":frame,"instances":layers.len(),"maxError":max,"meanError":mean,"coverageMismatches":coverage}));
        }
    }
    gpu_scene::take_used();
    let zoom = aetherflow_headless::render::viewport(
        &doc,
        Time::new(1, 1)?,
        [50., 30.],
        2.5,
        [1200, 800],
    )?;
    assert!(gpu_scene::take_used(), "Zoomed viewport GPU NOT RUN");
    std::fs::create_dir_all("out/gpu")?;
    image::save_buffer(
        "out/gpu/modifiers3d-zoom.png",
        &aetherflow_headless::render::rgba8(&zoom),
        zoom.width,
        zoom.height,
        image::ColorType::Rgba8,
    )?;
    println!("{}", serde_json::json!({"status":"pass","frames":reports}));
    Ok(())
}
