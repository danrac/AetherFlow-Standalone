use super::*;

fn set_image_asset_path(doc: &mut Document, path: &std::path::Path, width: u32, height: u32) {
    let asset = doc
        .assets
        .iter_mut()
        .find(|asset| asset.id == "source-image")
        .unwrap();
    asset.path = Some(path.to_string_lossy().into_owned());
    asset.size = [width as f64, height as f64];
    doc.composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == "image-source-layer")
        .unwrap()
        .size = [width as f64, height as f64];
}

fn large_alpha_at(x: u32, y: u32, width: u32, height: u32) -> f32 {
    if (x < 16 && y < 16)
        || (x >= width - 20 && y >= height - 20)
        || ((960..976).contains(&x) && (520..536).contains(&y))
    {
        1.0
    } else if ((320..336).contains(&x) && (160..176).contains(&y))
        || ((1500..1516).contains(&x) && (800..816).contains(&y))
    {
        0.6
    } else {
        0.0
    }
}

fn write_large_png16(path: &std::path::Path, width: u32, height: u32) {
    let image = image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_fn(width, height, |x, y| {
        let alpha = large_alpha_at(x, y, width, height);
        let alpha = (alpha * u16::MAX as f32).round() as u16;
        image::Rgba([16384, 32768, 49152, alpha])
    });
    image::DynamicImage::ImageRgba16(image)
        .save_with_format(path, image::ImageFormat::Png)
        .unwrap();
}

fn write_large_exr32(path: &std::path::Path, width: u32, height: u32) {
    let image = image::ImageBuffer::<image::Rgba<f32>, Vec<f32>>::from_fn(width, height, |x, y| {
        let alpha = large_alpha_at(x, y, width, height);
        image::Rgba([2.0, -0.5, 0.25, alpha])
    });
    image::DynamicImage::ImageRgba32F(image)
        .save_with_format(path, image::ImageFormat::OpenExr)
        .unwrap();
}

fn write_weighted_png16(path: &std::path::Path, width: u32, height: u32) {
    let image = image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_fn(width, height, |x, y| {
        let alpha = match (x + y * 3) % 4 {
            0 => 0,
            1 => 16384,
            2 => 32768,
            _ => u16::MAX,
        };
        image::Rgba([16384, 32768, 49152, alpha])
    });
    image::DynamicImage::ImageRgba16(image)
        .save_with_format(path, image::ImageFormat::Png)
        .unwrap();
}

fn write_weighted_exr32(path: &std::path::Path, width: u32, height: u32) {
    let image = image::ImageBuffer::<image::Rgba<f32>, Vec<f32>>::from_fn(width, height, |x, y| {
        let alpha = match (x + y * 3) % 4 {
            0 => 0.0,
            1 => 0.25,
            2 => 0.5,
            _ => 1.0,
        };
        image::Rgba([2.0, -0.5, 0.25, alpha])
    });
    image::DynamicImage::ImageRgba32F(image)
        .save_with_format(path, image::ImageFormat::OpenExr)
        .unwrap();
}

