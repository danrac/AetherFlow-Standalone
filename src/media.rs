//! Bounded file-backed sources. Imported files are copied into a managed media directory.
use crate::{
    document::{ProjectItem, Time},
    error, Result,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
type Cache = Vec<(String, Arc<Raster>)>;
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
type MeshCache = Vec<(String, Arc<MeshGeometry>)>;
static GEOMETRY: OnceLock<Mutex<MeshCache>> = OnceLock::new();
static CACHE_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn purge_caches() {
    CACHE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(cache) = CACHE.get() {
        cache.lock().unwrap().clear();
    }
    if let Some(cache) = GEOMETRY.get() {
        cache.lock().unwrap().clear();
    }
}
fn fail(e: impl std::fmt::Display) -> crate::Error {
    error("MEDIA_ERROR", "source", &e.to_string())
}
pub fn run_helper(args: &[String]) -> Result<Vec<u8>> {
    use std::process::{Command, Stdio};
    let helper = crate::movie::helper().ok_or_else(|| fail("macOS media helper unavailable"))?;
    let token = format!(
        "aetherflow-media-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let path = std::env::temp_dir().join(token);
    let log = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(fail)?;
    let mut child = Command::new(helper)
        .args(args)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(fail)?)
        .stderr(log)
        .spawn()
        .map_err(fail)?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(fail)? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&path);
            return Err(fail("media helper timed out"));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let bytes = std::fs::read(&path).map_err(fail)?;
    let _ = std::fs::remove_file(path);
    if !status.success() {
        return Err(fail(String::from_utf8_lossy(&bytes)));
    }
    Ok(bytes)
}
fn image_raster(path: &Path) -> Result<Raster> {
    let mut reader = image::ImageReader::open(path)
        .map_err(fail)?
        .with_guessed_format()
        .map_err(fail)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(fail)?;
    let image = if image.width() > 1920 || image.height() > 1080 {
        image.thumbnail(1920, 1080)
    } else {
        image
    }
    .to_rgba8();
    Ok(Raster {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}
fn vector_raster(path: &Path) -> Result<Raster> {
    if std::fs::metadata(path).map_err(fail)?.len() > 16 * 1024 * 1024 {
        return Err(fail("SVG exceeds 16 MiB"));
    }
    let bytes = std::fs::read(path).map_err(fail)?;
    let options = resvg::usvg::Options::default();
    // Nested loading explicitly excludes external file references in SVG.
    let tree = resvg::usvg::Tree::from_data_nested(&bytes, &options).map_err(fail)?;
    let size = tree.size();
    let scale = (1920. / size.width()).min(1080. / size.height()).min(1.);
    let w = (size.width() * scale).ceil().max(1.) as u32;
    let h = (size.height() * scale).ceil().max(1.) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).ok_or_else(|| fail("invalid SVG size"))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut rgba = pixmap.data().to_vec();
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 {
            for v in &mut p[..3] {
                *v = (*v as u32 * 255 + a / 2)
                    .checked_div(a)
                    .unwrap_or(0)
                    .min(255) as u8;
            }
        }
    }
    Ok(Raster {
        width: w,
        height: h,
        rgba,
    })
}
pub type MeshGeometry = (Vec<[f32; 3]>, Vec<[usize; 3]>);
fn read_mesh_geometry(path: &Path) -> Result<MeshGeometry> {
    if std::fs::metadata(path).map_err(fail)?.len() > 16 * 1024 * 1024 {
        return Err(fail("OBJ exceeds 16 MiB"));
    }
    let text = std::fs::read_to_string(path).map_err(fail)?;
    let mut vertices: Vec<[f32; 3]> = vec![];
    let mut faces = vec![];
    for line in text.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.is_empty() {
            continue;
        }
        if fields[0] == "v" && fields.len() >= 4 {
            let mut point = [0.0_f32; 3];
            for j in 0..3 {
                point[j] = fields[j + 1].parse().map_err(fail)?;
            }
            if point.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
                return Err(fail("invalid OBJ vertex"));
            }
            vertices.push(point);
        }
        if fields[0] == "f" && fields.len() >= 4 {
            let mut face = vec![];
            for field in &fields[1..] {
                let n: i64 = field.split('/').next().unwrap().parse().map_err(fail)?;
                let index = if n > 0 {
                    n - 1
                } else {
                    vertices.len() as i64 + n
                };
                if index < 0 || index >= vertices.len() as i64 {
                    return Err(fail("invalid OBJ face reference"));
                }
                face.push(index as usize);
            }
            for i in 1..face.len() - 1 {
                faces.push([face[0], face[i], face[i + 1]]);
            }
        }
        if vertices.len() > 100_000 || faces.len() > 200_000 {
            return Err(fail("OBJ geometry limit exceeded"));
        }
    }
    if vertices.is_empty() || faces.is_empty() {
        return Err(fail("OBJ needs vertices and polygon faces"));
    }
    Ok((vertices, faces))
}
pub fn mesh_geometry(path: &Path) -> Result<Arc<MeshGeometry>> {
    let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let metadata = std::fs::metadata(path).map_err(fail)?;
    let key = format!(
        "{}:{}:{:?}",
        path.display(),
        metadata.len(),
        metadata.modified().ok()
    );
    let cache = GEOMETRY.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, mesh)) = cache.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return Ok(mesh.clone());
    }
    let mesh = Arc::new(read_mesh_geometry(path)?);
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 8 {
        cache.remove(0);
    }
    if generation == CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) {
        cache.push((key, mesh.clone()));
    }
    Ok(mesh)
}
fn mesh_raster(path: &Path, object: Option<&crate::document::ObjectTransform>) -> Result<Raster> {
    let mesh = mesh_geometry(path)?;
    let (vertices, faces) = (&mesh.0, &mesh.1);
    if let Some(object) = object {
        return Ok(project_mesh(vertices, faces, object));
    }
    let points: Vec<_> = vertices
        .iter()
        .map(|v| [v[0] - v[2] * 0.45, -v[1] + v[2] * 0.25])
        .collect();
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for p in &points {
        for j in 0..2 {
            min[j] = min[j].min(p[j]);
            max[j] = max[j].max(p[j]);
        }
    }
    let scale = 450. / (max[0] - min[0]).max(max[1] - min[1]).max(0.001);
    let mut faces = faces.clone();
    faces.sort_by(|a, b| {
        let z = |f: &[usize; 3]| f.iter().map(|i| vertices[*i][2]).sum::<f32>();
        z(a).total_cmp(&z(b))
    });
    let mut pixmap = resvg::tiny_skia::Pixmap::new(512, 512).unwrap();
    for face in faces {
        let mut path = resvg::tiny_skia::PathBuilder::new();
        for (j, i) in face.iter().enumerate() {
            let p = points[*i];
            let x = 256. + (p[0] - (min[0] + max[0]) * 0.5) * scale;
            let y = 256. + (p[1] - (min[1] + max[1]) * 0.5) * scale;
            if j == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        path.close();
        if let Some(path) = path.finish() {
            let a = vertices[face[0]];
            let b = vertices[face[1]];
            let c = vertices[face[2]];
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let len = (n.iter().map(|x| x * x).sum::<f32>()).sqrt().max(0.0001);
            let light = (0.4 + 0.6 * ((n[0] * 0.3 + n[1] * 0.5 + n[2] * 0.8) / len).abs()).min(1.);
            let mut paint = resvg::tiny_skia::Paint::default();
            paint.set_color_rgba8(
                (170. * light) as u8,
                (150. * light) as u8,
                (245. * light) as u8,
                255,
            );
            pixmap.fill_path(
                &path,
                &paint,
                resvg::tiny_skia::FillRule::Winding,
                resvg::tiny_skia::Transform::identity(),
                None,
            );
        }
    }
    Ok(Raster {
        width: 512,
        height: 512,
        rgba: {
            let mut bytes = pixmap.data().to_vec();
            for p in bytes.chunks_exact_mut(4) {
                let a = p[3] as u32;
                for v in &mut p[..3] {
                    *v = (*v as u32 * 255 + a / 2)
                        .checked_div(a)
                        .unwrap_or(0)
                        .min(255) as u8;
                }
            }
            bytes
        },
    })
}
pub fn raster(item: &ProjectItem, time: Time) -> Result<Arc<Raster>> {
    raster_object(item, time, None)
}
pub fn raster_object(
    item: &ProjectItem,
    time: Time,
    object: Option<&crate::document::ObjectTransform>,
) -> Result<Arc<Raster>> {
    let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let path = Path::new(
        item.path
            .as_deref()
            .ok_or_else(|| fail("source file missing"))?,
    );
    let meta = std::fs::metadata(path).map_err(fail)?;
    let key = format!(
        "{}:{}:{:?}:{}:{:?}",
        path.display(),
        meta.len(),
        meta.modified().ok(),
        if item.kind == "video" {
            format!("{}/{}", time.num, time.den)
        } else {
            String::new()
        },
        object
    );
    let cache = CACHE.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, r)) = cache.lock().unwrap().iter().find(|(k, _)| k == &key) {
        return Ok(r.clone());
    }
    let image = match item.kind.as_str() {
        "image" => image_raster(path)?,
        "vector" | "text" => vector_raster(path)?,
        "mesh" => mesh_raster(path, object)?,
        "video" => {
            let out = std::env::temp_dir().join(format!(
                "aetherflow-frame-{}-{}.png",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let result = run_helper(&[
                "frame".into(),
                path.display().to_string(),
                time.num.to_string(),
                time.den.to_string(),
                out.display().to_string(),
            ])
            .and_then(|_| image_raster(&out));
            let _ = std::fs::remove_file(out);
            result?
        }
        _ => return Err(fail("source has no visual raster")),
    };
    let image = Arc::new(image);
    let mut cache = cache.lock().unwrap();
    while cache.iter().map(|(_, r)| r.rgba.len()).sum::<usize>() + image.rgba.len()
        > 32 * 1024 * 1024
        && !cache.is_empty()
    {
        cache.remove(0);
    }
    if generation == CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) {
        cache.push((key, image.clone()));
    }
    Ok(image)
}
pub fn import(path: &Path, directory: &Path, id: String) -> Result<ProjectItem> {
    let metadata = std::fs::metadata(path).map_err(fail)?;
    if !metadata.is_file() || metadata.len() > 512 * 1024 * 1024 {
        return Err(fail("source must be a file no larger than 512 MiB"));
    }
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    let kind = match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "tiff" | "tif" | "bmp" | "webp" => "image",
        "svg" => "vector",
        "obj" => "mesh",
        "mp4" | "mov" | "m4v" => "video",
        "wav" | "aif" | "aiff" | "mp3" | "m4a" | "aac" => "audio",
        _ => return Err(fail(
            "Supported: PNG/JPEG/GIF/TIFF/BMP/WebP, SVG, OBJ, MP4/MOV/M4V, WAV/AIFF/MP3/M4A/AAC",
        )),
    };
    let mut item = ProjectItem {
        shape: None,
        id,
        name: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        kind: kind.into(),
        size: [512., 512.],
        color_linear: [1.; 4],
        path: Some(path.canonicalize().map_err(fail)?.display().to_string()),
        duration: None,
    };
    if kind == "video" || kind == "audio" {
        let data = run_helper(&["probe".into(), path.display().to_string()])?;
        let info: serde_json::Value = serde_json::from_slice(&data).map_err(fail)?;
        item.duration = info["duration"].as_f64();
        if kind == "video" && info["video"].as_bool() != Some(true) {
            return Err(fail("file has no video track"));
        }
        if kind == "audio" && info["audio"].as_bool() != Some(true) {
            return Err(fail("file has no audio track"));
        }
    }
    if kind != "audio" {
        let r = raster(&item, Time::new(0, 1)?)?;
        item.size = [r.width as f64, r.height as f64];
    }
    std::fs::create_dir_all(directory).map_err(fail)?;
    let destination = directory.join(format!(
        "{}-{}.{}",
        item.id,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        extension
    ));
    use std::io::Read;
    let input = std::fs::File::open(path).map_err(fail)?;
    let mut input = input.take(512 * 1024 * 1024 + 1);
    let mut output = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&destination)
        .map_err(fail)?;
    let copied = std::io::copy(&mut input, &mut output).and_then(|count| {
        let after = std::fs::metadata(path)?;
        if count != metadata.len()
            || after.len() != metadata.len()
            || after.modified()? != metadata.modified()?
        {
            return Err(std::io::Error::other("source changed during import"));
        }
        output.sync_all()
    });
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&destination);
        return Err(fail(e));
    }
    item.path = Some(
        destination
            .canonicalize()
            .map_err(fail)?
            .display()
            .to_string(),
    );
    Ok(item)
}
pub fn media_directory(project: &str) -> PathBuf {
    Path::new(project)
        .parent()
        .unwrap_or(Path::new("."))
        .join("AetherFlow Media")
}

