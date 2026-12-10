//! Explicit native benchmark; includes uploads/readback and no decode or cache playback claims.
use aetherflow_headless::{
    chroma,
    document::Time,
    effects,
    gpu::Gpu,
    render::Image,
    tracking_match::{track_reference, Gray},
};
use std::time::Instant;
fn main() {
    let mut gpu = Gpu::new().expect("Real GPU required");
    let mut results = vec![];
    for (w, h) in [(1920, 1080), (3840, 2160)] {
        let pixels = (0..w * h)
            .map(|i| {
                let x = (i % w) as f32 / w as f32;
                let a = if i % 37 == 0 { 0.3 } else { 1. };
                [x * 0.4 * a, 0.6 * a, 0.03 * a, a]
            })
            .collect();
        let input = Image {
            role: Default::default(),
            width: w,
            height: h,
            time: Time::new(0, 1).unwrap(),
            pixels,
        };
        let mut effect = effects::default_effect("chroma_key");
        effect.params.insert("grow".into(), -2.);
        effect.params.insert("feather".into(), 3.);
        let mut expected = input.clone();
        let start = Instant::now();
        chroma::apply_cpu(&mut expected, &effect);
        let cpu_ms = start.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        let actual = gpu
            .chroma_layers(
                w,
                h,
                input.time,
                [Ok((input.clone(), vec![effect.clone()]))],
            )
            .unwrap();
        let cold_ms = start.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        let warm = gpu
            .chroma_layers(w, h, input.time, [Ok((input, vec![effect]))])
            .unwrap();
        let warm_ms = start.elapsed().as_secs_f64() * 1000.;
        let max = expected
            .pixels
            .iter()
            .flatten()
            .zip(actual.pixels.iter().flatten())
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        assert!(max <= 3e-5, "{max}");
        assert_eq!(actual.pixels.len(), warm.pixels.len());
        results.push(serde_json::json!({"width":w,"height":h,"cpu_ms":cpu_ms,"gpu_cold_total_ms":cold_ms,"gpu_reused_total_ms":warm_ms,"gpu_passes":7,"gpu_persistent_bytes":w as u64*h as u64*16*6+7*128,"upload_bytes":w as u64*h as u64*16,"final_readback_bytes":w as u64*h as u64*16,"max_channel_error":max,"decode":"not included; synthetic f32 input","cached_playback":"not measured","timing":"CPU wall clock including source upload, all GPU passes, completion, readback and materialization; GPU timestamps not enabled"}));
    }
    let im = Gray {
        width: 128,
        height: 128,
        pixels: (0..128 * 128)
            .map(|i| {
                let n = (i as u64).wrapping_mul(2654435761);
                (n % 65535) as f32 / 65535.
            })
            .collect(),
    }
    .pyramid(3);
    let start = Instant::now();
    for _ in 0..20 {
        let _ = track_reference(&im, &im, [64., 64.], [64., 64.], 12, 48, 0.8, 0.025);
    }
    let tracker_ms = start.elapsed().as_secs_f64() * 1000. / 20.;
    let report = serde_json::json!({"hardware":gpu.info,"keyer":results,"tracker_cpu_ms_per_point_frame":tracker_ms,"tracker_settings":"25x25 patch, 97x97 bounded search, three levels with full-resolution verification; decode excluded","ui_input_latency":"NOT RUN","windows":"NOT RUN"});
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
