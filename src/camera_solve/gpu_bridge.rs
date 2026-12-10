//! File adapters for GPU-produced OpenMVG 2.1 SIFT regions and putative
//! matches. These routines only serialize compact feature records; they do
//! not extract, transform, or match image pixels on CPU.

use super::fail;
use crate::{gpu_vl_sift_features::GpuVlFeatFeatureSet, Result};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

const DESCRIPTOR_BYTES: usize = 128;
const MAX_REGION_COUNT: usize = 1_048_576;
const MAX_REGION_FILE_BYTES: usize = 160 * 1024 * 1024;
const MAX_MATCH_FILE_BYTES: usize = 64 * 1024 * 1024;
const MAX_MATCH_RECORDS: usize = 2_000_000;
const MAX_PAIR_COUNT: usize = 65_536;
const MAX_SFM_DATA_BYTES: u64 = 64 * 1024 * 1024;
const MAX_GPU_CAMERA_FEATURES: usize = 524_288;
static STAGING_ID: AtomicU64 = AtomicU64::new(1);

const OPENMVG_SIFT_DESCRIBER_JSON: &str = r#"{
  "image_describer": {
    "polymorphic_id": 2147483649,
    "polymorphic_name": "SIFT_Image_describer",
    "ptr_wrapper": { "valid": 1, "data": { "params": {
      "first_octave": 0, "num_octaves": 6, "num_scales": 3,
      "edge_threshold": 10.0, "peak_threshold": 0.03999999910593033,
      "root_sift": true
    }, "bOrientation": true } }
  },
  "regions_type": { "polymorphic_id": 2147483650,
    "polymorphic_name": "SIFT_Regions",
    "ptr_wrapper": { "valid": 1, "data": { "value0": [], "value1": [] } }
  }
}"#;

struct CameraViewFeatures {
    id: u32,
    features: GpuVlFeatFeatureSet,
}

