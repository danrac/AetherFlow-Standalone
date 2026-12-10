use aetherflow_headless::{editor, export, render};
use std::{fs, path::PathBuf, sync::atomic::AtomicBool};

struct TestRoot(PathBuf);

impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unique_test_root() -> TestRoot {
    let parent = std::env::temp_dir();
    for nonce in 0u64.. {
        let root = parent.join(format!(
            "aetherflow-gpu-export-{}-{nonce}",
            std::process::id()
        ));
        match fs::create_dir(&root) {
            Ok(()) => return TestRoot(root),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create export test root: {error}"),
        }
    }
    unreachable!()
}

#[test]
#[ignore = "requires native GPU; verifies the strict production export boundary"]
fn production_sequence_export_packs_on_gpu_without_cpu_pixel_paths() {
    let root = unique_test_root();
    let destination = root.0.join("sequence");
    let mut document = editor::blank();
    document.composition_mut().width = 8;
    document.composition_mut().height = 6;
    document.validate().unwrap();

    render::reset_cpu_pixel_path_counters();
    let report = export::sequence_gpu(
        &document,
        7,
        &destination,
        0,
        0,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.status, "complete");
    assert_eq!(report.completed_frames, 1);
    let png = fs::read(destination.join("frame-000000.png")).unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default(),
        "strict GPU export must not call the CPU renderer or pixel encoders"
    );
}
