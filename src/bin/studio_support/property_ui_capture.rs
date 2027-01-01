//! Explicit, offscreen screenshots of production AetherFlow property widgets.
//!
//! Run with `AFS_PROPERTY_CAPTURE_DIR=/absolute/output/path sh tools/cargo.sh test
//! --offline --locked --bin aetherflow-studio property_ui_capture::capture_2d_transform_360
//! -- --ignored --nocapture`. These are not live application screenshots.

use super::*;
use image::ImageEncoder;
use std::path::Path;

const CAPTURE_LABEL: &str = "Offscreen actual AetherFlow widgets";

pub(super) fn render_full_output_to_png(
    context: &egui::Context,
    mut output: egui::FullOutput,
    logical_width: u32,
    logical_height: u32,
    path: &Path,
) {
    let pixels_per_point = output.pixels_per_point;
    let width = (logical_width as f32 * pixels_per_point).round() as u32;
    let height = (logical_height as f32 * pixels_per_point).round() as u32;
    let instance =
        eframe::wgpu::Instance::new(eframe::wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(
        &eframe::wgpu::RequestAdapterOptions {
            power_preference: eframe::wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        },
    ))
    .expect("native GPU adapter for offscreen egui capture");
    let info = adapter.get_info();
    assert_eq!(
        info.backend,
        eframe::wgpu::Backend::Metal,
        "capture must use the native Metal renderer, not a software fallback"
    );
    let (device, queue) =
        pollster::block_on(adapter.request_device(&eframe::wgpu::DeviceDescriptor {
            label: Some("AetherFlow property widget screenshot"),
            required_features: eframe::wgpu::Features::empty(),
            required_limits: eframe::wgpu::Limits::downlevel_defaults(),
            ..Default::default()
        }))
        .expect("request egui screenshot device");

    let format = eframe::wgpu::TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&eframe::wgpu::TextureDescriptor {
        label: Some("offscreen actual AetherFlow widgets"),
        size: eframe::wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: eframe::wgpu::TextureDimension::D2,
        format,
        usage: eframe::wgpu::TextureUsages::RENDER_ATTACHMENT
            | eframe::wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let mut renderer = eframe::egui_wgpu::Renderer::new(
        &device,
        format,
        eframe::egui_wgpu::RendererOptions::default(),
    );
    for (id, deltas) in &output.textures_delta.set {
        for delta in deltas {
            renderer.update_texture(&device, &queue, *id, delta);
        }
    }
    let screen = eframe::egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point,
    };
    let paint_jobs = context.tessellate(output.shapes, pixels_per_point);
    let mut encoder = device.create_command_encoder(&eframe::wgpu::CommandEncoderDescriptor {
        label: Some("render offscreen AetherFlow property widgets"),
    });
    let callback_commands =
        renderer.update_buffers(&device, &queue, &mut encoder, &paint_jobs, &screen);
    {
        let pass = encoder.begin_render_pass(&eframe::wgpu::RenderPassDescriptor {
            label: Some("offscreen property widget render pass"),
            color_attachments: &[Some(eframe::wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: eframe::wgpu::Operations {
                    load: eframe::wgpu::LoadOp::Clear(eframe::wgpu::Color {
                        r: 0.055,
                        g: 0.062,
                        b: 0.074,
                        a: 1.0,
                    }),
                    store: eframe::wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
        renderer.render(&mut pass.forget_lifetime(), &paint_jobs, &screen);
    }

    let unpadded_bytes_per_row = width * 4;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(256) * 256;
    let readback = device.create_buffer(&eframe::wgpu::BufferDescriptor {
        label: Some("offscreen property screenshot readback"),
        size: u64::from(padded_bytes_per_row) * u64::from(height),
        usage: eframe::wgpu::BufferUsages::COPY_DST | eframe::wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        eframe::wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: eframe::wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        eframe::wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let mut commands = callback_commands;
    commands.push(encoder.finish());
    let submission = queue.submit(commands);
    for id in &output.textures_delta.free {
        renderer.free_texture(id);
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(eframe::wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    device
        .poll(eframe::wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(15)),
        })
        .expect("wait for offscreen screenshot render");
    receiver
        .recv()
        .expect("screenshot readback callback")
        .expect("map screenshot readback");
    let mapped = readback
        .slice(..)
        .get_mapped_range()
        .expect("mapped PNG pixels");
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in mapped
        .chunks(padded_bytes_per_row as usize)
        .take(height as usize)
    {
        rgba.extend_from_slice(&row[..unpadded_bytes_per_row as usize]);
    }
    let mut encoded_png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut encoded_png)
        .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
        .expect("encode offscreen AetherFlow widget PNG");
    aetherflow_headless::storage::atomic_write(
        path,
        &encoded_png,
        aetherflow_headless::storage::Fault::None,
    )
    .expect("atomically save offscreen AetherFlow widget PNG");
    output.textures_delta.clear();
}

fn capture_root() -> std::path::PathBuf {
    std::env::var_os("AFS_PROPERTY_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .expect("set AFS_PROPERTY_CAPTURE_DIR to a new absolute review directory")
}

pub(super) fn capture_context() -> egui::Context {
    let context = egui::Context::default();
    context.set_theme(egui::ThemePreference::Dark);
    context.style_mut_of(egui::Theme::Dark, |style| {
        // Match the application style configured by the eframe creator in
        // `studio.rs`; the widgets remain the actual Studio widget tree.
        style.spacing.item_spacing = egui::vec2(5., 3.);
        style.spacing.interact_size = egui::vec2(30., 20.);
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(12.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(12.));
        style.spacing.button_padding = egui::vec2(5., 2.);
        style.visuals.panel_fill = Color32::from_rgb(27, 29, 35);
        style.visuals.window_fill = Color32::from_rgb(32, 34, 41);
    });
    context.all_styles_mut(|style| style.animation_time = 0.);
    context
}

pub(super) fn capture_raw_input(
    width: u32,
    height: u32,
    native_pixels_per_point: f32,
) -> egui::RawInput {
    let mut input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width as f32, height as f32),
        )),
        ..Default::default()
    };
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(native_pixels_per_point);
    input
}

fn write_capture_metadata(
    directory: &Path,
    image_name: &str,
    logical_size: [u32; 2],
    pixels_per_point: f32,
    field_rects: &[Rect],
) {
    let source_hashes: std::collections::BTreeMap<_, _> =
        ["WORKSPACE", "WORKFLOWS_UI", "ICONS", "CAPTURE"]
            .into_iter()
            .filter_map(|key| {
                std::env::var(format!("AFS_PROPERTY_SOURCE_{key}_SHA256"))
                    .ok()
                    .map(|hash| (key.to_lowercase(), hash))
            })
            .collect();
    let physical_size = [
        (logical_size[0] as f32 * pixels_per_point).round() as u32,
        (logical_size[1] as f32 * pixels_per_point).round() as u32,
    ];
    let fields: Vec<_> = field_rects
        .iter()
        .map(|rect| [rect.left(), rect.top(), rect.right(), rect.bottom()])
        .collect();
    let metadata = serde_json::json!({
        "label": CAPTURE_LABEL,
        "renderer": "native Metal via egui-wgpu, offscreen",
        "image": image_name,
        "logicalSizePoints": logical_size,
        "pixelsPerPoint": pixels_per_point,
        "physicalSizePixels": physical_size,
        "transformFieldRectsPoints": fields,
        "sourceSha256": source_hashes,
    });
    let bytes = serde_json::to_vec_pretty(&metadata).expect("serialize capture metadata");
    aetherflow_headless::storage::atomic_write(
        &directory.join(format!("{image_name}.json")),
        &bytes,
        aetherflow_headless::storage::Fault::None,
    )
    .expect("atomically save capture metadata");
}

#[test]
#[ignore = "explicit native-Metal offscreen widget screenshot capture"]
fn capture_2d_transform_360() {
    let out = capture_root();
    std::fs::create_dir_all(&out).unwrap();
    let (tx, _) = std::sync::mpsc::sync_channel(1);
    let (_, rx) = std::sync::mpsc::sync_channel(1);
    let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
    let mut document = editor::demo();
    document
        .required_features
        .push("transform-2d.v1".to_owned());
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == "solid-red")
        .expect("demo layer for transform capture");
    layer.tracks.clear();
    layer.position = [380.2323, 73.7063];
    layer.transform.rotation = 15.5;
    layer.transform.scale = [1.2, 0.85];
    layer.transform.anchor = [0., 0.];
    layer.opacity = 0.75;
    studio.session = Session::new(document).expect("representative transform document");
    studio.fields_for = None;
    studio.sync_fields();
    let context = capture_context();
    let width = 360u32;
    let height = 200u32;
    let output = context.run_ui(capture_raw_input(width, height, 2.), |ui| {
        ui.vertical(|ui| {
            ui.strong(CAPTURE_LABEL);
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                studio.transform_controls(ui);
            });
        });
    });
    let field_rects = context.data(|data| {
        data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_field_rects"))
            .unwrap_or_default()
    });
    eprintln!("logical viewport {width}×{height}pt at 2x; transform field rects: {field_rects:?}");
    write_capture_metadata(
        &out,
        "2d-transform-360-final-2x.png",
        [width, height],
        2.,
        &field_rects,
    );
    render_full_output_to_png(
        &context,
        output,
        width,
        height,
        &out.join("2d-transform-360-final-2x.png"),
    );
    eprintln!(
        "captured {}",
        out.join("2d-transform-360-final-2x.png").display()
    );
}