/// Bounded GPU-produced SIFT regions indexed by OpenMVG ViewId. The feature
/// and descriptor records have already been written in pinned OpenMVG 2.1
/// format; this in-memory copy is retained only for GPU CascadeHasher matching.
pub struct GpuCameraRegions {
    views: Vec<CameraViewFeatures>,
    pub timings: GpuCameraFeatureTimings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuCameraFeatureTimings {
    pub view_count: usize,
    pub decode_us: u128,
    pub scale_space_us: u128,
    pub localize_us: u128,
    pub describe_us: u128,
    pub serialize_us: u128,
    pub first_view_us: u128,
    pub later_views_us: u128,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuCameraMatchReport {
    pub view_count: usize,
    pub feature_count: usize,
    pub pair_count: usize,
    pub match_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiftRegionRecord {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub orientation: f32,
    pub descriptor: [u8; DESCRIPTOR_BYTES],
}

/// Encode the files written by OpenMVG's `SIFT_Regions::Save` on the pinned
/// 64-bit little-endian runtime. `.feat` uses the stream's six-significant-
/// digit float formatting; `.desc` begins with native `size_t` (u64 here).
pub fn encode_sift_regions(records: &[SiftRegionRecord]) -> Result<(Vec<u8>, Vec<u8>)> {
    if records.len() > MAX_REGION_COUNT {
        return Err(fail(
            "GPU SIFT region count exceeds the bounded OpenMVG file limit",
        ));
    }
    if records.iter().any(|record| {
        !record.x.is_finite()
            || !record.y.is_finite()
            || !record.scale.is_finite()
            || !record.orientation.is_finite()
            || record.scale <= 0.0
    }) {
        return Err(fail(
            "GPU SIFT region metadata must be finite with positive scale",
        ));
    }

    let feature_capacity = records
        .len()
        .checked_mul(52)
        .ok_or_else(|| fail("OpenMVG feature file size overflow"))?;
    let descriptor_capacity = records
        .len()
        .checked_mul(DESCRIPTOR_BYTES)
        .and_then(|size| size.checked_add(8))
        .ok_or_else(|| fail("OpenMVG descriptor file size overflow"))?;
    if feature_capacity
        .checked_add(descriptor_capacity)
        .is_none_or(|size| size > MAX_REGION_FILE_BYTES)
    {
        return Err(fail("OpenMVG region files exceed the bounded output size"));
    }
    let mut features = String::with_capacity(feature_capacity);
    let mut descriptors = Vec::with_capacity(descriptor_capacity);
    descriptors.extend_from_slice(&(records.len() as u64).to_le_bytes());
    for record in records {
        use std::fmt::Write as _;
        writeln!(
            &mut features,
            "{} {} {} {}",
            cpp_default_float(record.x),
            cpp_default_float(record.y),
            cpp_default_float(record.scale),
            cpp_default_float(record.orientation),
        )
        .expect("writing to String cannot fail");
        descriptors.extend_from_slice(&record.descriptor);
    }
    Ok((features.into_bytes(), descriptors))
}

/// Write one OpenMVG feature/descriptor pair. `basename` must be a plain file
/// stem because OpenMVG derives the companion filenames from the image stem.
pub fn write_sift_regions(
    directory: &Path,
    basename: &str,
    features: &GpuVlFeatFeatureSet,
) -> Result<()> {
    if basename.is_empty()
        || basename == "."
        || basename == ".."
        || !basename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err(fail(
            "OpenMVG feature basename must be a plain filename stem",
        ));
    }
    if features.features.len() > MAX_REGION_COUNT {
        return Err(fail(
            "GPU SIFT region count exceeds the bounded OpenMVG file limit",
        ));
    }
    let records = features
        .features
        .iter()
        .map(|feature| SiftRegionRecord {
            x: feature.keypoint.x,
            y: feature.keypoint.y,
            scale: feature.keypoint.sigma,
            orientation: feature.orientation,
            descriptor: feature.descriptor,
        })
        .collect::<Vec<_>>();
    let (feature_bytes, descriptor_bytes) = encode_sift_regions(&records)?;
    atomic_write_pair(
        directory,
        &format!("{basename}.feat"),
        &feature_bytes,
        &format!("{basename}.desc"),
        &descriptor_bytes,
    )
}

/// Decode each OpenMVG view, run the pinned VLFeat profile on the shared GPU,
/// and write the resulting `.feat`/`.desc` files. The source PNG decode is
/// codec IO; grayscale conversion, scale-space, localization, orientation,
/// and descriptor pixels are GPU work. CPU receives only bounded feature
/// records needed by OpenMVG's file ABI and the GPU matcher.
pub fn produce_gpu_camera_regions(
    sfm_data_path: &Path,
    images_dir: &Path,
    matches_dir: &Path,
    max_views: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuCameraRegions> {
    use std::io::Read as _;

    let metadata = fs::symlink_metadata(sfm_data_path).map_err(fail)?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_SFM_DATA_BYTES {
        return Err(fail("OpenMVG SfM_Data exceeds the bounded input size"));
    }
    let sfm_file = fs::File::open(sfm_data_path).map_err(fail)?;
    let mut sfm_bytes = Vec::with_capacity(metadata.len() as usize);
    sfm_file
        .take(MAX_SFM_DATA_BYTES + 1)
        .read_to_end(&mut sfm_bytes)
        .map_err(fail)?;
    if sfm_bytes.len() as u64 > MAX_SFM_DATA_BYTES {
        return Err(fail("OpenMVG SfM_Data exceeds the bounded input size"));
    }
    let document: serde_json::Value = serde_json::from_slice(&sfm_bytes).map_err(fail)?;
    let entries = document
        .get("views")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| fail("OpenMVG SfM_Data has no view array"))?;
    validate_camera_view_count(entries.len(), max_views)?;

    let mut indexed = Vec::with_capacity(entries.len());
    for entry in entries {
        let id = entry
            .get("key")
            .and_then(serde_json::Value::as_u64)
            .and_then(|id| u32::try_from(id).ok())
            .ok_or_else(|| fail("OpenMVG view ID is invalid"))?;
        let data = entry
            .get("value")
            .and_then(|value| value.get("ptr_wrapper"))
            .and_then(|wrapper| wrapper.get("data"))
            .ok_or_else(|| fail("OpenMVG view metadata is missing"))?;
        let filename = data
            .get("filename")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| fail("OpenMVG view filename is invalid"))?;
        let width = data
            .get("width")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| fail("OpenMVG view width is invalid"))?;
        let height = data
            .get("height")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| fail("OpenMVG view height is invalid"))?;
        if filename.is_empty()
            || Path::new(filename)
                .file_name()
                .and_then(|name| name.to_str())
                != Some(filename)
            || Path::new(filename).extension().is_none()
            || width == 0
            || height == 0
            || u64::from(width) * u64::from(height) > 1920 * 1080
        {
            return Err(fail(
                "OpenMVG view exceeds the supported image metadata bounds",
            ));
        }
        indexed.push((id, filename.to_owned(), width, height));
    }
    indexed.sort_by_key(|(id, _, _, _)| *id);
    if indexed
        .iter()
        .enumerate()
        .any(|(ordinal, (id, _, _, _))| *id != ordinal as u32)
    {
        return Err(fail(
            "OpenMVG view IDs must be contiguous for ordered Camera matching",
        ));
    }

    let mut views = Vec::with_capacity(indexed.len());
    let mut total_features = 0usize;
    let mut timings = GpuCameraFeatureTimings::default();
    for (id, filename, width, height) in indexed {
        if cancelled() {
            return Err(fail("GPU Camera feature extraction cancelled"));
        }
        let view_started = Instant::now();
        let image_path = images_dir.join(&filename);
        let phase_started = Instant::now();
        let (decoded, identity) = crate::media::decode_gpu_source_with_key(&image_path)?;
        timings.decode_us += phase_started.elapsed().as_micros();
        if decoded.width != width || decoded.height != height {
            return Err(fail(format!(
                "Decoded OpenMVG view dimensions changed for {filename}"
            )));
        }
        let phase_started = Instant::now();
        let scale_space = crate::gpu_sift::build_vlfeat_scale_space(&decoded, cancelled)?;
        timings.scale_space_us += phase_started.elapsed().as_micros();
        let phase_started = Instant::now();
        let keypoints = crate::gpu_vl_sift::detect_localize(
            &scale_space,
            crate::gpu_vl_sift::VlFeatParams::default(),
            cancelled,
        )?;
        timings.localize_us += phase_started.elapsed().as_micros();
        let phase_started = Instant::now();
        let features =
            crate::gpu_vl_sift_features::compute_features(&scale_space, &keypoints, cancelled)?;
        timings.describe_us += phase_started.elapsed().as_micros();
        if crate::media::gpu_source_cache_key(&image_path)? != identity {
            return Err(fail("Camera view changed during GPU feature extraction"));
        }
        total_features = total_features
            .checked_add(features.features.len())
            .ok_or_else(|| fail("GPU Camera feature count overflow"))?;
        if total_features > MAX_GPU_CAMERA_FEATURES {
            return Err(fail(
                "GPU Camera feature set exceeds the CascadeHasher descriptor limit",
            ));
        }
        let basename = Path::new(&filename)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| fail("OpenMVG image filename has no valid stem"))?;
        let phase_started = Instant::now();
        write_sift_regions(matches_dir, basename, &features)?;
        timings.serialize_us += phase_started.elapsed().as_micros();
        let view_elapsed = view_started.elapsed().as_micros();
        if timings.view_count == 0 {
            timings.first_view_us = view_elapsed;
        } else {
            timings.later_views_us += view_elapsed;
        }
        timings.view_count += 1;
        views.push(CameraViewFeatures { id, features });
    }
    let describer_path = matches_dir.join("image_describer.json");
    if describer_path.exists() {
        return Err(fail(
            "OpenMVG image_describer.json already exists; refusing to overwrite it",
        ));
    }
    atomic_write_one(&describer_path, OPENMVG_SIFT_DESCRIBER_JSON.as_bytes())?;
    Ok(GpuCameraRegions { views, timings })
}

