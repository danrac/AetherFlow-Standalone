//! Extract a bounded, timestamped camera-solve sample from one sequential
//! FFmpeg decode. The selected frames retain their source PTS in the manifest.
use aetherflow_headless::document::Time;
use serde::Serialize;
use serde_json::Value;
use std::{fs, path::PathBuf, process::Command};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    source: String,
    source_size: [u32; 2],
    analysis_size: [u32; 2],
    sample_fps: i64,
    source_start_seconds: i64,
    samples: Vec<Sample>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    output_index: usize,
    requested: Time,
    pts: Time,
    pts_seconds: f64,
}

fn fail(message: impl std::fmt::Display) -> Box<dyn std::error::Error> {
    message.to_string().into()
}

fn binary(variable: &str, fallback: &str) -> std::ffi::OsString {
    std::env::var_os(variable).unwrap_or_else(|| fallback.into())
}

type ProbeInfo = (u32, u32, i64, i64, i64);

fn probe(source: &std::path::Path) -> Result<ProbeInfo, Box<dyn std::error::Error>> {
    let result = Command::new(binary("AFS_FFPROBE", "ffprobe"))
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(source)
        .output()?;
    if !result.status.success() {
        return Err(fail(String::from_utf8_lossy(&result.stderr)));
    }
    let value: Value = serde_json::from_slice(&result.stdout)?;
    let stream = value["streams"]
        .as_array()
        .and_then(|streams| streams.first())
        .ok_or("ffprobe found no video stream")?;
    let width = stream["width"].as_u64().ok_or("missing video width")? as u32;
    let height = stream["height"].as_u64().ok_or("missing video height")? as u32;
    let time_base = stream["time_base"]
        .as_str()
        .ok_or("missing video time base")?;
    let (num, den) = time_base.split_once('/').ok_or("invalid video time base")?;
    let num: i64 = num.parse()?;
    let den: i64 = den.parse()?;
    if num <= 0 || den <= 0 {
        return Err(fail("unsupported video time base"));
    }
    Ok((
        width,
        height,
        num,
        den,
        stream["start_pts"].as_i64().unwrap_or(0),
    ))
}

fn showinfo_pts(stderr: &[u8]) -> Result<Vec<i64>, Box<dyn std::error::Error>> {
    let log = String::from_utf8_lossy(stderr);
    let mut rows = Vec::new();
    for line in log
        .lines()
        .filter(|line| line.contains("Parsed_showinfo") && line.contains(" n:"))
    {
        let (_, rest) = line
            .split_once(" pts:")
            .ok_or("FFmpeg showinfo omitted frame PTS")?;
        let pts = rest
            .split_whitespace()
            .next()
            .ok_or("FFmpeg showinfo has malformed PTS")?;
        rows.push(pts.parse::<i64>()?);
    }
    Ok(rows)
}

