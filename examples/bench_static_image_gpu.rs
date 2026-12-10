use aetherflow_headless::{
    document::{Document, Time},
    gpu_display, gpu_media, gpu_output, media, render,
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

fn scaled_document(
    root: &Path,
    width: u32,
    height: u32,
) -> Result<Document, Box<dyn std::error::Error>> {
    let mut doc: Document =
        serde_json::from_slice(&std::fs::read(root.join("examples/media-playground.json"))?)?;
    doc.active_composition = Some("main".into());
    doc.assets.retain(|asset| asset.id == "gradient");
    let image_path = root.join("examples/media/Gradient.png");
    doc.assets[0].path = Some(image_path.to_string_lossy().into_owned());
    doc.compositions
        .retain(|composition| composition.id == "main");
    let comp = doc.composition_mut();
    let sx = width as f64 / comp.width as f64;
    let sy = height as f64 / comp.height as f64;
    comp.width = width;
    comp.height = height;
    comp.layer_order
        .retain(|id| id == "background" || id == "picture");
    comp.layers
        .retain(|layer| layer.id == "background" || layer.id == "picture");
    for layer in &mut comp.layers {
        layer.position[0] *= sx;
        layer.position[1] *= sy;
        layer.size[0] *= sx;
        layer.size[1] *= sy;
    }
    if u64::from(width) * u64::from(height) > aetherflow_headless::document::MAX_PIXELS as u64 {
        aetherflow_headless::editor::feature(&mut doc, "gpu-large-canvas.v1");
    }
    doc.validate()?;
    Ok(doc)
}

fn time_for(frame: i64, fps: Time) -> Result<Time, Box<dyn std::error::Error>> {
    Ok(Time::new(frame * fps.den, fps.num)?)
}

fn encode_png(bytes: &[u8], width: u32, height: u32) -> Result<usize, Box<dyn std::error::Error>> {
    let mut encoded = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut encoded, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(bytes)?;
    }
    Ok(encoded.len())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let image_path = root.join("examples/media/Gradient.png");
    let context_start = Instant::now();
    aetherflow_headless::gpu_context::shared().map_err(std::io::Error::other)?;
    let gpu_context_initialization_ms = context_start.elapsed().as_secs_f64() * 1000.0;
    let mut variants = Vec::new();
    for (label, width, height) in [
        ("project", 1280, 720),
        ("hd", 1920, 1080),
        ("uhd", 3840, 2160),
    ] {
        let doc = scaled_document(root, width, height)?;
        let fps = doc.composition().fps;

        media::purge_caches();
        let decode_start = Instant::now();
        let (decoded, source_key) = media::decode_gpu_source_with_key(&image_path)?;
        let cold_decode_ms = decode_start.elapsed().as_secs_f64() * 1000.0;

        gpu_media::purge();
        let t0 = time_for(0, fps)?;
        let upload_start = Instant::now();
        let first_upload = gpu_media::upload_static_decoded_cached(
            &source_key,
            &decoded,
            decoded.width,
            decoded.height,
            t0,
            8,
            false,
        )?;
        let cold_upload_ms = upload_start.elapsed().as_secs_f64() * 1000.0;
        let warm_start = Instant::now();
        let retimed = gpu_media::upload_static_decoded_cached(
            &source_key,
            &decoded,
            decoded.width,
            decoded.height,
            time_for(1, fps)?,
            8,
            false,
        )?;
        let warm_upload_ms = warm_start.elapsed().as_secs_f64() * 1000.0;
        if first_upload.time() != t0 || retimed.time() != time_for(1, fps)? {
            return Err("cached static frame time metadata did not follow the request".into());
        }

        // Exercise the production document renderer from a cold GPU cache.
        gpu_media::purge();
        let cold_render_start = Instant::now();
        let cold_frame = render::at_time_gpu_cancelable(&doc, t0, &|| false)?;
        cold_frame.wait_for_gpu_completion()?;
        let cold_render_ms = cold_render_start.elapsed().as_secs_f64() * 1000.0;

        let mut samples = Vec::new();
        let mut png_bytes = 0usize;
        for frame_index in 0..13_i64 {
            let time = time_for(frame_index, fps)?;
            let start = Instant::now();
            let frame = render::at_time_gpu_cancelable(&doc, time, &|| false)?;
            frame.wait_for_gpu_completion()?;
            let render_ms = start.elapsed().as_secs_f64() * 1000.0;

            let display_start = Instant::now();
            let display = gpu_display::prepare(&frame, None, &|| false)?;
            let display_ms = display_start.elapsed().as_secs_f64() * 1000.0;

            let pack_start = Instant::now();
            let packed = gpu_output::pack_rgba(
                &frame,
                gpu_output::OutputOptions {
                    format: gpu_output::OutputFormat::Rgba8,
                    byte_order: gpu_output::ByteOrder::LittleEndian,
                    transfer: gpu_output::TransferEncoding::Srgb,
                    alpha: gpu_output::AlphaMode::Straight,
                    alpha_zero_rgb: gpu_output::AlphaZeroRgb::Zero,
                },
                &std::sync::atomic::AtomicBool::new(false),
            )?;
            let pack_ms = pack_start.elapsed().as_secs_f64() * 1000.0;

            let codec_start = Instant::now();
            png_bytes = encode_png(&packed.bytes, width, height)?;
            let png_encode_ms = codec_start.elapsed().as_secs_f64() * 1000.0;
            if display.width() != width || display.height() != height {
                return Err("display output dimensions changed".into());
            }
            samples.push(json!({
                "frame":frame_index,
                "renderAndCompletionWallMs":render_ms,
                "displayDispatchWallMs":display_ms,
                "packAndReadbackWallMs":pack_ms,
                "pngEncodeWallMs":png_encode_ms,
            }));
        }

        variants.push(json!({
            "variant":label,
            "dimensions":[width,height],
            "sourcePath":image_path.display().to_string(),
            "sourceIdentity":source_key,
            "sourcePixels":[decoded.width,decoded.height],
            "coldDecodeMs":cold_decode_ms,
            "coldStaticTextureUploadMs":cold_upload_ms,
            "warmStaticTextureReuseMs":warm_upload_ms,
            "coldDocumentRenderIncludingSourceUploadMs":cold_render_ms,
            "repeatedFrameSamples":samples,
            "encodedPngBytes":png_bytes,
            "residentOutputBytesLowerBound":u64::from(width)*u64::from(height)*16,
            "wholeRenderPeakResidency":"not instrumented",
            "gpuTimestamps":"not instrumented",
        }));
    }

    let out_root = root.join("out/perf-audit-2026-10-07/static-image-reuse");
    std::fs::create_dir_all(&out_root)?;
    let run_id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let run_dir: PathBuf = out_root.join(format!("run-{}-{run_id}", std::process::id()));
    std::fs::create_dir(&run_dir)?;
    let report = json!({
        "status":"pass",
        "benchmark":"still-image static GPU texture reuse across 13 timeline frames",
        "packagePolicy":"in-process native renderer; not a packaged-app strict-policy measurement",
        "sourceDocument":"examples/media-playground.json filtered to background + still image",
        "sourceImage":"examples/media/Gradient.png",
        "gpuContextInitializationMs":gpu_context_initialization_ms,
        "variants":variants,
    });
    let report_bytes = serde_json::to_vec_pretty(&report)?;
    std::fs::write(run_dir.join("report.json"), &report_bytes)?;
    std::fs::write(
        run_dir.join("provenance.txt"),
        format!(
            "benchmark=bench_static_image_gpu\nexample={}\nsource_image={}\nreport=report.json\n",
            root.join("examples/bench_static_image_gpu.rs").display(),
            image_path.display(),
        ),
    )?;
    println!(
        "report_path={}\n{}",
        run_dir.join("report.json").display(),
        String::from_utf8(report_bytes)?
    );
    Ok(())
}
