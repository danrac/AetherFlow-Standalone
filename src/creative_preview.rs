//! Native GPU temporal contact sheets. CPU work is PNG codec and temporary file I/O.
use crate::{capabilities::dispatch::PreviewRequest, error, Result};
use serde_json::{json, Value};
use std::{io::Write, path::PathBuf, sync::atomic::AtomicBool};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
pub(crate) fn contact_sheet(
    request: &PreviewRequest,
    frames: &[i64],
    columns: u32,
    cancel: &AtomicBool,
) -> Result<(crate::gpu_frame::GpuFrame, Value)> {
    if !(1..=8).contains(&frames.len())
        || !(1..=4).contains(&columns)
        || columns as usize > frames.len()
    {
        return Err(error(
            "INVALID_ARGUMENTS",
            "contactSheet",
            "Use 1..8 samples and 1..4 columns, no more columns than samples",
        ));
    }
    request.reserve_additional_samples(frames.len() - 1)?;
    let root = std::env::temp_dir()
        .canonicalize()
        .map_err(|e| error("IO_ERROR", "contactSheet", &e.to_string()))?
        .join(format!("aetherflow-contact-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).map_err(|e| error("IO_ERROR", "contactSheet", &e.to_string()))?;
    let scratch = Scratch(root);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&scratch.0, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| error("IO_ERROR", "contactSheet", &e.to_string()))?;
    }
    let mut doc = crate::editor::blank();
    doc.assets.clear();
    doc.extensions.clear();
    let mut comp = doc.composition().clone();
    comp.id = "contact-sheet".into();
    comp.name = "Temporal contact sheet".into();
    comp.layers.clear();
    comp.layer_order.clear();
    comp.duration = crate::document::Time { num: 1, den: 1 };
    let mut cells = Vec::new();
    let mut cell_size = None;
    for (index, frame) in frames.iter().enumerate() {
        let gpu = request.render_frame(*frame, cancel)?;
        let size = (gpu.width(), gpu.height());
        if let Some(previous) = cell_size {
            if previous != size {
                return Err(error(
                    "RENDER_FAILED",
                    "contactSheet",
                    "Sample dimensions changed",
                ));
            }
        } else {
            cell_size = Some(size);
            comp.width = size.0 * columns;
            comp.height = size.1 * (frames.len() as u32).div_ceil(columns);
            if comp.width as usize * comp.height as usize > crate::document::MAX_PIXELS {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "contactSheet",
                    "Sheet exceeds 2073600 pixels; request a larger native preview divisor",
                ));
            }
        }
        let bytes =
            crate::export::gpu_image_bytes_profile_tone(&gpu,crate::export::ImageFormat::Png8,crate::color_finishing::OutputProfile::Legacy,request.tone_mapping(),None,cancel)?;
        let path = scratch.0.join(format!("cell-{index}.png"));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|e| error("IO_ERROR", "contactSheet", &e.to_string()))?;
        let id = format!("sample-{index}");
        let position = [
            (index as u32 % columns * size.0) as f64,
            (index as u32 / columns * size.1) as f64,
        ];
        doc.assets.push(crate::document::ProjectItem {
            id: id.clone(),
            name: format!("Frame {frame}"),
            kind: "image".into(),
            path: Some(path.to_string_lossy().into_owned()),
            size: [size.0 as f64, size.1 as f64],
            color_linear: [1.; 4],
            duration: None,
            primitive: None,
            path_geometry: None,
            shape: None,
        });
        let mut layer = crate::creative::solid(
            format!("cell-{index}"),
            format!("Frame {frame}"),
            [size.0 as f64, size.1 as f64],
            position,
            [1.; 4],
            None,
        );
        layer.source = Some(id);
        comp.layer_order.push(layer.id.clone());
        comp.layers.push(layer);
        cells.push(json!({"frame":frame,"column":index as u32%columns,"row":index as u32/columns,"boundsXYWH":[position[0],position[1],size.0 as f64,size.1 as f64],"pngSha256":crate::creative_knowledge::content_sha256(&bytes)}));
    }
    doc.active_composition = Some(comp.id.clone());
    doc.compositions = vec![comp];
    crate::editor::feature(&mut doc, "project-items.v1");
    crate::editor::feature(&mut doc, "media-sources.v1");
    // creative::solid uses centered anchors even for unscaled contact-sheet cells.
    crate::editor::feature(&mut doc, "transform-2d.v1");
    doc.validate()?;
    let started = std::time::Instant::now();
    let sheet = crate::render::at_time_gpu_cancelable(
        &doc,
        crate::document::Time { num: 0, den: 1 },
        &|| request.is_cancelled(cancel),
    )?;
    let (session, revision, preview) = request.provenance();
    Ok((
        sheet,
        json!({"sessionId":session,"compositionId":request.composition_id(),"revision":revision,"previewId":preview,"cells":cells,"columns":columns,"cellSize":cell_size,"compositeGpuWallMs":started.elapsed().as_secs_f64()*1000.,"analysis":"Native GPU composite of exact sampled frames; PNG codec/file staging/readback use CPU. Empty cells are transparent. No continuous temporal certification."}),
    ))
}