fn source_frame_pts(source: &std::path::Path) -> Result<Vec<i64>, Box<dyn std::error::Error>> {
    let result = Command::new(binary("AFS_FFPROBE", "ffprobe"))
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_frames",
            "-show_entries",
            "frame=best_effort_timestamp",
            "-of",
            "json",
        ])
        .arg(source)
        .output()?;
    if !result.status.success() {
        return Err(fail(String::from_utf8_lossy(&result.stderr)));
    }
    let value: Value = serde_json::from_slice(&result.stdout)?;
    let pts = value["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|frame| {
            frame["best_effort_timestamp"]
                .as_i64()
                .or_else(|| frame["best_effort_timestamp"].as_str()?.parse::<i64>().ok())
        })
        .collect::<Vec<_>>();
    Ok(pts)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let source = PathBuf::from(args.next().ok_or(
        "usage: extract_camera_solve_frames SOURCE.MOV IMAGE_DIRECTORY FRAME_MAP.json [COUNT]",
    )?)
    .canonicalize()?;
    let image_dir = PathBuf::from(args.next().ok_or("missing image directory")?);
    let map_path = PathBuf::from(args.next().ok_or("missing frame-map path")?);
    let count = args.next().map_or(Ok(40_usize), |value| value.parse())?;
    let sample_fps = args.next().map_or(Ok(2_i64), |value| value.parse())?;
    let source_start_seconds = args.next().map_or(Ok(0_i64), |value| value.parse())?;
    if count == 0 || count > aetherflow_headless::camera_solve::MAX_POSES {
        return Err(fail(format!(
            "frame count must be in 1..={}",
            aetherflow_headless::camera_solve::MAX_POSES
        )));
    }
    if !(1..=30).contains(&sample_fps) || source_start_seconds < 0 {
        return Err(fail(
            "sample fps must be 1..=30 and source start must be nonnegative",
        ));
    }
    fs::create_dir_all(&image_dir)?;
    for index in 0..count {
        let output = image_dir.join(format!("afs_{index:05}.png"));
        if output.exists() {
            return Err(fail(format!("refusing to overwrite {}", output.display())));
        }
    }

    let (width, height, time_base_num, time_base_den, start_pts) = probe(&source)?;
    let source_pts = source_frame_pts(&source)?;
    if source_pts.is_empty() {
        return Err(fail("ffprobe did not return source frame timestamps"));
    }
    // FFmpeg's fps filter decodes once and selects the nearest source image
    // for each requested time. We independently map each output time to the
    // nearest best-effort source PTS reported by ffprobe.
    let mut actual_pts = Vec::with_capacity(count);
    for index in 0..count {
        let target_num = (source_start_seconds * sample_fps + index as i64)
            .checked_mul(time_base_den)
            .ok_or("requested timestamp overflow")?;
        let target_den = sample_fps * time_base_num;
        let nearest = source_pts
            .iter()
            .copied()
            .min_by_key(|pts| {
                let delta = (*pts - start_pts) * target_den - target_num;
                delta.abs()
            })
            .ok_or("source has no timestamped frames")?;
        actual_pts.push(nearest);
    }
    let first = source_start_seconds as f64;
    let filter = format!(
        "trim=start={first:.9},setpts=PTS-STARTPTS,fps=fps={sample_fps}:round=near,scale=w='min(1920,iw)':h='min(1080,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos,setsar=1,showinfo"
    );
    let result = Command::new(binary("AFS_FFMPEG", "ffmpeg"))
        .args(["-hide_banner", "-nostats", "-loglevel", "info", "-i"])
        .arg(&source)
        .args(["-map", "0:v:0", "-vf"])
        .arg(filter)
        .args(["-frames:v"])
        .arg(count.to_string())
        .args(["-fps_mode", "passthrough", "-start_number", "0", "-y"])
        .arg(image_dir.join("afs_%05d.png"))
        .output()?;
    if !result.status.success() {
        return Err(fail(String::from_utf8_lossy(&result.stderr)));
    }
    let decoded_count = showinfo_pts(&result.stderr)?.len();
    if decoded_count != count {
        return Err(fail(format!(
            "source produced {decoded_count} timestamped frames; {count} requested"
        )));
    }
    let analysis_size = image::image_dimensions(image_dir.join("afs_00000.png"))?;
    let samples = actual_pts
        .into_iter()
        .enumerate()
        .map(|(index, pts)| {
            let pts = Time::new(
                pts.checked_mul(time_base_num).ok_or("frame PTS overflow")?,
                time_base_den,
            )?;
            Ok(Sample {
                output_index: index,
                requested: Time::new(index as i64 + source_start_seconds * sample_fps, sample_fps)?,
                pts_seconds: pts.seconds(),
                pts,
            })
        })
        .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?;
    let manifest = Manifest {
        source: source.display().to_string(),
        source_size: [width, height],
        analysis_size: [analysis_size.0, analysis_size.1],
        sample_fps,
        source_start_seconds,
        samples,
    };
    fs::write(map_path, serde_json::to_vec_pretty(&manifest)?)?;
    eprintln!(
        "sequential decode: {} timestamped frames from {} at {} fps",
        count,
        source.display(),
        sample_fps
    );
    Ok(())
}
