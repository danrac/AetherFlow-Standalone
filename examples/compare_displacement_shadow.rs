//! Compare the CPU reference and accelerated scene paths for the shadow demo.
use aetherflow_headless::{document::Time, gpu_scene, render, scene3d, storage};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let project = std::env::args().nth(1).unwrap_or_else(|| {
        "out/prototype/displacement-demo/displacement-shadow-composition.afp".into()
    });
    let output = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "out/prototype/displacement-demo/displacement-shadow-gpu.png".into());
    let document = storage::open(Path::new(&project))?;
    let time = Time::new(0, 1)?;
    let layers = document
        .composition()
        .layers
        .iter()
        .filter(|layer| layer.scene_3d && layer.light.is_none() && layer.camera.is_none())
        .collect::<Vec<_>>();
    let count = (document.composition().width * document.composition().height) as usize;
    let mut cpu = vec![[0.; 4]; count];
    let mut gpu = vec![[0.; 4]; count];
    scene3d::composite_cpu(&document, &layers, time, &mut cpu, 0)?;
    gpu_scene::take_used();
    scene3d::composite(&document, &layers, time, &mut gpu, 0)?;
    let used_gpu = gpu_scene::take_used();
    let mut max_error = 0f32;
    let mut mean = 0f64;
    for (a, b) in cpu.iter().flatten().zip(gpu.iter().flatten()) {
        let error = (a - b).abs();
        max_error = max_error.max(error / a.abs().max(b.abs()).max(1.));
        mean += error as f64;
    }
    mean /= (count * 4) as f64;
    std::fs::write(
        output,
        render::png_bytes(&render::Image {
            role: render::ImageRole::Color,
            width: document.composition().width,
            height: document.composition().height,
            time,
            pixels: gpu,
        })?,
    )?;
    println!(
        "GPU used: {used_gpu}; maximum normalized error: {max_error}; mean absolute error: {mean}"
    );
    Ok(())
}