#[test]
#[ignore = "explicit native-Metal offscreen connected-node widget screenshot"]
fn capture_connected_comp_transform_720() {
    use aetherflow_headless::workflows as wf;

    let out = capture_root();
    std::fs::create_dir_all(&out).unwrap();
    let (tx, _) = std::sync::mpsc::sync_channel(1);
    let (_, rx) = std::sync::mpsc::sync_channel(1);
    let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
    let mut doc = studio.session.snapshot().document;
    editor::materialize_sources(&mut doc).unwrap();
    let target_composition = doc.composition().id.clone();
    let mut workflow = wf::new_workflow("property-capture", "Property Capture");
    let mut source = wf::new_node(&workflow, "object");
    wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
    source.position = [40., 220.];
    source.instance.offset = [380.2323, 73.7063];
    source.instance.transform.anchor = [0., 0.];
    source.instance.transform.scale = [1.2, 0.85];
    source.instance.transform.rotation = 15.5;
    source.instance.opacity = 0.75;
    let source_id = source.id.clone();
    workflow.nodes.push(source);
    let mut target = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut target, &target_composition).unwrap();
    target.position = [40., 45.];
    let target_name = target.name.clone();
    let target_id = target.id.clone();
    workflow.nodes.push(target);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();
    let connected =
        wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &source_id, "Layer").unwrap();
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges[0].clone();
    studio.replace_project(connected);
    studio.authoring.nodes.workflows.active = workflow.id.clone();
    studio.authoring.nodes.workflows.selected = Some(target_id.clone());
    studio.ux.hover_panel = "Node Editor".into();

    let context = capture_context();
    let width = 720u32;
    let height = 600u32;
    let run = |studio: &mut Studio, events: Vec<egui::Event>| {
        context.run_ui(
            egui::RawInput {
                events,
                ..capture_raw_input(width, height, 2.)
            },
            |ui| {
                ui.vertical(|ui| {
                    ui.strong(CAPTURE_LABEL);
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| studio.node_editor(ui));
                });
            },
        )
    };
    let mut output = run(&mut studio, vec![]);
    let visible_texts: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
            _ => None,
        })
        .collect();
    let node_point = visible_texts
        .iter()
        .filter_map(|(label, position)| {
            (label == &target_name && position.x > 100.).then_some(*position)
        })
        .max_by(|left, right| left.x.total_cmp(&right.x));
    let Some(node_point) = node_point else {
        output.textures_delta.clear();
        panic!("Composition Input node title is visible on the canvas; labels: {visible_texts:?}");
    };
    let node_point = node_point + egui::vec2(40., 8.);
    let click = |point, pressed| egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    output.append(run(
        &mut studio,
        vec![
            egui::Event::PointerMoved(node_point),
            click(node_point, true),
        ],
    ));
    output.append(run(
        &mut studio,
        vec![
            egui::Event::PointerMoved(node_point),
            click(node_point, false),
        ],
    ));
    output.append(run(&mut studio, vec![]));
    let bound_order_y = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Bound composition layer order" => {
                Some(text.pos.y)
            }
            _ => None,
        })
        .expect("selected Composition Input shows its bound layer row");
    let bridge_name = studio
        .session
        .snapshot()
        .document
        .compositions
        .iter()
        .flat_map(|composition| &composition.layers)
        .find(|layer| layer.id == bridge.layer_id)
        .expect("bridge layer is present")
        .name
        .clone();
    let row_point = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.text() == bridge_name && text.pos.y > bound_order_y =>
            {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        })
        .next()
        .expect("connected composition row is visible");
    output.append(run(
        &mut studio,
        vec![egui::Event::PointerMoved(row_point), click(row_point, true)],
    ));
    output.append(run(
        &mut studio,
        vec![
            egui::Event::PointerMoved(row_point),
            click(row_point, false),
        ],
    ));
    output.append(run(&mut studio, vec![]));
    assert_eq!(studio.selected, bridge.layer_id);
    write_capture_metadata(
        &out,
        "connected-comp-transform-720-final-2x.png",
        [width, height],
        2.,
        &[],
    );
    render_full_output_to_png(
        &context,
        output,
        width,
        height,
        &out.join("connected-comp-transform-720-final-2x.png"),
    );
    eprintln!(
        "captured {}",
        out.join("connected-comp-transform-720-final-2x.png")
            .display()
    );
}

