//! Release-mode resident GPU vector coverage benchmark. This measures elapsed
//! wall time through a queue fence, not device timestamp duration.

use aetherflow_headless::{
    document::{Shape, Time},
    gpu_frame::GpuFrame,
    gpu_vector,
    render::{Image, ImageRole},
};
use std::time::Instant;

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (width, height) = (4096, 2160);
    let source = Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(0, 24)?,
        pixels: vec![[0.1, 0.2, 0.3, 1.0]; width as usize * height as usize],
    };
    let template = GpuFrame::upload_image(&source, 32, false)?;
    let shape = Shape {
        kind: "ellipse".into(),
        points: vec![[80.0, 80.0], [4016.0, 2080.0]],
    };
    let transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    // Warm the pipeline cache and GPU allocator before collecting samples.
    let (warm, _) = gpu_vector::shape_coverage_profiled(&template, &shape, transform, &|| false)?;
    warm.wait_for_gpu_completion()?;
    drop(warm);

    let mut elapsed = Vec::with_capacity(10);
    let mut geometry = Vec::with_capacity(10);
    let mut upload = Vec::with_capacity(10);
    let mut dispatch = Vec::with_capacity(10);
    let mut fence = Vec::with_capacity(10);
    let mut latest = None;
    for sample in 0..10 {
        let start = Instant::now();
        let (frame, report) =
            gpu_vector::shape_coverage_profiled(&template, &shape, transform, &|| false)?;
        frame.wait_for_gpu_completion()?;
        let total_ms = start.elapsed().as_secs_f64() * 1000.0;
        elapsed.push(total_ms);
        geometry.push(report.geometry_prepare_ms);
        upload.push(report.geometry_upload_ms);
        dispatch.push(report.dispatch_submit_ms);
        fence.push(report.completion_wait_ms);
        println!(
            "sample={sample} total_wall_ms={total_ms:.3} geometry_cpu_ms={:.3} geometry_upload_ms={:.3} dispatch_submit_wall_ms={:.3} internal_fence_wait_ms={:.3} tiles={} geometry_uploads={} geometry_bytes={} scratch_allocations={} scratch_bytes={} output_bytes={} peak_texture_bytes={}",
            report.geometry_prepare_ms,
            report.geometry_upload_ms,
            report.dispatch_submit_ms,
            report.completion_wait_ms,
            report.tile_count,
            report.geometry_upload_count,
            report.geometry_upload_bytes,
            report.scratch_texture_allocations,
            report.scratch_bytes,
            report.output_bytes,
            report.peak_resident_texture_bytes,
        );
        latest = Some(frame);
    }
    println!(
        "warm_samples=10 median_total_wall_ms={:.3} median_geometry_cpu_ms={:.3} median_geometry_upload_ms={:.3} median_dispatch_submit_wall_ms={:.3} median_internal_fence_wait_ms={:.3}",
        median(&mut elapsed),
        median(&mut geometry),
        median(&mut upload),
        median(&mut dispatch),
        median(&mut fence),
    );
    // Any readback is deliberately outside the timed loop and only proves that
    // the last output is non-vacuous.
    let output = latest.expect("ten warm samples ran").readback_image()?;
    let center = output.pixels[(1080 * width + 2048) as usize][3];
    let corner = output.pixels[0][3];
    if center < 0.99 || corner != 0.0 {
        return Err(format!("coverage sanity failed: center={center}, corner={corner}").into());
    }
    Ok(())
}
