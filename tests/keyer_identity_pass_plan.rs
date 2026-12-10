use aetherflow_headless::{
    document::{Effect, Key, Time, Track},
    effects, gpu_context, gpu_effects,
    gpu_frame::GpuFrame,
    plugin_api::{self, MANIFEST_FILE},
    render::{Image, ImageRole},
};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const CHROMA: &str = "com.aetherflow.builtin.chroma-key";
const LUMA: &str = "com.aetherflow.builtin.luma-key";
static TEST_LOCK: Mutex<()> = Mutex::new(());

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn modified_shader_registry(ids: &[&str]) -> Temp {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "aetherflow-keyer-unoptimized-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    for (index, id) in ids.iter().enumerate() {
        let source = fs::read_dir(&source_root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|directory| {
                fs::read(directory.join(MANIFEST_FILE))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                    .is_some_and(|manifest| manifest["id"].as_str() == Some(id))
            })
            .unwrap();
        let manifest_path = source.join(MANIFEST_FILE);
        let manifest_bytes = fs::read(&manifest_path).unwrap();
        let manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap();
        let shader_rel = PathBuf::from(manifest["gpu"]["shaderPath"].as_str().unwrap());
        let destination = root.join(format!("package-{index}"));
        fs::create_dir(&destination).unwrap();
        fs::copy(manifest_path, destination.join(MANIFEST_FILE)).unwrap();
        let shader_destination = destination.join(&shader_rel);
        fs::create_dir_all(shader_destination.parent().unwrap()).unwrap();
        let mut shader = fs::read(source.join(&shader_rel)).unwrap();
        shader.extend_from_slice(b"\n// Force the generic seven-stage path in this comparison.\n");
        fs::write(shader_destination, shader).unwrap();
    }
    Temp(root)
}

fn fixture(width: u32, height: u32, time: Time, hdr: bool) -> Image {
    let pixels = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let alpha = [0.0_f32, 0.18, 0.5, 1.0][(x * 3 + y) as usize % 4];
                let mut rgb = [
                    ((x * 7 + y * 3) % 19) as f32 / 18.0,
                    ((x * 2 + y * 11) % 17) as f32 / 16.0,
                    ((x * 13 + y * 5) % 23) as f32 / 22.0,
                ];
                if hdr && (x + 2 * y) % 5 == 0 {
                    rgb[0] *= 2.2;
                    rgb[1] *= 1.5;
                }
                [rgb[0] * alpha, rgb[1] * alpha, rgb[2] * alpha, alpha]
            })
        })
        .collect();
    Image {
        role: ImageRole::Color,
        width,
        height,
        time,
        pixels,
    }
}

fn keyer_effect(id: &str, grow: f64, feather: f64, animated: bool) -> Effect {
    let legacy_id = if id == CHROMA {
        "chroma_key"
    } else {
        "luma_key"
    };
    let mut effect = effects::default_effect(legacy_id);
    effect.amount = 0.83;
    let params: &[(&str, f64)] = if id == CHROMA {
        &[
            ("screenR", 0.02),
            ("screenG", 0.88),
            ("screenB", 0.10),
            ("similarity", 0.11),
            ("softness", 0.20),
            ("black", 0.03),
            ("white", 0.96),
            ("gamma", 1.25),
            ("grow", grow),
            ("feather", feather),
            ("despill", 0.62),
            ("balance", 0.35),
        ]
    } else {
        &[
            ("lower", 0.16),
            ("upper", 0.64),
            ("softness", 0.17),
            ("invert", 0.0),
            ("black", 0.04),
            ("white", 0.95),
            ("gamma", 1.2),
            ("grow", grow),
            ("feather", feather),
        ]
    };
    for (name, value) in params {
        effect.params.insert((*name).to_owned(), *value);
    }
    if animated {
        for (name, (start, end)) in [
            ("amount", (0.25, 0.91)),
            (
                "grow",
                if grow == 0.0 {
                    (-0.5, 0.5)
                } else {
                    (grow, grow)
                },
            ),
            (
                "feather",
                if feather == 0.0 {
                    (-0.5, 0.5)
                } else {
                    (feather, feather)
                },
            ),
        ] {
            effect.animation.insert(
                name.to_owned(),
                Track {
                    property: name.to_owned(),
                    interpolation: "linear".to_owned(),
                    keys: vec![
                        Key {
                            time: Time::new(0, 1).unwrap(),
                            value: serde_json::json!(start),
                            tangents: None,
                        },
                        Key {
                            time: Time::new(1, 1).unwrap(),
                            value: serde_json::json!(end),
                            tangents: None,
                        },
                    ],
                },
            );
        }
    }
    effect
}

fn assert_current_usage_equal(
    before: gpu_context::GpuResourceUsage,
    after: gpu_context::GpuResourceUsage,
) {
    assert_eq!(
        (
            before.tracked_textures.current_bytes,
            before.tracked_textures.tracked_texture_count
        ),
        (
            after.tracked_textures.current_bytes,
            after.tracked_textures.tracked_texture_count
        ),
        "logical texture ownership must drain after keyer comparison"
    );
    assert_eq!(
        (
            before.transient_reservations.current_bytes,
            before.transient_reservations.reservation_count
        ),
        (
            after.transient_reservations.current_bytes,
            after.transient_reservations.reservation_count
        ),
        "transient reservations must drain after keyer comparison"
    );
}