#[test]
#[ignore = "explicit native-Metal offscreen 3D object widget screenshot"]
fn capture_3d_object_controls_260() {
    let out = capture_root();
    std::fs::create_dir_all(&out).unwrap();
    let (tx, _) = std::sync::mpsc::sync_channel(1);
    let (_, rx) = std::sync::mpsc::sync_channel(1);
    let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
    let mut document = editor::demo();
    for feature in ["scene-3d.v1", "object-transform-3d.v1"] {
        if !document
            .required_features
            .iter()
            .any(|existing| existing == feature)
        {
            document.required_features.push(feature.to_owned());
        }
    }
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == "solid-red")
        .expect("demo layer for 3D object capture");
    layer.scene_3d = true;
    layer.object_transform = Some(aetherflow_headless::document::ObjectTransform {
        position: [380.2323, 73.7063, 12.5],
        rotation: [15.5, -8.25, 2.],
        scale: [1.2, 0.85, 1.1],
        anchor: [0., 0., 0.],
    });
    studio.session = Session::new(document).expect("3D object capture document");
    studio.fields_for = None;
    studio.sync_fields();
    let context = capture_context();
    let width = 260u32;
    let height = 270u32;
    let output = context.run_ui(capture_raw_input(width, height, 2.), |ui| {
        ui.vertical(|ui| {
            ui.strong(CAPTURE_LABEL);
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| studio.object_controls(ui));
        });
    });
    let field_rects = context.data(|data| {
        data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_field_rects"))
            .unwrap_or_default()
    });
    eprintln!("3D logical viewport {width}×{height}pt at 2x; field rects: {field_rects:?}");
    write_capture_metadata(
        &out,
        "3d-object-controls-260-final-2x.png",
        [width, height],
        2.,
        &field_rects,
    );
    render_full_output_to_png(
        &context,
        output,
        width,
        height,
        &out.join("3d-object-controls-260-final-2x.png"),
    );
    eprintln!(
        "captured {}",
        out.join("3d-object-controls-260-final-2x.png").display()
    );
}