#[test]
#[ignore = "requires host GPU; verifies actual high-depth source files and GPU thumbnail classification"]
fn native_large_png16_and_exr32_particle_sources_match_cpu_reference() {
    const WIDTH: u32 = 1921;
    const HEIGHT: u32 = 1081;
    let (mut doc, root) = image_doc([255, 0]);
    let png16 = root.join("large-16.png");
    let exr32 = root.join("large-32.exr");
    write_large_png16(&png16, WIDTH, HEIGHT);
    write_large_exr32(&exr32, WIDTH, HEIGHT);

    for path in [&png16, &exr32] {
        set_image_asset_path(&mut doc, path, WIDTH, HEIGHT);
        let asset = doc
            .assets
            .iter()
            .find(|asset| asset.id == "source-image")
            .unwrap();
        let expected =
            eligible_pixel_indices_reference(asset, Time::new(0, 1).unwrap(), 0.5, &|| false)
                .unwrap();
        assert!(!expected.2.is_empty() && expected.2.len() < MAX_LITERAL_PIXEL_BIRTHS);
        crate::media::reset_cpu_image_raster_pixel_counters();
        let actual =
            eligible_pixel_indices(asset, Time::new(0, 1).unwrap(), 0.5, &|| false).unwrap();
        assert_eq!(actual, expected, "GPU thumbnail source: {}", path.display());
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default(),
            "raw high-depth source selection must not create CPU thumbnail pixels"
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires host GPU; verifies high-depth weighted production callers"]
fn native_high_depth_weighted_sources_match_reference_and_direct_bakes() {
    const WIDTH: u32 = 1921;
    const HEIGHT: u32 = 7;
    let (mut doc, root) = image_doc([255, 0]);
    let png16 = root.join("weighted-16.png");
    let exr32 = root.join("weighted-32.exr");
    write_weighted_png16(&png16, WIDTH, HEIGHT);
    write_weighted_exr32(&exr32, WIDTH, HEIGHT);
    let randoms = [0.0, 0.1, 0.25, 0.5, 0.75, 0.999_999];
    let fps = Time::new(24, 1).unwrap();

    for path in [&png16, &exr32] {
        set_image_asset_path(&mut doc, path, WIDTH, HEIGHT);
        let asset = doc
            .assets
            .iter()
            .find(|asset| asset.id == "source-image")
            .unwrap();
        let expected =
            alpha_sample_indices_reference(asset, Time::new(0, 1).unwrap(), &randoms, &|| false)
                .unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let actual =
            alpha_sample_indices(asset, Time::new(0, 1).unwrap(), &randoms, &|| false).unwrap();
        assert_eq!(actual, expected, "weighted GPU source: {}", path.display());
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default()
        );

        let effect = doc.composition().layers[0].effects[0].clone();
        let (expected_bake, expected_binding) = build_bake_reference_cancellable(
            &doc,
            "solid-blue",
            &effect,
            960,
            540,
            fps,
            0,
            1,
            None,
        )
        .unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let (bake, binding) =
            build_bake_cancellable(&doc, "solid-blue", &effect, 960, 540, fps, 0, 1, None).unwrap();
        assert_eq!(binding, expected_binding);
        assert_eq!(bake.states, expected_bake.states);
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default()
        );
        let reopened = crate::particle_bake::ParticleBake::decode(&bake.encode().unwrap()).unwrap();
        assert_eq!(reopened, bake);
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn source_identity_guard_rejects_replacement_during_decode() {
    let (doc, root) = image_doc([255, 0]);
    let path = doc.assets.last().unwrap().path.as_deref().unwrap();
    let before = std::fs::metadata(path).unwrap();
    let identity = file_identity(&before).unwrap();
    let replacement = root.join("replacement.bin");
    std::fs::write(&replacement, vec![0u8; before.len() as usize]).unwrap();
    std::fs::rename(replacement, path).unwrap();
    assert!(verify_source_unchanged(path, before.len(), identity)
        .unwrap_err()
        .contains("changed while decoding"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn pre_cancelled_raw_image_selection_does_not_open_source() {
    let (doc, root) = image_doc([255, 128]);
    let mut asset = doc.assets.last().unwrap().clone();
    asset.path = Some(
        root.join("does-not-exist.png")
            .to_string_lossy()
            .into_owned(),
    );
    let cancelled = || true;
    crate::media::reset_cpu_image_raster_pixel_counters();
    let weighted = alpha_sample_indices(&asset, Time::new(0, 1).unwrap(), &[0.5], &cancelled)
        .unwrap_err()
        .to_lowercase();
    assert!(weighted.contains("cancel"), "{weighted}");
    let classified = eligible_pixel_indices(&asset, Time::new(0, 1).unwrap(), 0.5, &cancelled)
        .unwrap_err()
        .to_lowercase();
    assert!(classified.contains("cancel"), "{classified}");
    assert_eq!(
        crate::media::cpu_image_raster_pixel_counters(),
        crate::media::CpuImageRasterPixelCounters::default()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires host GPU; checks cancellation on raw image selection entrypoints"]
fn native_raw_image_emitter_cancellation_is_reported() {
    let (doc, root) = image_doc([255, 128]);
    let asset = doc.assets.last().unwrap();
    let cancelled = || true;
    crate::media::reset_cpu_image_raster_pixel_counters();
    let weighted = alpha_sample_indices(asset, Time::new(0, 1).unwrap(), &[0.5], &cancelled)
        .unwrap_err()
        .to_string()
        .to_lowercase();
    assert!(weighted.contains("cancel"), "{weighted}");
    let classified = eligible_pixel_indices(asset, Time::new(0, 1).unwrap(), 0.5, &cancelled)
        .unwrap_err()
        .to_lowercase();
    assert!(classified.contains("cancel"), "{classified}");
    assert_eq!(
        crate::media::cpu_image_raster_pixel_counters(),
        crate::media::CpuImageRasterPixelCounters::default()
    );
    std::fs::remove_dir_all(root).unwrap();
}
