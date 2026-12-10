//! Deterministic headless measurement for cooperative CPU preview cancellation.
//! Run with `sh tools/cargo.sh run --offline --locked --example render_cancel_review`.
use aetherflow_headless::{document::Time, editor, render};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

fn main() -> Result<(), String> {
    let mut doc = editor::demo();
    let composition = doc.composition_mut();
    composition.width = 1920;
    composition.height = 1080;
    for layer in &mut composition.layers {
        if layer.id == "solid-blue" {
            layer.size = [1920., 1080.];
        }
    }
    for item in &mut doc.assets {
        if item.id == "solid-1" {
            item.size = [1920., 1080.];
        }
    }
    doc.validate().map_err(|error| error.to_string())?;

    let canceled = Arc::new(AtomicBool::new(false));
    let checks = Arc::new(AtomicUsize::new(0));
    let worker_canceled = canceled.clone();
    let worker_checks = checks.clone();
    let worker_doc = doc.clone();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let cancel_frame = Time::new(1, 4).map_err(|error| error.to_string())?;
    let worker = thread::spawn(move || {
        let _ = ready_tx.send(());
        let started = Instant::now();
        let result = render::at_time_cancelable(&worker_doc, cancel_frame, &|| {
            worker_checks.fetch_add(1, Ordering::Relaxed);
            worker_canceled.load(Ordering::Acquire)
        });
        (started.elapsed(), result)
    });
    ready_rx
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| "renderer did not start".to_owned())?;
    let checkpoint_deadline = Instant::now() + Duration::from_secs(5);
    while checks.load(Ordering::Relaxed) < 5 && Instant::now() < checkpoint_deadline {
        thread::yield_now();
    }
    if checks.load(Ordering::Relaxed) < 5 {
        canceled.store(true, Ordering::Release);
        let _ = worker.join();
        return Err("renderer did not reach the expected CPU checkpoint".into());
    }
    let cancel_requested = Instant::now();
    canceled.store(true, Ordering::Release);
    let (elapsed, result) = worker
        .join()
        .map_err(|_| "renderer thread panicked".to_owned())?;
    let error = result.map(|_| ()).unwrap_err();
    if error.code != "RENDER_SUPERSEDED" {
        return Err(format!("expected superseded result, got {}", error.code));
    }
    let cancellation_latency = cancel_requested.elapsed();

    let latest_time = Time::new(3, 4).map_err(|error| error.to_string())?;
    let expected = render::at_time(&doc, latest_time).map_err(|error| error.to_string())?;
    let newest_started = Instant::now();
    let newest = render::at_time_cancelable(&doc, latest_time, &|| false)
        .map_err(|error| error.to_string())?;
    let newest_latency = newest_started.elapsed();
    if newest.width != expected.width
        || newest.height != expected.height
        || newest.time != expected.time
        || newest.pixels != expected.pixels
    {
        return Err("uncancelled CPU output differs from canonical renderer".into());
    }

    println!(
        "backend=CPU; resolution={}x{}; checkpoint_checks={}; canceled_render_elapsed_ms={:.3}; cancel_to_completion_ms={:.3}; newest_frame_completion_ms={:.3}; pixel_parity=exact",
        doc.composition().width,
        doc.composition().height,
        checks.load(Ordering::Relaxed),
        elapsed.as_secs_f64() * 1000.,
        cancellation_latency.as_secs_f64() * 1000.,
        newest_latency.as_secs_f64() * 1000.,
    );
    Ok(())
}
