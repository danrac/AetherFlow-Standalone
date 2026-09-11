//! Streaming PNG sequence export from an immutable document snapshot.
use crate::{document::Document, error, evaluate, render, storage, Result};
use serde::Serialize;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
pub const MAX_EXPORT_FRAMES: i64 = 3600;
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub format: &'static str,
    pub status: String,
    pub first_frame: i64,
    pub last_frame: i64,
    pub completed_frames: i64,
    pub fps: crate::document::Time,
    pub width: u32,
    pub height: u32,
    pub source_revision: u64,
    pub error: Option<String>,
}
pub fn validate_range(doc: &Document, first: i64, last: i64) -> Result<()> {
    doc.validate()?;
    let count = evaluate::frame_count(doc.composition())?;
    if first < 0 || last < first || last >= count || last - first >= MAX_EXPORT_FRAMES {
        return Err(error(
            "INVALID_RANGE",
            "export",
            "choose 1..3600 frames within the composition (inclusive range)",
        ));
    }
    evaluate::frame_time(doc.composition(), last)?;
    Ok(())
}
fn manifest(path: &Path, report: &Report) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(report)
        .map_err(|e| error("REPORT_ERROR", "export", &e.to_string()))?;
    storage::atomic_write(&path.join("manifest.json"), &bytes, storage::Fault::None)
}
/// Destination must not exist. One image is held at a time. Cancellation is checked
/// before rendering and before writing, and partial output is explicitly marked.
pub fn sequence(
    doc: &Document,
    revision: u64,
    destination: &Path,
    first: i64,
    last: i64,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(i64),
) -> Result<Report> {
    validate_range(doc, first, last)?;
    std::fs::create_dir(destination)
        .map_err(|e| error("IO_ERROR", "export directory", &e.to_string()))?;
    let c = doc.composition();
    let mut report = Report {
        format: "aetherflow.png-sequence.v1",
        status: "running".into(),
        first_frame: first,
        last_frame: last,
        completed_frames: 0,
        fps: c.fps,
        width: c.width,
        height: c.height,
        source_revision: revision,
        error: None,
    };
    let result: Result<()> = (|| {
        manifest(destination, &report)?;
        let staged = storage::stage_media(doc, destination, cancelled)?;
        let doc = &staged;
        storage::atomic_write(
            &destination.join("Source.aetherflow.json"),
            &storage::portable(doc, &destination.join("Source.aetherflow.json")).serialize()?,
            storage::Fault::None,
        )?;
        for frame in first..=last {
            if cancelled.load(Ordering::Acquire) {
                break;
            }
            let image = render::at_frame(doc, frame)?;
            let bytes = render::png_bytes(&image)?;
            if cancelled.load(Ordering::Acquire) {
                break;
            }
            storage::atomic_write(
                &destination.join(format!("frame-{frame:06}.png")),
                &bytes,
                storage::Fault::None,
            )?;
            report.completed_frames += 1;
            progress(report.completed_frames);
        }
        Ok(())
    })();
    let result = match result {
        Err(e) if e.code == "CANCELLED" => Ok(()),
        other => other,
    };
    report.status = if result.is_err() {
        "failed"
    } else if report.completed_frames == last - first + 1 {
        "complete"
    } else {
        "cancelled"
    }
    .into();
    if let Err(ref e) = result {
        report.error = Some(format!("{e}"));
    }
    let finalized = manifest(destination, &report);
    result?;
    finalized?;
    Ok(report)
}
