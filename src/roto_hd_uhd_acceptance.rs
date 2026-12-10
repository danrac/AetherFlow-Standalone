#[cfg(test)]
mod r3_cached_roto_hd_uhd_tests {
    use crate::{
        document::Time,
        gpu_frame, media, plugin_api,
        render::{self, CpuPixelPathCounters, Image},
        roto, storage,
    };
    use serde_json::{json, Value};
    use std::{
        collections::BTreeSet,
        fs::{self, OpenOptions},
        io::Write,
        path::{Path, PathBuf},
        process::Command,
        sync::Mutex,
        time::Instant,
    };

    const PROJECT_RELATIVE: &str = "out/local-test/profile-gpu-r3-camera-roto/ui-analysis-acceptance-r3/IMG_7330-roto-24frames-r3-frozen-acceptance.afp";
    const PROJECT_SHA256: &str = "dde04273c7c04585e658ca9378fe01720581fb44116377ae1f1b14f7c7b8d865";
    const MOV_PATH: &str = "/Volumes/FrameFusion/TrainingFootageCollection/IMG_7330.MOV";
    const MOV_SHA256: &str = "62b5bc23c3a304620993c07d319e21635b5cf14777bdd3a0bb67ad528765efd2";
    const MOV_BYTES: u64 = 268_042_816;
    const EXPECTED_STRAY_MATTE_PAIR: [&str; 2] = [
        "roto-f88c607adcb635ae023fca0bc5df2f9a-alpha-0.png",
        "roto-f88c607adcb635ae023fca0bc5df2f9a-seg-0.png",
    ];
    static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[derive(Clone, Debug)]
    struct MatteWitness {
        x: u32,
        y: u32,
        coverage: f64,
        matte_neighbor_delta: f64,
    }

    #[derive(Clone, Debug)]
    struct FrameSummary {
        fnv64: String,
        pixel_count: u64,
        alpha_zero: u64,
        alpha_partial: u64,
        alpha_high: u64,
        alpha_one: u64,
        alpha_bbox: Option<[u32; 4]>,
        samples: Vec<([u32; 2], [f32; 4])>,
    }