/// Run OpenMVG 2.1's `AUTO` CascadeHasher matching for the contiguous frame
/// pairs, then write bounded pairwise match text for the pinned geometric
/// filter. Descriptor distance and ratio tests stay on the GPU; only integer
/// indices return to CPU for serialization.
pub fn match_gpu_camera_auto(
    regions: &GpuCameraRegions,
    overlap: u8,
    output_path: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuCameraMatchReport> {
    if !(1..=32).contains(&overlap)
        || regions.views.len() < 2
        || regions.views.len() > super::MAX_POSES
    {
        return Err(fail("GPU Camera AUTO match bounds are invalid"));
    }
    if output_path.exists() {
        return Err(fail(
            "GPU Camera match output already exists; refusing to overwrite it",
        ));
    }
    if regions
        .views
        .iter()
        .enumerate()
        .any(|(index, view)| view.id != index as u32)
    {
        return Err(fail("GPU Camera view order no longer matches OpenMVG IDs"));
    }
    let feature_views = regions
        .views
        .iter()
        .map(|view| &view.features)
        .collect::<Vec<_>>();
    let global_mean = crate::gpu_vl_sift_cascade::global_zero_mean(&feature_views, cancelled)?;
    let projections = crate::gpu_vl_sift_cascade::CascadeProjectionSet::from_bundled_asset()?;
    let mut hash_views = Vec::with_capacity(regions.views.len());
    for view in &regions.views {
        if cancelled() {
            return Err(fail("GPU Camera AUTO matching cancelled"));
        }
        if view.features.features.is_empty() {
            hash_views.push(None);
        } else {
            hash_views.push(Some(crate::gpu_vl_sift_cascade::hash_view(
                &view.features,
                &global_mean,
                &projections,
                cancelled,
            )?));
        }
    }

    let expected_pair_count = (0..regions.views.len())
        .map(|left| (regions.views.len() - left - 1).min(overlap as usize))
        .sum::<usize>();
    if expected_pair_count > MAX_PAIR_COUNT {
        return Err(fail("OpenMVG pair count exceeds the bounded output limit"));
    }
    let mut pair_matches = BTreeMap::new();
    let mut pair_count = 0usize;
    let mut match_count = 0usize;
    for left in 0..regions.views.len() {
        for right in left + 1..(left + 1 + overlap as usize).min(regions.views.len()) {
            if cancelled() {
                return Err(fail("GPU Camera AUTO matching cancelled"));
            }
            pair_count += 1;
            let Some(query) = hash_views[right].as_ref() else {
                continue;
            };
            let Some(database) = hash_views[left].as_ref() else {
                continue;
            };
            let indices =
                crate::gpu_vl_sift_cascade::match_cascade(query, database, 0.8, cancelled)?;
            ensure_match_output_budget(
                pair_count,
                match_count
                    .checked_add(indices.len())
                    .ok_or_else(|| fail("GPU Camera match count overflow"))?,
            )?;
            let left_features = &regions.views[left].features.features;
            let right_features = &regions.views[right].features.features;
            let matches = indices
                .into_iter()
                .map(|(query_index, database_index)| {
                    let query_index = query_index as usize;
                    let database_index = database_index as usize;
                    let query_feature = right_features.get(query_index).ok_or_else(|| {
                        fail("GPU CascadeHasher returned an invalid query feature index")
                    })?;
                    let database_feature = left_features.get(database_index).ok_or_else(|| {
                        fail("GPU CascadeHasher returned an invalid database feature index")
                    })?;
                    if !query_feature.keypoint.x.is_finite()
                        || !query_feature.keypoint.y.is_finite()
                        || !database_feature.keypoint.x.is_finite()
                        || !database_feature.keypoint.y.is_finite()
                    {
                        return Err(fail("GPU Camera match has nonfinite feature coordinates"));
                    }
                    Ok((database_index as u32, query_index as u32))
                })
                .collect::<Result<Vec<_>>>()?;
            match_count = match_count
                .checked_add(matches.len())
                .ok_or_else(|| fail("GPU Camera match count overflow"))?;
            ensure_match_output_budget(pair_count, match_count)?;
            pair_matches.insert((regions.views[left].id, regions.views[right].id), matches);
        }
    }
    let feature_counts = regions
        .views
        .iter()
        .map(|view| (view.id, view.features.features.len()))
        .collect::<BTreeMap<_, _>>();
    write_pairwise_matches_text_bounded(output_path, &pair_matches, &feature_counts)?;
    Ok(GpuCameraMatchReport {
        view_count: regions.views.len(),
        feature_count: feature_counts.values().sum(),
        pair_count,
        match_count,
    })
}

fn validate_camera_view_count(view_count: usize, max_views: usize) -> Result<()> {
    if view_count == 0 || max_views == 0 || max_views > super::MAX_POSES || view_count > max_views {
        return Err(fail("GPU Camera view count exceeds the configured bound"));
    }
    Ok(())
}

fn ensure_match_output_budget(pair_count: usize, match_count: usize) -> Result<()> {
    let estimated_bytes = pair_count.checked_mul(30).and_then(|headers| {
        match_count
            .checked_mul(22)
            .and_then(|rows| headers.checked_add(rows))
    });
    if pair_count > MAX_PAIR_COUNT || match_count > MAX_MATCH_RECORDS {
        return Err(fail(
            "OpenMVG match output exceeds the bounded record limit",
        ));
    }
    if estimated_bytes.is_none_or(|bytes| bytes > MAX_MATCH_FILE_BYTES) {
        return Err(fail("OpenMVG match text exceeds the bounded output size"));
    }
    Ok(())
}

/// Encode `PairWiseMatches` text accepted by OpenMVG's `Load` function. The
/// match index pair is `(left_feature, right_feature)` for image IDs `left <
/// right`; each list is sorted/deduplicated to mirror `IndMatch` handling.
pub fn encode_pairwise_matches_text(
    pairs: &BTreeMap<(u32, u32), Vec<(u32, u32)>>,
) -> Result<Vec<u8>> {
    let capacity = bounded_match_text_capacity(pairs)?;
    encode_pairwise_matches_text_checked(pairs, capacity, None)
}

/// Encode matches while checking every view and feature index against the
/// feature counts that were serialized for those views.
pub fn encode_pairwise_matches_text_bounded(
    pairs: &BTreeMap<(u32, u32), Vec<(u32, u32)>>,
    feature_counts: &BTreeMap<u32, usize>,
) -> Result<Vec<u8>> {
    let capacity = bounded_match_text_capacity(pairs)?;
    encode_pairwise_matches_text_checked(pairs, capacity, Some(feature_counts))
}

fn bounded_match_text_capacity(pairs: &BTreeMap<(u32, u32), Vec<(u32, u32)>>) -> Result<usize> {
    if pairs.len() > MAX_PAIR_COUNT {
        return Err(fail("OpenMVG pair count exceeds the bounded output limit"));
    }
    let raw_matches = pairs
        .values()
        .try_fold(0usize, |total, matches| total.checked_add(matches.len()));
    let raw_matches = raw_matches.ok_or_else(|| fail("OpenMVG match count overflow"))?;
    if raw_matches > MAX_MATCH_RECORDS {
        return Err(fail("OpenMVG match count exceeds the bounded output limit"));
    }
    // u32 values need at most ten digits. Each match row and pair header is
    // therefore at most 22 bytes; the count line needs at most eight.
    raw_matches
        .checked_mul(22)
        .and_then(|bytes| {
            pairs
                .len()
                .checked_mul(30)
                .and_then(|headers| bytes.checked_add(headers))
        })
        .filter(|bytes| *bytes <= MAX_MATCH_FILE_BYTES)
        .ok_or_else(|| fail("OpenMVG match text exceeds the bounded output size"))
}

fn encode_pairwise_matches_text_checked(
    pairs: &BTreeMap<(u32, u32), Vec<(u32, u32)>>,
    capacity: usize,
    feature_counts: Option<&BTreeMap<u32, usize>>,
) -> Result<Vec<u8>> {
    let mut output = String::with_capacity(capacity);
    for (&(left, right), matches) in pairs {
        if left >= right {
            return Err(fail("OpenMVG image pair IDs must be strictly increasing"));
        }
        let counts = if let Some(counts) = feature_counts {
            let left_count = counts
                .get(&left)
                .ok_or_else(|| fail("OpenMVG match references an unknown left view ID"))?;
            let right_count = counts
                .get(&right)
                .ok_or_else(|| fail("OpenMVG match references an unknown right view ID"))?;
            Some((*left_count, *right_count))
        } else {
            None
        };
        if matches.iter().any(|(left_index, right_index)| {
            counts.is_some_and(|(left_count, right_count)| {
                *left_index as usize >= left_count || *right_index as usize >= right_count
            })
        }) {
            return Err(fail(
                "OpenMVG match feature index is outside its serialized view",
            ));
        }
        let mut sorted = matches.clone();
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.is_empty() {
            continue;
        }
        use std::fmt::Write as _;
        writeln!(&mut output, "{left} {right}").expect("writing to String cannot fail");
        writeln!(&mut output, "{}", sorted.len()).expect("writing to String cannot fail");
        for (left_feature, right_feature) in sorted {
            writeln!(&mut output, "{left_feature} {right_feature}")
                .expect("writing to String cannot fail");
        }
    }
    if output.len() > MAX_MATCH_FILE_BYTES {
        return Err(fail("OpenMVG match text exceeds the bounded output size"));
    }
    Ok(output.into_bytes())
}

pub fn write_pairwise_matches_text(
    path: &Path,
    pairs: &BTreeMap<(u32, u32), Vec<(u32, u32)>>,
) -> Result<()> {
    let bytes = encode_pairwise_matches_text(pairs)?;
    if bytes.len() > MAX_MATCH_FILE_BYTES {
        return Err(fail("OpenMVG match file exceeds the bounded output size"));
    }
    atomic_write_one(path, &bytes)
}

pub fn write_pairwise_matches_text_bounded(
    path: &Path,
    pairs: &BTreeMap<(u32, u32), Vec<(u32, u32)>>,
    feature_counts: &BTreeMap<u32, usize>,
) -> Result<()> {
    let bytes = encode_pairwise_matches_text_bounded(pairs, feature_counts)?;
    atomic_write_one(path, &bytes)
}

fn atomic_write_pair(
    directory: &Path,
    first_name: &str,
    first: &[u8],
    second_name: &str,
    second: &[u8],
) -> Result<()> {
    let total = first
        .len()
        .checked_add(second.len())
        .ok_or_else(|| fail("OpenMVG region output size overflow"))?;
    if total > MAX_REGION_FILE_BYTES {
        return Err(fail("OpenMVG region files exceed the bounded output size"));
    }
    let first_path = directory.join(first_name);
    let second_path = directory.join(second_name);
    ensure_new_regular_outputs(&[&first_path, &second_path])?;
    let stage_dir = create_staging_dir(directory)?;
    let stage_first = stage_dir.join(first_name);
    let stage_second = stage_dir.join(second_name);
    let result = (|| {
        fs::write(&stage_first, first).map_err(fail)?;
        fs::write(&stage_second, second).map_err(fail)?;
        fs::hard_link(&stage_first, &first_path).map_err(fail)?;
        if let Err(error) = fs::hard_link(&stage_second, &second_path) {
            let _ = fs::remove_file(&first_path);
            return Err(fail(error));
        }
        fs::remove_file(&stage_first).map_err(fail)?;
        fs::remove_file(&stage_second).map_err(fail)?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(&stage_dir);
    result
}

fn atomic_write_one(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| fail("OpenMVG output path has no filename"))?
        .to_string_lossy()
        .into_owned();
    ensure_new_regular_outputs(&[path])?;
    let stage_dir = create_staging_dir(parent)?;
    let stage_path = stage_dir.join(&name);
    let result = fs::write(&stage_path, bytes)
        .map_err(fail)
        .and_then(|()| fs::hard_link(&stage_path, path).map_err(fail));
    let _ = fs::remove_dir_all(&stage_dir);
    result
}

fn create_staging_dir(parent: &Path) -> Result<PathBuf> {
    for _ in 0..8 {
        let id = STAGING_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".aetherflow-gpu-stage-{}-{id}", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(fail(error)),
        }
    }
    Err(fail(
        "Could not allocate a unique OpenMVG staging directory",
    ))
}

fn ensure_new_regular_outputs(paths: &[&Path]) -> Result<()> {
    for path in paths {
        match fs::symlink_metadata(path) {
            Ok(_) => return Err(fail("Refusing to overwrite an existing OpenMVG output")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(fail(error)),
        }
    }
    Ok(())
}

fn cpp_default_float(value: f32) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let exponent = value.abs().log10().floor() as i32;
    if !(-4..6).contains(&exponent) {
        let scientific = format!("{value:.5e}");
        let (mantissa, exponent_text) = scientific.split_once('e').unwrap();
        let exponent_value = exponent_text.parse::<i32>().unwrap_or(0);
        return format!("{}e{:+03}", trim_decimal_zeros(mantissa), exponent_value);
    }
    let decimals = (5 - exponent).max(0) as usize;
    trim_decimal_zeros(&format!("{value:.decimals$}"))
}

fn trim_decimal_zeros(value: &str) -> String {
    if !value.contains('.') {
        return value.to_owned();
    }
    value.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_camera_view_limit_is_not_the_sandbox_broker_limit() {
        assert!(validate_camera_view_count(49, super::super::MAX_POSES).is_ok());
        assert!(validate_camera_view_count(49, crate::camera_broker::MAX_FRAMES).is_err());
        assert!(
            validate_camera_view_count(super::super::MAX_POSES, super::super::MAX_POSES).is_ok()
        );
        assert!(
            validate_camera_view_count(super::super::MAX_POSES + 1, super::super::MAX_POSES)
                .is_err()
        );
    }

    #[test]
    fn sift_region_encoding_uses_openmvg_count_and_record_layout() {
        let mut descriptor = [0u8; DESCRIPTOR_BYTES];
        descriptor[0] = 17;
        descriptor[127] = 255;
        #[expect(
            clippy::approx_constant,
            reason = "Pinned SIFT serialization fixture; preserve this exact input/output pair"
        )]
        let records = [SiftRegionRecord {
            x: 12.345678,
            y: 0.000123456,
            scale: 1.25,
            orientation: 6.283185,
            descriptor,
        }];
        let (features, descriptors) = encode_sift_regions(&records).unwrap();
        assert_eq!(
            String::from_utf8(features).unwrap(),
            "12.3457 0.000123456 1.25 6.28319\n"
        );
        assert_eq!(&descriptors[..8], &1u64.to_le_bytes());
        assert_eq!(&descriptors[8..], &descriptor);
    }

    #[test]
    fn pairwise_text_is_sorted_deduplicated_and_omits_empty_pairs() {
        let pairs = BTreeMap::from([((2, 3), vec![]), ((0, 2), vec![(9, 2), (3, 1), (9, 2)])]);
        assert_eq!(
            String::from_utf8(encode_pairwise_matches_text(&pairs).unwrap()).unwrap(),
            "0 2\n2\n3 1\n9 2\n"
        );
    }

    #[test]
    fn bounded_pair_encoder_rejects_unknown_views_and_feature_indices() {
        let pairs = BTreeMap::from([((3, 8), vec![(0, 1)])]);
        assert!(encode_pairwise_matches_text_bounded(&pairs, &BTreeMap::from([(3, 1)])).is_err());
        assert!(
            encode_pairwise_matches_text_bounded(&pairs, &BTreeMap::from([(3, 1), (8, 1)]))
                .is_err()
        );
        assert!(encode_pairwise_matches_text_bounded(
            &BTreeMap::from([((8, 3), vec![(0, 0)])]),
            &BTreeMap::from([(3, 1), (8, 1)])
        )
        .is_err());
    }

    #[test]
    fn default_float_matches_openmvg_general_format_boundaries() {
        assert_eq!(cpp_default_float(1.0e-5), "1e-05");
        assert_eq!(cpp_default_float(1.0e-4), "0.0001");
        assert_eq!(cpp_default_float(1.0e6), "1e+06");
        assert_eq!(cpp_default_float(-0.0), "0");
    }

    #[test]
    fn region_pair_writer_refuses_collisions_without_partial_outputs() {
        let directory = temporary_directory();
        let first = directory.join("view.feat");
        fs::write(&first, b"owned").unwrap();
        let result = atomic_write_pair(&directory, "view.feat", b"new", "view.desc", b"desc");
        assert!(result.is_err());
        assert_eq!(fs::read(&first).unwrap(), b"owned");
        assert!(!directory.join("view.desc").exists());
        assert_eq!(
            fs::read_dir(&directory).unwrap().count(),
            1,
            "staging directory must be removed after refusal"
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn region_pair_writer_publishes_both_files_and_cleans_staging() {
        let directory = temporary_directory();
        atomic_write_pair(
            &directory,
            "view.feat",
            b"features",
            "view.desc",
            b"descriptors",
        )
        .unwrap();
        assert_eq!(fs::read(directory.join("view.feat")).unwrap(), b"features");
        assert_eq!(
            fs::read(directory.join("view.desc")).unwrap(),
            b"descriptors"
        );
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
        fs::remove_dir_all(directory).unwrap();
    }

    fn temporary_directory() -> PathBuf {
        let id = STAGING_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "aetherflow-gpu-bridge-test-{}-{id}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    struct NativeTempRoot(PathBuf);

    impl Drop for NativeTempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    #[ignore = "requires native GPU and pinned OpenMVG 2.1 GeometricFilter"]
    fn native_gpu_regions_and_auto_matches_load_for_translated_views() {
        use std::{
            path::Path,
            process::Command,
            time::{SystemTime, UNIX_EPOCH},
        };

        let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
        let runtime = repository.join(".tooling/openmvg-runtime-v2.1/bin");
        let image_listing = runtime.join("openMVG_main_SfMInit_ImageListing");
        let geometric_filter = runtime.join("openMVG_main_GeometricFilter");
        let sensor_db = repository
            .join(".tooling/openmvg-runtime-v2.1/share/openMVG/sensor_width_camera_database.txt");
        let fixture = repository.join("examples/roto/astronaut.png");
        assert!(image_listing.is_file() && geometric_filter.is_file() && sensor_db.is_file());
        assert!(fixture.is_file());

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after epoch")
            .as_nanos();
        let temp = NativeTempRoot(std::env::temp_dir().join(format!(
            "afs-gpu-openmvg-interop-{}-{unique}",
            std::process::id()
        )));
        let images = temp.0.join("images");
        let matches = temp.0.join("matches");
        fs::create_dir_all(&images).unwrap();
        fs::create_dir_all(&matches).unwrap();
        fs::copy(&fixture, images.join("left.png")).unwrap();
        let source_image = image::open(&fixture).unwrap().to_rgb8();
        let mut translated = image::RgbImage::from_pixel(
            source_image.width(),
            source_image.height(),
            image::Rgb([0, 0, 0]),
        );
        image::imageops::overlay(&mut translated, &source_image, 9, 6);
        translated.save(images.join("right.png")).unwrap();

        let run = |binary: &Path, args: &[&std::ffi::OsStr]| {
            let result = Command::new(binary)
                .args(args)
                .env("OMP_NUM_THREADS", "1")
                .output()
                .unwrap_or_else(|error| panic!("failed to run {}: {error}", binary.display()));
            assert!(
                result.status.success(),
                "{} failed:\n{}\n{}",
                binary.display(),
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
        };
        run(
            &image_listing,
            &[
                "-i".as_ref(),
                images.as_os_str(),
                "-o".as_ref(),
                matches.as_os_str(),
                "-d".as_ref(),
                sensor_db.as_os_str(),
                "-f".as_ref(),
                "1000".as_ref(),
                "-c".as_ref(),
                "1".as_ref(),
            ],
        );

        let sfm_path = matches.join("sfm_data.json");
        let scene: serde_json::Value =
            serde_json::from_slice(&fs::read(&sfm_path).unwrap()).unwrap();
        let views = scene["views"].as_array().expect("ImageListing views");
        let mut view_ids = BTreeMap::<String, u32>::new();
        let mut view_sizes = BTreeMap::<u32, (u32, u32)>::new();
        for entry in views {
            let id = entry["key"].as_u64().expect("OpenMVG view key") as u32;
            let data = &entry["value"]["ptr_wrapper"]["data"];
            let filename = data["filename"].as_str().expect("view filename");
            assert!(view_ids.insert(filename.to_owned(), id).is_none());
            view_sizes.insert(
                id,
                (
                    data["width"].as_u64().unwrap() as u32,
                    data["height"].as_u64().unwrap() as u32,
                ),
            );
        }
        let left_id = *view_ids.get("left.png").expect("left source view ID");
        let right_id = *view_ids.get("right.png").expect("right source view ID");
        assert_ne!(left_id, right_id);
        let image_pairs = (left_id.min(right_id), left_id.max(right_id));
        assert!(view_sizes
            .values()
            .all(|(width, height)| *width > 0 && *height > 0));

        let regions =
            produce_gpu_camera_regions(&sfm_path, &images, &matches, 2, &|| false).unwrap();
        let feature_counts = BTreeMap::from([
            (
                left_id,
                fs::read_to_string(matches.join("left.feat"))
                    .unwrap()
                    .lines()
                    .count(),
            ),
            (
                right_id,
                fs::read_to_string(matches.join("right.feat"))
                    .unwrap()
                    .lines()
                    .count(),
            ),
        ]);
        let matches_path = matches.join("gpu_auto_putative.txt");
        let report = match_gpu_camera_auto(&regions, 1, &matches_path, &|| false).unwrap();
        assert_eq!(report.view_count, 2);
        assert!(report.feature_count > 64);
        assert_eq!(report.pair_count, 1);
        assert!(
            report.match_count >= 8,
            "expected enough GPU AUTO matches for homography"
        );
        for basename in ["left", "right"] {
            assert!(matches.join(format!("{basename}.feat")).is_file());
            assert!(matches.join(format!("{basename}.desc")).is_file());
        }
        assert!(matches.join("image_describer.json").is_file());
        let match_bytes = fs::read(&matches_path).unwrap();
        assert!(!match_bytes.is_empty());

        let filtered_path = matches.join("gpu_auto_geometric.txt");
        run(
            &geometric_filter,
            &[
                "-i".as_ref(),
                sfm_path.as_os_str(),
                "-m".as_ref(),
                matches_path.as_os_str(),
                "-o".as_ref(),
                filtered_path.as_os_str(),
                "-g".as_ref(),
                "h".as_ref(),
            ],
        );
        let filtered = fs::read_to_string(&filtered_path).unwrap();
        let filtered_values = filtered
            .split_whitespace()
            .map(|value| value.parse::<u64>().expect("OpenMVG match output integer"))
            .collect::<Vec<_>>();
        let mut cursor = 0usize;
        let mut accepted = BTreeMap::<(u32, u32), usize>::new();
        while cursor < filtered_values.len() {
            assert!(
                cursor + 3 <= filtered_values.len(),
                "truncated OpenMVG pair header"
            );
            let left = u32::try_from(filtered_values[cursor]).unwrap();
            let right = u32::try_from(filtered_values[cursor + 1]).unwrap();
            let count = usize::try_from(filtered_values[cursor + 2]).unwrap();
            cursor += 3;
            assert!(left < right, "GeometricFilter pair IDs must be ordered");
            assert_eq!((left, right), image_pairs);
            assert!(count > 0, "GeometricFilter emitted an empty pair");
            let left_count = feature_counts[&left];
            let right_count = feature_counts[&right];
            assert!(cursor + count * 2 <= filtered_values.len());
            for _ in 0..count {
                let left_index = usize::try_from(filtered_values[cursor]).unwrap();
                let right_index = usize::try_from(filtered_values[cursor + 1]).unwrap();
                cursor += 2;
                assert!(left_index < left_count && right_index < right_count);
            }
            accepted.insert((left, right), count);
        }
        assert!(
            accepted.get(&image_pairs).copied().unwrap_or_default() >= 8,
            "pinned GeometricFilter accepted too few valid correspondences: {accepted:?}"
        );
        assert_eq!(view_sizes.len(), 2);
    }
}