#[test]
#[ignore = "explicit native-Metal offscreen effect widget screenshot"]
fn capture_blur_effect_inspector_360() {
    let out = capture_root();
    std::fs::create_dir_all(&out).unwrap();
    let (tx, _) = std::sync::mpsc::sync_channel(1);
    let (_, rx) = std::sync::mpsc::sync_channel(1);
    let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
    let mut document = editor::demo();
    if !document
        .required_features
        .iter()
        .any(|feature| feature == "color-effects.v1")
    {
        document.required_features.push("color-effects.v1".into());
    }
    if !document
        .required_features
        .iter()
        .any(|feature| feature == "image-effects.v1")
    {
        document.required_features.push("image-effects.v1".into());
    }
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == "solid-red")
        .expect("demo layer for effect capture");
    layer.effects.push(
        serde_json::from_value(serde_json::json!({
            "kind": "blur",
            "enabled": true,
            "amount": 12.0
        }))
        .expect("valid Blur effect fixture"),
    );
    studio.session = Session::new(document).expect("effect capture document");
    studio.fields_for = None;
    studio.sync_fields();
    let context = capture_context();
    let width = 360u32;
    let height = 140u32;
    let output = context.run_ui(capture_raw_input(width, height, 2.), |ui| {
        ui.vertical(|ui| {
            ui.strong(CAPTURE_LABEL);
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| studio.layer_effects_inspector(ui));
        });
    });
    write_capture_metadata(
        &out,
        "blur-effect-inspector-360-final-2x.png",
        [width, height],
        2.,
        &[],
    );
    render_full_output_to_png(
        &context,
        output,
        width,
        height,
        &out.join("blur-effect-inspector-360-final-2x.png"),
    );
    eprintln!(
        "captured {}",
        out.join("blur-effect-inspector-360-final-2x.png").display()
    );
}