    fn sha256_files(paths: &[PathBuf]) -> Vec<String> {
        let output = Command::new("shasum")
            .arg("-a")
            .arg("256")
            .args(paths)
            .output()
            .expect("pinned system shasum is available");
        assert!(
            output.status.success(),
            "shasum failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).expect("shasum output is UTF-8");
        let lines = stdout.lines().collect::<Vec<_>>();
        assert_eq!(
            lines.len(),
            paths.len(),
            "shasum returned one row per requested input"
        );
        lines
            .iter()
            .zip(paths)
            .map(|(line, path)| {
                let digest = line.get(..64).expect("SHA-256 field");
                assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
                let reported_path = line.get(66..).expect("shasum path field");
                assert_eq!(
                    Path::new(reported_path),
                    path.as_path(),
                    "hash row input identity"
                );
                digest.to_owned()
            })
            .collect()
    }

    fn average_masked_source(samples: &[([f32; 4], f64)]) -> [f32; 4] {
        assert!(!samples.is_empty());
        let mut sum = [0.0f64; 4];
        for (source, coverage) in samples {
            assert!((*coverage).is_finite() && (0.0..=1.0).contains(coverage));
            for channel in 0..4 {
                assert!(source[channel].is_finite());
                sum[channel] += f64::from(source[channel]) * coverage;
            }
        }
        sum.map(|value| (value / samples.len() as f64) as f32)
    }

    #[test]
    fn hd_box_oracle_applies_each_full_resolution_mask_before_averaging() {
        let source = [
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let masks = [1.0, 0.0, 1.0, 0.0];
        let samples = std::array::from_fn::<_, 4, _>(|index| (source[index], masks[index]));
        let correct = average_masked_source(&samples);
        let source_average = source.iter().map(|pixel| f64::from(pixel[0])).sum::<f64>() / 4.0;
        let mask_average = masks.iter().sum::<f64>() / 4.0;
        assert_eq!(correct[0], 0.5);
        assert_ne!(correct[0], (source_average * mask_average) as f32);
        assert_eq!((source_average * mask_average) as f32, 0.25);
    }

    fn fnv64_pixels(pixels: &[[f32; 4]]) -> String {
        let mut hash = 0xcbf29ce484222325u64;
        for value in pixels.iter().flatten() {
            for byte in value.to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
        }
        format!("{hash:016x}")
    }

    fn summarize(image: &Image, witnesses: &[MatteWitness]) -> FrameSummary {
        let mut alpha_zero = 0u64;
        let mut alpha_partial = 0u64;
        let mut alpha_high = 0u64;
        let mut alpha_one = 0u64;
        let mut bounds: Option<[u32; 4]> = None;
        for (index, pixel) in image.pixels.iter().enumerate() {
            assert!(
                pixel.iter().all(|channel| channel.is_finite()),
                "finite rendered pixel {index}"
            );
            let alpha = pixel[3];
            assert!(
                (0.0..=1.0).contains(&alpha),
                "bounded alpha at pixel {index}"
            );
            if alpha <= 1.0e-7 {
                alpha_zero += 1;
            } else if alpha >= 1.0 - 1.0e-7 {
                alpha_one += 1;
            } else if alpha < 0.25 {
                alpha_partial += 1;
            } else {
                alpha_high += 1;
            }
            if alpha > 1.0e-6 {
                let x = (index as u32) % image.width;
                let y = (index as u32) / image.width;
                bounds = Some(match bounds {
                    Some([left, top, right, bottom]) => {
                        [left.min(x), top.min(y), right.max(x), bottom.max(y)]
                    }
                    None => [x, y, x, y],
                });
            }
        }
        let samples = witnesses
            .iter()
            .map(|witness| {
                let index = (witness.y as usize) * image.width as usize + witness.x as usize;
                ([witness.x, witness.y], image.pixels[index])
            })
            .collect();
        FrameSummary {
            fnv64: fnv64_pixels(&image.pixels),
            pixel_count: image.pixels.len() as u64,
            alpha_zero,
            alpha_partial,
            alpha_high,
            alpha_one,
            alpha_bbox: bounds,
            samples,
        }
    }

    fn sample_l16_bilinear(raw: &[u16], width: u32, height: u32, x: f64, y: f64) -> f64 {
        let sx = (x * f64::from(width) - 0.5).clamp(0.0, f64::from(width - 1));
        let sy = (y * f64::from(height) - 0.5).clamp(0.0, f64::from(height - 1));
        let x0 = sx.floor() as u32;
        let y0 = sy.floor() as u32;
        let x1 = (x0 + 1).min(width - 1);
        let y1 = (y0 + 1).min(height - 1);
        let fx = sx - f64::from(x0);
        let fy = sy - f64::from(y0);
        let value = |px: u32, py: u32| f64::from(raw[(py * width + px) as usize]) / 65535.0;
        let top = value(x0, y0) * (1.0 - fx) + value(x1, y0) * fx;
        let bottom = value(x0, y1) * (1.0 - fx) + value(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    fn choose_fractional_witnesses(raw: &[u16], extent: [u32; 2]) -> Vec<MatteWitness> {
        const MATTE: [u32; 2] = [512, 288];
        assert_eq!(raw.len(), (MATTE[0] * MATTE[1]) as usize);
        let mut values = Vec::new();
        // Map each matte texel center to its nearest target pixel; select only
        // from source L16 samples and the documented bilinear pixel-center map.
        for my in 0..MATTE[1] {
            for mx in 0..MATTE[0] {
                let x = (((f64::from(mx) + 0.5) * f64::from(extent[0]) / f64::from(MATTE[0]) - 0.5)
                    .round() as i64)
                    .clamp(0, i64::from(extent[0] - 1)) as u32;
                let y = (((f64::from(my) + 0.5) * f64::from(extent[1]) / f64::from(MATTE[1]) - 0.5)
                    .round() as i64)
                    .clamp(0, i64::from(extent[1] - 1)) as u32;
                let uv_x = (f64::from(x) + 0.5) / f64::from(extent[0]);
                let uv_y = (f64::from(y) + 0.5) / f64::from(extent[1]);
                let coverage = sample_l16_bilinear(raw, MATTE[0], MATTE[1], uv_x, uv_y);
                let matte_x = ((uv_x * f64::from(MATTE[0]) - 0.5).round() as i64)
                    .clamp(0, i64::from(MATTE[0] - 1)) as u32;
                let matte_y = ((uv_y * f64::from(MATTE[1]) - 0.5).round() as i64)
                    .clamp(0, i64::from(MATTE[1] - 1)) as u32;
                let center = f64::from(raw[(matte_y * MATTE[0] + matte_x) as usize]) / 65535.0;
                let neighbor =
                    |nx: u32, ny: u32| f64::from(raw[(ny * MATTE[0] + nx) as usize]) / 65535.0;
                let matte_neighbor_delta = [
                    neighbor(matte_x.saturating_sub(1), matte_y),
                    neighbor((matte_x + 1).min(MATTE[0] - 1), matte_y),
                    neighbor(matte_x, matte_y.saturating_sub(1)),
                    neighbor(matte_x, (matte_y + 1).min(MATTE[1] - 1)),
                ]
                .into_iter()
                .map(|value| (value - center).abs())
                .fold(0.0f64, f64::max);
                if (0.02..0.98).contains(&coverage) && matte_neighbor_delta > 0.01 {
                    values.push(MatteWitness {
                        x,
                        y,
                        coverage,
                        matte_neighbor_delta,
                    });
                }
            }
        }
        values.sort_by(|left, right| left.coverage.total_cmp(&right.coverage));
        values.dedup_by_key(|witness| (witness.x, witness.y));
        assert!(
            values.len() >= 3,
            "frozen L16 mask must expose multiple fractional-edge witness pixels"
        );
        let mut selected = Vec::new();
        for target in [0.15, 0.50, 0.85] {
            let candidate = values
                .iter()
                .filter(|candidate| {
                    !selected
                        .iter()
                        .any(|old: &MatteWitness| (old.x, old.y) == (candidate.x, candidate.y))
                })
                .min_by(|left, right| {
                    (left.coverage - target)
                        .abs()
                        .total_cmp(&(right.coverage - target).abs())
                })
                .expect("unique scalar coverage witness");
            selected.push(candidate.clone());
        }
        selected
    }

    fn cpu_counters_json() -> Value {
        let paths = render::cpu_pixel_path_counters();
        let raster = media::cpu_image_raster_pixel_counters();
        let workers = plugin_api::cpu_effect_worker_stats();
        json!({
            "cpu_pixel_paths": {
                "reference_render_calls": paths.reference_render_calls,
                "precision_image_calls": paths.precision_image_calls,
                "rgba8_pack_calls": paths.rgba8_pack_calls,
                "image_export_calls": paths.image_export_calls,
            },
            "cpu_image_raster": {
                "codec_decode_pixels": raster.codec_decode_pixels,
                "thumbnail_pixels": raster.thumbnail_pixels,
                "channel_conversion_pixels": raster.channel_conversion_pixels,
                "high_depth_transfer_pixels": raster.high_depth_transfer_pixels,
                "vector_raster_pixels": raster.vector_raster_pixels,
            },
            "cpu_roto_finish_reference_calls": roto::cpu_finish_reference_calls(),
            "cpu_image_upload_calls": gpu_frame::cpu_image_upload_calls(),
            "cpu_effect_workers": {
                "successful_starts": workers.successful_starts,
                "successful_requests": workers.successful_requests,
            },
        })
    }

    fn gpu_media_counters_json(counters: media::GpuMediaSourceCounters) -> Value {
        json!({
            "image_decode_cache_hits": counters.image_decode_cache_hits,
            "image_decode_cache_misses": counters.image_decode_cache_misses,
            "decoded_image_bytes": counters.decoded_image_bytes,
            "image_decode_time_us": counters.image_decode_time_us,
            "video_decode_calls": counters.video_decode_calls,
            "video_decode_cache_hits": counters.video_decode_cache_hits,
            "video_decode_cache_misses": counters.video_decode_cache_misses,
            "decoded_video_bytes": counters.decoded_video_bytes,
            "video_frame_decode_time_us": counters.video_frame_decode_time_us,
            "native_artwork_renders": counters.native_artwork_renders,
            "helper_transfer_bytes": counters.helper_transfer_bytes,
        })
    }

    fn assert_cpu_path_counters_zero() {
        assert_eq!(
            render::cpu_pixel_path_counters(),
            CpuPixelPathCounters::default()
        );
        assert_eq!(
            media::cpu_image_raster_pixel_counters(),
            media::CpuImageRasterPixelCounters::default()
        );
        assert_eq!(roto::cpu_finish_reference_calls(), 0);
        assert_eq!(gpu_frame::cpu_image_upload_calls(), 0);
        assert_eq!(
            plugin_api::cpu_effect_worker_stats(),
            plugin_api::CpuEffectWorkerStats::default()
        );
    }

    fn render_and_fence(
        doc: &crate::document::Document,
        time: Time,
        divisor: u32,
    ) -> (crate::gpu_frame::GpuFrame, f64, f64, f64) {
        let start = Instant::now();
        let frame = if divisor == 1 {
            render::at_time_gpu_cancelable(doc, time, &|| false)
                .expect("full-resolution GPU Roto render")
        } else {
            render::at_time_gpu_preview_cancelable(doc, time, divisor, &|| false)
                .expect("reduced HD GPU Roto render")
        };
        let render_return_ms = start.elapsed().as_secs_f64() * 1000.0;
        let fence_start = Instant::now();
        frame
            .wait_for_gpu_completion()
            .expect("explicit GPU queue-completion fence");
        let fence_wait_ms = fence_start.elapsed().as_secs_f64() * 1000.0;
        let wall_through_fence_ms = start.elapsed().as_secs_f64() * 1000.0;
        (
            frame,
            render_return_ms,
            fence_wait_ms,
            wall_through_fence_ms,
        )
    }

    fn read_frame_summary(
        frame: &crate::gpu_frame::GpuFrame,
        witnesses: &[MatteWitness],
    ) -> FrameSummary {
        let image = frame
            .readback_image()
            .expect("post-fence, post-timing one-frame readback");
        assert_eq!(image.width, frame.width());
        assert_eq!(image.height, frame.height());
        summarize(&image, witnesses)
    }

    #[test]
    #[ignore = "requires the pinned R3 IMG_7330 movie and native Metal GPU; cached L16 matte acceptance/performance only"]
    fn native_r3_cached_roto_hd_uhd_frames_0_12_23_gpu_only() {
        let _lock = GPU_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let project_path = root.join(PROJECT_RELATIVE);
        let mov_path = PathBuf::from(MOV_PATH);
        let output_path = std::env::var_os("AFS_R3_ROTO_PROFILE_OUT")
            .map(PathBuf::from)
            .expect("unique AFS_R3_ROTO_PROFILE_OUT is required");
        assert!(output_path.is_absolute(), "profile path is absolute");
        assert!(
            output_path.starts_with(root.join("out/gpu-development")),
            "profile remains under ignored gpu-development output"
        );
        fs::create_dir_all(output_path.parent().expect("profile parent"))
            .expect("create exclusive profile directory");
        let mut reserved_profile = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output_path)
            .expect("refuse overwriting a prior Roto acceptance profile");

        let document = storage::open(&project_path).expect("open exact retained R3 AFP");
        let media_before = document
            .assets
            .iter()
            .filter(|asset| asset.id != "img7330-source")
            .map(|asset| PathBuf::from(asset.path.as_ref().expect("project matte path")))
            .collect::<Vec<_>>();
        assert_eq!(media_before.len(), 48);
        let mut hash_paths = vec![project_path.clone(), mov_path.clone()];
        hash_paths.extend(media_before.iter().cloned());
        assert_eq!(
            fs::metadata(&mov_path)
                .expect("source movie metadata")
                .len(),
            MOV_BYTES
        );
        let input_hashes_before = sha256_files(&hash_paths);
        assert_eq!(input_hashes_before[0], PROJECT_SHA256, "frozen AFP pin");
        assert_eq!(
            input_hashes_before[1], MOV_SHA256,
            "original source movie pin"
        );

        assert_eq!(document.composition().width, 3840);
        assert_eq!(document.composition().height, 2160);
        assert_eq!(document.composition().fps, Time::new(15, 1).unwrap());
        assert_eq!(document.composition().duration, Time::new(8, 5).unwrap());
        assert_eq!(crate::precision::depth(&document), 32);
        assert!(!crate::precision::hdr(&document));
        assert!(roto::effect_mode(&document));
        assert_eq!(
            document.assets.len(),
            49,
            "one movie plus exactly 48 referenced L16 matte assets"
        );
        let objects = roto::read(&document);
        assert_eq!(objects.len(), 1);
        let object = &objects[0];
        assert_eq!((object.first, object.last), (0, 23));
        assert_eq!(object.fps, Time::new(15, 1).unwrap());
        assert_eq!(object.source_size, [3840, 2160]);
        assert_eq!(object.frames.len(), 24);
        assert_eq!(object.finish.shift, 0);
        assert_eq!(object.finish.feather, 0);
        assert!(!object.finish.invert);
        assert_eq!(object.finish.gamma, 1.0);
        assert_eq!(object.finish.contrast, 1.0);
        assert_eq!(object.finish.amount, 1.0);
        assert!(object
            .frames
            .iter()
            .enumerate()
            .all(|(index, frame)| frame.frame == index as i64
                && frame.identity.requested == Time::new(index as i64, 15).unwrap()
                && frame.frozen
                && !frame.absent));

        let assets_by_id = document
            .assets
            .iter()
            .map(|asset| (asset.id.as_str(), asset))
            .collect::<std::collections::HashMap<_, _>>();
        let mut referenced_ids = BTreeSet::new();
        for frame in &object.frames {
            assert_eq!(frame.size, [512, 288]);
            referenced_ids.insert(frame.alpha.clone());
            referenced_ids.insert(frame.segmentation.clone());
            for (id, expected_hash) in [
                (&frame.alpha, &frame.alpha_hash),
                (&frame.segmentation, &frame.segmentation_hash),
            ] {
                let asset = assets_by_id
                    .get(id.as_str())
                    .expect("frame references a project asset");
                let path = Path::new(asset.path.as_deref().expect("resolved matte path"));
                assert_eq!(
                    roto::hash(path).expect("reference matte checksum"),
                    *expected_hash,
                    "frozen frame asset {id}"
                );
                assert_eq!(
                    image::image_dimensions(path).expect("matte PNG dimensions"),
                    (512, 288)
                );
            }
        }
        assert_eq!(
            referenced_ids.len(),
            48,
            "all 24 alpha and 24 segmentation IDs are distinct"
        );
        let referenced_names = media_before
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
            .collect::<BTreeSet<_>>();
        let media_dir = project_path.parent().unwrap().join("AetherFlow Media");
        let disk_names = fs::read_dir(&media_dir)
            .expect("R3 project media directory")
            .map(|entry| {
                entry
                    .expect("media directory entry")
                    .file_name()
                    .to_string_lossy()
                    .to_string()
            })
            .filter(|name| name.starts_with("roto-") && name.ends_with(".png"))
            .collect::<BTreeSet<_>>();
        assert_eq!(referenced_names.len(), 48);
        assert_eq!(
            disk_names.len(),
            50,
            "exactly one stray alpha/segmentation pair is present beside the project-owned 48"
        );
        let extras = disk_names
            .difference(&referenced_names)
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(
            extras,
            EXPECTED_STRAY_MATTE_PAIR
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>(),
            "do not mistake unreferenced extra pair for a frozen frame"
        );

        let mut l16_by_frame = std::collections::HashMap::new();
        for frame_index in [0usize, 12, 23] {
            let record = &object.frames[frame_index];
            let path = Path::new(assets_by_id[record.alpha.as_str()].path.as_deref().unwrap());
            let image::DynamicImage::ImageLuma16(alpha) =
                image::open(path).expect("decode stored Luma16 alpha")
            else {
                panic!("stored alpha frame {} is not Luma16", record.frame);
            };
            assert_eq!(alpha.dimensions(), (512, 288));
            l16_by_frame.insert(record.frame, alpha.into_raw());
        }
        let original_project_bytes = fs::read(&project_path).expect("frozen project source bytes");
        let original_project_sha = input_hashes_before[0].clone();
        let movie_hash = input_hashes_before[1].clone();

        let mut case_rows = Vec::new();
        for (width, height, divisor) in [(1920u32, 1080u32, 2u32), (3840, 2160, 1)] {
            media::purge_caches();
            let output_extent = [width, height];
            let source_layer = document
                .composition()
                .layers
                .iter()
                .find(|layer| layer.source.as_deref() == Some("img7330-source"))
                .expect("actual source layer");
            assert_eq!(source_layer.position, [0.0, 0.0]);
            assert_eq!(source_layer.size, [3840.0, 2160.0]);
            assert!(source_layer.visible && source_layer.opacity == 1.0);
            assert_eq!(
                source_layer
                    .effects
                    .iter()
                    .filter(|effect| effect.enabled && effect.kind == "roto_brush")
                    .count(),
                1
            );

            let mut source_only = document.clone();
            let source_only_layer = source_only
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == source_layer.id)
                .unwrap();
            source_only_layer
                .effects
                .retain(|effect| effect.kind != "roto_brush");
            source_only
                .validate()
                .expect("source-only oracle clone remains structurally valid");

            for frame_index in [0i64, 12, 23] {
                let time = Time::new(frame_index, 15).expect("exact frame time");
                let raw_alpha = l16_by_frame
                    .get(&frame_index)
                    .expect("prevalidated L16 frame");
                let witnesses = choose_fractional_witnesses(raw_alpha, output_extent);
                assert!(witnesses
                    .iter()
                    .all(|witness| (0.02..0.98).contains(&witness.coverage)));

                let mut timed_rows = Vec::new();
                let mut run_one_sample = |label: &str| {
                    render::reset_cpu_pixel_path_counters();
                    media::reset_cpu_image_raster_pixel_counters();
                    roto::reset_cpu_finish_reference_calls();
                    gpu_frame::reset_cpu_image_upload_calls();
                    plugin_api::reset_cpu_effect_worker_stats();
                    media::reset_gpu_media_source_counters();
                    let (frame, render_return_ms, fence_wait_ms, wall_through_fence_ms) =
                        render_and_fence(&document, time, divisor);
                    assert_eq!([frame.width(), frame.height()], output_extent);
                    assert_eq!(frame.time(), time);
                    assert_cpu_path_counters_zero();
                    let source_counters = media::gpu_media_source_counters();
                    assert!(
                        source_counters.video_decode_calls
                            + source_counters.video_decode_cache_hits
                            > 0,
                        "production render must resolve the movie source"
                    );
                    timed_rows.push(json!({
                        "phase": label,
                        "render_call_ms": render_return_ms,
                        "queue_completion_fence_ms": fence_wait_ms,
                        "render_through_fence_ms": wall_through_fence_ms,
                        "gpu_media_source_counters": gpu_media_counters_json(source_counters),
                    }));
                    assert_cpu_path_counters_zero();
                    frame
                };

                // Keep the first request distinct, then warm the exact same
                // frame twice before recording five queue-fenced samples.
                drop(run_one_sample("first_request"));
                for warmup in 0..2 {
                    drop(run_one_sample(if warmup == 0 {
                        "warmup_1"
                    } else {
                        "warmup_2"
                    }));
                }
                let mut last_measured = None;
                for sample in 0..5 {
                    if let Some(previous) = last_measured.take() {
                        drop(previous);
                    }
                    let frame = run_one_sample(if sample == 0 {
                        "measured_1"
                    } else if sample == 1 {
                        "measured_2"
                    } else if sample == 2 {
                        "measured_3"
                    } else if sample == 3 {
                        "measured_4"
                    } else {
                        "measured_5"
                    });
                    // Drop the previous GPU output before dispatching this
                    // sample so only one output allocation is live at a time.
                    last_measured = Some(frame);
                }
                let matted = last_measured.expect("five measured outputs");
                let first_request_ms = timed_rows[0]["render_through_fence_ms"].clone();
                let matted_summary = read_frame_summary(&matted, &witnesses);
                assert_cpu_path_counters_zero();
                drop(matted);

                media::reset_gpu_media_source_counters();
                let (
                    unmatted,
                    source_only_return_ms,
                    source_only_fence_wait_ms,
                    source_only_wall_ms,
                ) = render_and_fence(&source_only, time, 1);
                let source_extent = [3840u32, 2160u32];
                assert_eq!([unmatted.width(), unmatted.height()], source_extent);
                assert_eq!(unmatted.time(), time);
                let source_image = unmatted
                    .readback_image()
                    .expect("post-fence full-resolution source-only reference readback");
                assert_eq!([source_image.width, source_image.height], source_extent);
                let source_summary = summarize(&source_image, &[]);
                drop(unmatted);
                assert_cpu_path_counters_zero();

                let mut witness_rows = Vec::new();
                let mut max_scalar_delta = 0.0f64;
                let mut nontrivial_mask_samples = 0usize;
                for (index, witness) in witnesses.iter().enumerate() {
                    let mut source_mask_samples = Vec::with_capacity((divisor * divisor) as usize);
                    for offset_y in 0..divisor {
                        for offset_x in 0..divisor {
                            let source_x = witness.x * divisor + offset_x;
                            let source_y = witness.y * divisor + offset_y;
                            let uv_x = (f64::from(source_x) + 0.5) / f64::from(source_extent[0]);
                            let uv_y = (f64::from(source_y) + 0.5) / f64::from(source_extent[1]);
                            let coverage = sample_l16_bilinear(raw_alpha, 512, 288, uv_x, uv_y);
                            let source_index = (source_y * source_extent[0] + source_x) as usize;
                            source_mask_samples.push((source_image.pixels[source_index], coverage));
                        }
                    }
                    let expected = average_masked_source(&source_mask_samples);
                    let coverage = source_mask_samples
                        .iter()
                        .map(|(_, mask)| *mask)
                        .sum::<f64>()
                        / source_mask_samples.len() as f64;
                    assert!(
                        (0.02..0.98).contains(&coverage),
                        "selected box mask average remains fractional"
                    );
                    nontrivial_mask_samples += 1;
                    let actual = matted_summary.samples[index].1;
                    let deltas = std::array::from_fn::<_, 4, _>(|channel| {
                        f64::from((actual[channel] - expected[channel]).abs())
                    });
                    let witness_delta = deltas.iter().copied().fold(0.0f64, f64::max);
                    max_scalar_delta = max_scalar_delta.max(witness_delta);
                    witness_rows.push(json!({
                        "xy": [witness.x, witness.y],
                        "mask_l16_bilinear_mean_over_source_box": coverage,
                        "adjacent_l16_texel_max_delta": witness.matte_neighbor_delta,
                        "source_layer_opacity_asserted_already_in_source_render": source_layer.opacity,
                        "source_only_full_resolution_extent": source_extent,
                        "full_resolution_source_pixel_mask_products": source_mask_samples
                            .iter()
                            .enumerate()
                            .map(|(sample_index, (source, mask))| {
                                let offset_x = sample_index as u32 % divisor;
                                let offset_y = sample_index as u32 / divisor;
                                json!({
                                    "source_xy": [witness.x * divisor + offset_x, witness.y * divisor + offset_y],
                                    "source_gpu_premultiplied_linear_rgba32f": source,
                                    "mask_l16_bilinear_at_source_pixel_center": mask,
                                    "source_times_mask": source.map(|channel| f64::from(channel) * mask),
                                })
                            })
                            .collect::<Vec<_>>(),
                        "expected_full_resolution_source_times_per_pixel_mask_then_box_average": expected,
                        "actual_r3_roto_rgba32f": actual,
                        "channel_absolute_error": deltas,
                    }));
                }
                assert_eq!(nontrivial_mask_samples, 3);
                assert!(
                    max_scalar_delta <= 2.0e-5,
                    "scalar L16 compositing witness delta {max_scalar_delta}"
                );
                case_rows.push(json!({
                    "canvas": output_extent,
                    "preview_divisor": divisor,
                    "requested_frame": frame_index,
                    "requested_time": {"num": time.num, "den": time.den},
                    "timing_sample_count": 5,
                    "timing_samples_chronological": timed_rows,
                    "first_request_ms": first_request_ms,
                    "warmup_count": 2,
                    "measured_count": 5,
                    "readback_scope": "one matted output readback after the final fence; source-only reference is a separate untimed full-resolution 3840x2160 GPU render/readback for both canvases; prior GPU output is dropped before the next render dispatch",
                    "output_summary": {
                        "extent": output_extent,
                        "pixel_count": matted_summary.pixel_count,
                        "rgba32f_fnv64": matted_summary.fnv64,
                        "alpha_zero_count": matted_summary.alpha_zero,
                        "alpha_partial_below_0_25_count": matted_summary.alpha_partial,
                        "alpha_high_0_25_to_1_count": matted_summary.alpha_high,
                        "alpha_one_count": matted_summary.alpha_one,
                        "alpha_nonzero_bbox_inclusive": matted_summary.alpha_bbox,
                    },
                    "scalar_l16_compositing_witnesses": witness_rows,
                    "max_witness_error": max_scalar_delta,
                    "source_only_full_resolution_gpu_readback_fnv64": source_summary.fnv64,
                    "source_only_full_resolution_gpu_reference_render_call_ms": source_only_return_ms,
                    "source_only_full_resolution_gpu_reference_fence_wait_ms": source_only_fence_wait_ms,
                    "source_only_full_resolution_gpu_reference_render_through_fence_ms": source_only_wall_ms,
                    "cpu_counters": cpu_counters_json(),
                }));
            }
        }
        let input_hashes_after = sha256_files(&hash_paths);
        assert_eq!(
            input_hashes_after, input_hashes_before,
            "project, original movie and all 48 matte assets remain byte-identical"
        );
        assert_eq!(
            fs::read(&project_path).expect("re-read pinned AFP"),
            original_project_bytes
        );
        assert_eq!(movie_hash, MOV_SHA256);
        let profile: Value = json!({
            "schema": "aetherflow.r3-cached-roto-hd-uhd-acceptance.v2",
            "selector": "roto_hd_uhd_acceptance::r3_cached_roto_hd_uhd_tests::native_r3_cached_roto_hd_uhd_frames_0_12_23_gpu_only",
            "acceptance_scope": "frozen stored R3 Luma16 matte integration, GPU-only rendering and bounded performance samples; not matte semantic/artist-quality acceptance",
            "inputs": {
                "project": {"relative_path": PROJECT_RELATIVE, "sha256": original_project_sha, "bytes": original_project_bytes.len()},
                "source_movie": {"path": MOV_PATH, "sha256": movie_hash, "bytes": MOV_BYTES},
                "referenced_matte_assets": media_before.iter().zip(input_hashes_before.iter().skip(2)).map(|(path, digest)| json!({"path": path.strip_prefix(root).unwrap_or(path).display().to_string(), "sha256": digest})).collect::<Vec<_>>(),
                "unreferenced_roto_pair_excluded": EXPECTED_STRAY_MATTE_PAIR,
            },
            "frames": [0, 12, 23],
            "canvases": [{"extent":[1920,1080],"divisor":2},{"extent":[3840,2160],"divisor":1}],
            "timing_method": "per frame/canvas, retain first request separately, then two same-frame warmups and five chronological queue-fenced samples; readback and scalar calculation outside timing; no UI cadence claim",
            "readback_memory_bound": "at most one full 3840x2160 RGBA32F CPU image (~126.6 MiB) at a time; matted and source-only images are read and summarized sequentially, with GPU output dropped before the next dispatch",
            "cases": case_rows,
            "source_immutability": {"project_sha256_unchanged": true, "movie_sha256_unchanged": true, "all_48_referenced_matte_sha256_unchanged": true},
            "limitations": ["This is direct core renderer coverage, not Studio UI/viewer cadence.", "GPU readback is used only for post-fence test evidence.", "The scalar calculation uses the same GPU-rendered full-resolution pre-matte source, but independently samples stored Luma16 coverage at every full-resolution source pixel center and applies the known 2x2 box-resample order. It does not establish source decode color parity or segmentation quality."],
        });
        let encoded = serde_json::to_vec_pretty(&profile).expect("bounded profile JSON");
        assert!(
            encoded.len() <= 2 * 1024 * 1024,
            "profile output is at most 2 MiB"
        );
        reserved_profile
            .write_all(&encoded)
            .expect("write acceptance profile");
        reserved_profile
            .sync_all()
            .expect("persist acceptance profile");
    }
}
