//! A shared perspective camera and depth buffer for contiguous 3D layer groups.
use crate::{
    document::{Document, Layer, Time},
    evaluate, media, render, Result,
};
pub fn composite(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
) -> Result<()> {
    let c = doc.composition();
    let width = c.width as usize;
    let height = c.height as usize;
    let default_focal = c.width.max(c.height) as f64 * 1.5;
    let camera = c
        .layers
        .iter()
        .find(|l| l.camera.is_some() && evaluate::layer_active(l, time));
    let focal = camera
        .and_then(|l| l.camera.as_ref())
        .map_or(default_focal, |camera| camera.zoom);
    let view = camera
        .map(|l| evaluate::object_transform(l, time))
        .transpose()?
        .flatten();
    let camera_point = |mut p: [f64; 3]| {
        let position = view.as_ref().map_or(
            [c.width as f64 * 0.5, c.height as f64 * 0.5, default_focal],
            |v| v.position,
        );
        for i in 0..3 {
            p[i] -= position[i];
        }
        if let Some(v) = &view {
            for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate().rev() {
                let (s, co) = (-v.rotation[axis]).to_radians().sin_cos();
                let x = p[a] * co - p[b] * s;
                p[b] = p[a] * s + p[b] * co;
                p[a] = x;
            }
        }
        [
            p[0] + c.width as f64 * 0.5,
            p[1] + c.height as f64 * 0.5,
            p[2] + focal,
        ]
    };
    let mut depth = vec![f64::NEG_INFINITY; width * height];
    let mut front = vec![[0f32; 4]; width * height];
    for layer in layers {
        if !evaluate::layer_active(layer, time) {
            continue;
        }
        if layer.camera.is_some() {
            continue;
        }
        let Some(object) = evaluate::object_transform(layer, time)? else {
            continue;
        };
        let (position, opacity) = evaluate::layer_values(layer, time)?;
        let transform = evaluate::transform(layer, time)?;
        let item = layer
            .source
            .as_ref()
            .and_then(|id| doc.assets.iter().find(|a| &a.id == id));
        let is_mesh = item.is_some_and(|item| item.kind == "mesh");
        let mut texture = None;
        let (vertices, faces) = if is_mesh {
            let path = item
                .and_then(|item| item.path.as_ref())
                .ok_or_else(|| crate::error("MISSING_MEDIA", &layer.id, "mesh path missing"))?;
            let mesh = media::mesh_geometry(std::path::Path::new(path))?;
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for v in &mesh.0 {
                for i in 0..3 {
                    lo[i] = lo[i].min(v[i] as f64);
                    hi[i] = hi[i].max(v[i] as f64);
                }
            }
            let radius = (0..3)
                .map(|i| (hi[i] - lo[i]) * 0.5)
                .fold(0., f64::max)
                .max(1e-9);
            let unit = layer.size[0].min(layer.size[1]) * 0.32;
            let vertices: Vec<_> = mesh
                .0
                .iter()
                .map(|v| {
                    let mut p = [0.; 3];
                    for i in 0..3 {
                        p[i] =
                            (v[i] as f64 - (lo[i] + hi[i]) * 0.5) / radius * object.scale[i] * unit;
                    }
                    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                        let (s, co) = object.rotation[axis].to_radians().sin_cos();
                        let x = p[a] * co - p[b] * s;
                        p[b] = p[a] * s + p[b] * co;
                        p[a] = x;
                    }
                    let local = [
                        layer.size[0] * 0.5 + p[0] + object.position[0] * unit,
                        layer.size[1] * 0.5 - p[1] - object.position[1] * unit,
                    ];
                    let world = evaluate::world(local, position, &transform);
                    [
                        world[0],
                        world[1],
                        (p[2] + object.position[2] * unit)
                            * (transform.scale[0] * transform.scale[1]).sqrt(),
                    ]
                })
                .collect();
            (vertices, mesh.1.clone())
        } else {
            let (size, _) = evaluate::material(doc, layer);
            let width = size[0].ceil().clamp(1., 4096.) as u32;
            let height = size[1].ceil().clamp(1., 4096.) as u32;
            if width as usize * height as usize > crate::document::MAX_PIXELS {
                return Err(crate::error(
                    "LIMIT_EXCEEDED",
                    &layer.id,
                    "3D plane texture exceeds pixel limit",
                ));
            }
            let mut isolated = doc.clone();
            isolated.composition_mut().width = width;
            isolated.composition_mut().height = height;
            isolated.composition_mut().layer_order = vec![layer.id.clone()];
            if let Some(links) = isolated
                .extensions
                .get_mut(crate::parenting::EXT)
                .and_then(|v| v.as_object_mut())
            {
                links.remove(&layer.id);
            }
            let local = isolated
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == layer.id)
                .unwrap();
            local.scene_3d = false;
            local.object_transform = None;
            local.position = [0., 0.];
            local.transform = Default::default();
            local.matte = None;
            local.blend = "normal".into();
            local.tracks.retain(|t| t.property == "opacity");
            texture = Some(render::at_time_inner(&isolated, time, nesting + 1)?);
            let world = crate::parenting::world(doc, layer, time)?;
            let vertices = vec![[0., 0.], [size[0], 0.], size, [0., size[1]]]
                .into_iter()
                .map(|point| {
                    let mut p = [
                        (point[0] - transform.anchor[0]) * object.scale[0],
                        (point[1] - transform.anchor[1]) * object.scale[1],
                        0.,
                    ];
                    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                        let (s, co) = object.rotation[axis].to_radians().sin_cos();
                        let x = p[a] * co - p[b] * s;
                        p[b] = p[a] * s + p[b] * co;
                        p[a] = x;
                    }
                    let xy = crate::parenting::point(
                        world,
                        [
                            p[0] + transform.anchor[0] + object.position[0],
                            p[1] + transform.anchor[1] + object.position[1],
                        ],
                    );
                    [xy[0], xy[1], p[2] + object.position[2]]
                })
                .collect();
            (vertices, vec![[0, 1, 2], [0, 2, 3]])
        };
        let vertices: Vec<_> = vertices.into_iter().map(camera_point).collect();
        for face in &faces {
            let world = face.map(|i| vertices[i]);
            if world.iter().any(|v| focal - v[2] < 1.) {
                continue;
            }
            let screen = world.map(|p| {
                let z = 1. / (focal - p[2]);
                [
                    c.width as f64 * 0.5 + (p[0] - c.width as f64 * 0.5) * focal * z,
                    c.height as f64 * 0.5 + (p[1] - c.height as f64 * 0.5) * focal * z,
                    z,
                ]
            });
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            if area.abs() < 1e-9 {
                continue;
            }
            let minx = screen
                .iter()
                .map(|p| p[0])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .clamp(0., width as f64) as usize;
            let maxx = screen
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .clamp(0., width as f64) as usize;
            let miny = screen
                .iter()
                .map(|p| p[1])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .clamp(0., height as f64) as usize;
            let maxy = screen
                .iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .clamp(0., height as f64) as usize;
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
            let len = n.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
            let light =
                (0.25 + 0.75 * ((n[0] * 0.3 - n[1] * 0.5 + n[2] * 0.8) / len).abs()).min(1.);
            let mut color = [0.4 * light, 0.28 * light, 0.8 * light, 1.];
            evaluate::effects(&mut color, &layer.effects);
            let alpha = opacity as f32;
            let rgba = [
                color[0] as f32 * alpha,
                color[1] as f32 * alpha,
                color[2] as f32 * alpha,
                alpha,
            ];
            for y in miny..maxy {
                for x in minx..maxx {
                    let p = [x as f64 + 0.5, y as f64 + 0.5];
                    let a = edge(screen[1], screen[2], p) / area;
                    let b = edge(screen[2], screen[0], p) / area;
                    let cc = 1. - a - b;
                    if a >= 0. && b >= 0. && cc >= 0. {
                        let z = a * screen[0][2] + b * screen[1][2] + cc * screen[2][2];
                        let rgba = if let Some(image) = &texture {
                            let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
                            let coords = face.map(|index| uv[index]);
                            let u = (a * coords[0][0] * screen[0][2]
                                + b * coords[1][0] * screen[1][2]
                                + cc * coords[2][0] * screen[2][2])
                                / z;
                            let v = (a * coords[0][1] * screen[0][2]
                                + b * coords[1][1] * screen[1][2]
                                + cc * coords[2][1] * screen[2][2])
                                / z;
                            crate::effects::pixel(
                                &image.pixels,
                                image.width as usize,
                                image.height as usize,
                                u * image.width as f64 - 0.5,
                                v * image.height as f64 - 0.5,
                            )
                        } else {
                            rgba
                        };
                        let i = y * width + x;
                        if z > depth[i]
                            && rgba[3] > 0.
                            && (texture.is_some()
                                || render::coverage(
                                    layer,
                                    evaluate::local(p, position, &transform),
                                ))
                        {
                            depth[i] = z;
                            front[i] = rgba;
                        }
                    }
                }
            }
        }
    }
    for (dst, src) in pixels.iter_mut().zip(front) {
        for i in 0..4 {
            dst[i] = src[i] + dst[i] * (1. - src[3]);
        }
    }
    Ok(())
}