/// Actual native Properties panel, not a mockup or live artist window.
/// Run only with an isolated profile and an available Metal lease.
#[test]
#[ignore = "explicit native-Metal offscreen Properties redesign capture"]
fn capture_properties_basic_shape_cards_360() {
    let out=capture_root();std::fs::create_dir_all(&out).unwrap();
    for dedicated in [false,true] {
        for state in ["default-collapsed","transform-open","effects-modifiers-open"] {
            let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
            let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
            let mut doc=editor::blank();
            let id=if dedicated{
                let (next,_,id)=aetherflow_headless::shape_contents::create_item_layer(&doc,false).unwrap();
                doc=next;id
            }else{
                let l=&mut doc.composition_mut().layers[0];l.size=[240.,120.];
                l.shape=Some(aetherflow_headless::document::Shape{kind:"rectangle".into(),points:vec![[0.,0.],[240.,120.]]});
                let id=l.id.clone();editor::feature(&mut doc,"shape-masks.v1");id
            };
            studio.session=Session::new(doc).unwrap();studio.select_layer(&id);studio.sync_fields();
            let context=capture_context();let scope=studio.properties_scope();
            match state {
                "transform-open" => properties_layout::set_section_open_for_test(&context,&scope,properties_layout::Section::Transform,true),
                "effects-modifiers-open" => {
                    properties_layout::set_section_open_for_test(&context,&scope,properties_layout::Section::Effects,true);
                    properties_layout::set_section_open_for_test(&context,&scope,properties_layout::Section::Modifiers,true);
                }
                _=>{}
            }
            let width=360u32;let height=if state=="default-collapsed"{900u32}else{1500u32};
            let output=context.run_ui(capture_raw_input(width,height,2.),|ui|{
                egui::ScrollArea::vertical().show(ui,|ui|studio.inspector_ui(ui));
            });
            let name=format!("properties-{}-{}-360-2x.png",if dedicated{"dedicated-shape"}else{"inline-rectangle"},state);
            let fields=context.data(|data|data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_field_rects")).unwrap_or_default());
            write_capture_metadata(&out,&name,[width,height],2.,&fields);
            render_full_output_to_png(&context,output,width,height,&out.join(name));
        }
    }
}