#[test]
#[ignore = "requires native GPU; run from serialized GPU validation"]
fn zero_rounded_matte_stages_match_the_full_shipped_keyer_pipeline() {
    let _lock = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let registry = gpu_test_support::GpuRegistry::new(&[CHROMA, LUMA]);
    let unoptimized = modified_shader_registry(&[CHROMA, LUMA]);
    let cases = [
        (8, false, 0.0, 0.0, false),
        (16, false, 0.49, 0.49, false),
        (8, false, -0.5, 0.0, false),
        (16, false, -0.50000006, 0.0, false),
        (16, false, 0.49999999, 0.0, false),
        (32, true, 0.51, 0.0, false),
        (32, true, 0.0, 0.51, false),
        (16, false, 0.0, 0.0, true),
        (32, true, 1.0, 1.0, true),
    ];
    let context = gpu_context::shared().unwrap();
    // Runtime-owned ping-pong textures are intentionally pooled; establish
    // their steady-state logical baseline before measuring per-case cleanup.
    for id in [CHROMA, LUMA] {
        registry.enable(&[id]);
        let warm_image = fixture(17, 11, Time::new(1, 2).unwrap(), false);
        let input = GpuFrame::upload_image(&warm_image, 32, false).unwrap();
        let effect = keyer_effect(id, 0.0, 0.0, false);
        let (output, _) =
            gpu_effects::apply_chain_frame(&input, &[effect], false, 32, &|| false).unwrap();
        output.wait_for_gpu_completion().unwrap();
        drop(output);
        input.wait_for_gpu_completion().unwrap();
        drop(input);
    }
    let steady_state_memory = context.gpu_resource_usage().unwrap();
    for id in [CHROMA, LUMA] {
        for (depth, hdr, grow, feather, animated) in cases {
            let time = Time::new(1, 2).unwrap();
            let input_image = fixture(17, 11, time, hdr);
            let effect = keyer_effect(id, grow, feather, animated);
            let sampled = effects::animated(&effect, time);
            let rounded_grow = (effects::parameter(&sampled, "grow") as f32 + 0.5).floor() as i32;
            let rounded_feather =
                ((effects::parameter(&sampled, "feather") as f32 + 0.5).floor() as i32).max(0);
            let expected_optimized_passes = 7
                - if rounded_grow == 0 { 2 } else { 0 }
                - if rounded_feather == 0 { 2 } else { 0 };
            let memory_before = context.gpu_resource_usage().unwrap();
            assert_eq!(
                (
                    memory_before.tracked_textures.current_bytes,
                    memory_before.tracked_textures.tracked_texture_count,
                    memory_before.transient_reservations.current_bytes,
                    memory_before.transient_reservations.reservation_count
                ),
                (
                    steady_state_memory.tracked_textures.current_bytes,
                    steady_state_memory.tracked_textures.tracked_texture_count,
                    steady_state_memory.transient_reservations.current_bytes,
                    steady_state_memory.transient_reservations.reservation_count
                ),
                "test runtime resource pool should remain stable"
            );
            let input = GpuFrame::upload_image(&input_image, depth, hdr).unwrap();
            input.wait_for_gpu_completion().unwrap();

            registry.enable(&[id]);
            let (optimized_frame, optimized_report) = gpu_effects::apply_chain_frame(
                &input,
                std::slice::from_ref(&effect),
                hdr,
                u32::from(depth),
                &|| false,
            )
            .unwrap();
            assert_eq!(optimized_report.effect_passes, expected_optimized_passes);
            assert_eq!(optimized_report.precision_passes, u32::from(depth != 32));
            assert_eq!(optimized_report.upload_bytes, 0);
            assert_eq!(optimized_report.readback_bytes, 0);
            optimized_frame.wait_for_gpu_completion().unwrap();
            let optimized_pixels = optimized_frame.readback_image().unwrap().pixels;
            drop(optimized_frame);

            let enabled = [id.to_owned()].into_iter().collect::<BTreeSet<_>>();
            plugin_api::configure_external_effects(unoptimized.0.clone(), enabled).unwrap();
            let (full_frame, full_report) = gpu_effects::apply_chain_frame(
                &input,
                std::slice::from_ref(&effect),
                hdr,
                u32::from(depth),
                &|| false,
            )
            .unwrap();
            assert_eq!(full_report.effect_passes, 7, "modified package opts out");
            assert_eq!(full_report.precision_passes, u32::from(depth != 32));
            full_frame.wait_for_gpu_completion().unwrap();
            let full_pixels = full_frame.readback_image().unwrap().pixels;
            drop(full_frame);
            assert_eq!(
                optimized_pixels, full_pixels,
                "{id}, depth={depth}, grow={grow}, feather={feather}, animated={animated}"
            );
            assert_eq!(input.readback_image().unwrap().pixels, input_image.pixels);
            assert!(gpu_effects::apply_chain_frame(
                &input,
                std::slice::from_ref(&effect),
                hdr,
                u32::from(depth),
                &|| true,
            )
            .err()
            .is_some());
            registry.enable(&[id]);
            input.wait_for_gpu_completion().unwrap();
            drop(input);
            assert_current_usage_equal(memory_before, context.gpu_resource_usage().unwrap());
        }
    }
    registry.disable();
}