pub fn toggle(doc: &Document, ids: &[String], enabled: bool) -> Result<Document> {
    let mut next = doc.clone();
    for layer in &mut next.composition_mut().layers {
        if !ids.contains(&layer.id) || layer.camera.is_some() {
            continue;
        }
        layer.scene_3d = enabled;
        if enabled {
            layer
                .object_transform
                .get_or_insert(crate::document::ObjectTransform {
                    position: [0.; 3],
                    rotation: [0.; 3],
                    scale: [1.; 3],
                });
        }
        // Retain the 3D values/animation when disabled so toggling back is lossless.
    }
    crate::editor::feature(&mut next, "scene-3d.v1");
    crate::editor::feature(&mut next, "object-transform-3d.v1");
    next.validate()?;
    Ok(next)
}
pub fn add_camera(doc: &Document) -> Result<(Document, String)> {
    if let Some(camera) = doc.composition().layers.iter().find(|l| l.camera.is_some()) {
        return Ok((doc.clone(), camera.id.clone()));
    }
    let mut next = doc.clone();
    let id = crate::editor::unique_layer_id(&next);
    let c = next.composition_mut();
    let focal = c.width.max(c.height) as f64 * 1.5;
    c.layers.push(Layer {
        camera: Some(crate::document::Camera { zoom: focal }),
        matte: None,
        shape: None,
        masks: vec![],
        scene_3d: true,
        timing: None,
        object_transform: Some(crate::document::ObjectTransform {
            position: [c.width as f64 * 0.5, c.height as f64 * 0.5, focal],
            rotation: [0.; 3],
            scale: [1.; 3],
        }),
        source: None,
        transform: Default::default(),
        effects: vec![],
        id: id.clone(),
        kind: "camera".into(),
        name: "Camera 1".into(),
        size: [1., 1.],
        color_linear: [0.; 4],
        position: [0.; 2],
        opacity: 1.,
        visible: true,
        blend: "normal".into(),
        tracks: vec![],
    });
    c.layer_order.push(id.clone());
    for feature in ["camera-layers.v1", "scene-3d.v1", "object-transform-3d.v1"] {
        crate::editor::feature(&mut next, feature);
    }
    next.validate()?;
    Ok((next, id))
}