/// Perspective object projection with per-pixel depth, independent per instance.
fn project_mesh(
    vertices: &[[f32; 3]],
    faces: &[[usize; 3]],
    tr: &crate::document::ObjectTransform,
) -> Raster {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in vertices {
        for i in 0..3 {
            lo[i] = lo[i].min(v[i] as f64);
            hi[i] = hi[i].max(v[i] as f64);
        }
    }
    let radius = (0..3)
        .map(|i| (hi[i] - lo[i]) * 0.5)
        .fold(0., f64::max)
        .max(0.000001);
    let points: Vec<[f64; 3]> = vertices
        .iter()
        .map(|v| {
            let mut p = [0.; 3];
            for i in 0..3 {
                p[i] = (v[i] as f64 - (lo[i] + hi[i]) * 0.5) / radius * tr.scale[i];
            }
            for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                let (s, c) = tr.rotation[axis].to_radians().sin_cos();
                let x = p[a] * c - p[b] * s;
                p[b] = p[a] * s + p[b] * c;
                p[a] = x;
            }
            for (i, v) in p.iter_mut().enumerate() {
                *v += tr.position[i];
            }
            p
        })
        .collect();
    let mut rgba = vec![0; 512 * 512 * 4];
    let mut depth = vec![f64::NEG_INFINITY; 512 * 512];
    for face in faces {
        let world = face.map(|i| points[i]);
        if world.iter().any(|p| 4. - p[2] < 0.05) {
            continue;
        }
        let projected = world.map(|p| {
            [
                256. + p[0] * 660. / (4. - p[2]),
                256. - p[1] * 660. / (4. - p[2]),
                1. / (4. - p[2]),
            ]
        });
        let edge = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| {
            (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
        };
        let area = edge(projected[0], projected[1], projected[2][0], projected[2][1]);
        if area.abs() < 1e-9 {
            continue;
        }
        let xmin = projected
            .iter()
            .map(|p| p[0])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .clamp(0., 512.) as usize;
        let xmax = projected
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .clamp(0., 512.) as usize;
        let ymin = projected
            .iter()
            .map(|p| p[1])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .clamp(0., 512.) as usize;
        let ymax = projected
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .clamp(0., 512.) as usize;
        let u = [
            world[1][0] - world[0][0],
            world[1][1] - world[0][1],
            world[1][2] - world[0][2],
        ];
        let v = [
            world[2][0] - world[0][0],
            world[2][1] - world[0][1],
            world[2][2] - world[0][2],
        ];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let length = n.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
        let light = (0.3 + 0.7 * ((n[0] * 0.3 + n[1] * 0.5 + n[2] * 0.8) / length).abs()).min(1.);
        for y in ymin..ymax {
            for x in xmin..xmax {
                let px = x as f64 + 0.5;
                let py = y as f64 + 0.5;
                let a = edge(projected[1], projected[2], px, py) / area;
                let b = edge(projected[2], projected[0], px, py) / area;
                let c = 1. - a - b;
                if a >= 0. && b >= 0. && c >= 0. {
                    let z = a * projected[0][2] + b * projected[1][2] + c * projected[2][2];
                    let i = y * 512 + x;
                    if z > depth[i] {
                        depth[i] = z;
                        rgba[i * 4..i * 4 + 4].copy_from_slice(&[
                            (170. * light) as u8,
                            (150. * light) as u8,
                            (245. * light) as u8,
                            255,
                        ]);
                    }
                }
            }
        }
    }
    Raster {
        width: 512,
        height: 512,
        rgba,
    }
}
