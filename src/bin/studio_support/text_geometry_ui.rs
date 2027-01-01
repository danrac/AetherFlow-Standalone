//! Gesture drafts commit once at pointer release; revision-keyed and disposable.
use crate::icons;
use aetherflow_headless::{
    document::{Document, Layer},
    session::Command,
    text3d::{self, Extrusion},
};
use eframe::egui;
use std::collections::BTreeMap;
#[derive(Clone)]
struct Draft {
    value: Extrusion,
    materials: BTreeMap<String, text3d::materials::Material>,
}
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    layer: &Layer,
    revision: u64,
    session_id: u64,
) -> Vec<Command> {
    let Some(value) = &layer.extrusion else {
        return vec![];
    };
    let key = ui
        .id()
        .with((&layer.id, revision, session_id, "text-geometry-draft"));
    let cancelled = key.with("cancelled");
    if ui
        .data_mut(|d| d.get_temp::<bool>(cancelled))
        .unwrap_or(false)
    {
        if ui.input(|i| i.pointer.any_down()) {
            ui.small("Edit cancelled");
            return vec![];
        }
        ui.data_mut(|d| d.remove::<bool>(cancelled));
    }
    let original = text3d::materials::list(doc);
    let mut draft = ui
        .data_mut(|d| d.get_temp::<Draft>(key))
        .unwrap_or_else(|| Draft {
            value: value.clone(),
            materials: original.clone(),
        });
    icons::property_row(ui, "Extrusion · px", |ui| {
        ui.add(
            icons::Number::new(&mut draft.value.depth)
                .range(0.1..=1000.)
                .speed(0.5),
        );
    });
    let mut enabled = draft.value.bevel.is_some();
    if ui.checkbox(&mut enabled, "Bevel").changed() {
        draft.value.bevel = enabled.then(|| text3d::Bevel::authored_default(draft.value.depth));
    }
    if let Some(b) = &mut draft.value.bevel {
        b.depth = b.depth.min(draft.value.depth * 0.5);
        icons::property_row(ui, "Width · px", |ui| {
            ui.add(
                icons::Number::new(&mut b.width)
                    .range(0.01..=100.)
                    .speed(0.05),
            );
        });
        icons::property_row(ui, "Bevel depth · px", |ui| {
            ui.add(
                icons::Number::new(&mut b.depth)
                    .range(0.01..=draft.value.depth * 0.5)
                    .speed(0.05),
            );
        });
        icons::property_row(ui, "Segments", |ui| {
            ui.add(icons::Number::new(&mut b.segments).range(1..=16));
        });
        ui.checkbox(&mut b.smooth,"Smooth bevel shading").on_hover_text("Interpolate analytic profile normals; retains outline corners and actual tessellation.");
        if ui.checkbox(&mut b.adaptive,"Adaptive inward width").on_hover_text("Keep requested width on thick contour regions, limit locally near thin strokes and preserve counters. The original outer silhouette remains unchanged.").changed(){
            b.adaptive_transition=if b.adaptive{Some(text3d::AdaptiveTransition::Regularized)}else{None};
        }
        if b.adaptive {
            let mut regularized=b.regularized_transition();
            if ui.checkbox(&mut regularized,"Smooth width transitions").on_hover_text("Smooth the actual inward bevel width along the outline while preserving the original silhouette. Legacy geometry stays unchanged unless enabled. Uses the certified legacy adaptive inset if a complex contour cannot be smoothed safely.").changed(){
                b.adaptive_transition=Some(if regularized{text3d::AdaptiveTransition::Regularized}else{text3d::AdaptiveTransition::Legacy});
            }
            ui.small(format!("Requested width: {:.2} source px",b.width));
            if value.bevel.as_ref().is_some_and(|old|old.adaptive){
                let rk=key.with("measured-bevel");
                let report=ui.data_mut(|data|data.get_temp::<Option<text3d::BevelReport>>(rk)).unwrap_or_else(||{
                    let r=text3d::geometry(doc,layer).ok().and_then(|g|g.bevel_report.clone());ui.data_mut(|data|data.insert_temp(rk,r.clone()));r
                });
                if let Some(report)=report {ui.small(format!("Committed actual: {:.2}–{:.2} px · mean {:.2} · {} / {} vertices limited",report.minimum_width_px,report.maximum_width_px,report.mean_width_px,report.limited_vertices,report.contour_vertices));
                    if report.transition_outcome==Some(text3d::TransitionOutcome::LegacyFallback){ui.colored_label(egui::Color32::YELLOW,"Complex contour: certified legacy transition used for at least one path.");}
                }
            }else{ui.small("Measured width appears after valid commit.");}
        }
        ui.horizontal(|ui| {
            if ui.small_button("Straight").clicked() {
                b.controls = [[1. / 3.; 2], [2. / 3.; 2]];
            }
            if ui.small_button("Round").clicked() {
                b.controls = [[0., 0.55228475], [0.44771525, 1.]];
            }
        });
        profile(ui, b);
        ui.small("Drag the profile handles · geometry updates on release");
    }
    icons::property_row(ui, "Default side color", |ui| {
        icons::color_picker(ui, &mut draft.value.side_color);
    });
    let graph_book=aetherflow_headless::workflows::read(doc).ok();
    let graph_name=|m:&text3d::materials::Material|->String{
        m.graph.as_ref().and_then(|g|graph_book.as_ref()?.workflows.iter().find(|w|w.id==g.workflow)?.nodes.iter().find(|n|n.id==g.node)).map(|n|n.name.clone()).unwrap_or_else(||m.name.clone())
    };
    ui.collapsing("Face materials", |ui| {
        for (i, label) in ["Front", "Back", "Sides", "Bevel"].iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.label(*label);
                    let label = draft.value.materials[i]
                        .as_ref()
                        .and_then(|id| draft.materials.get(id))
                        .map_or_else(||"Inherit".into(),|m|graph_name(m));
                    egui::ComboBox::from_id_salt("material")
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut draft.value.materials[i], None, "Inherit");
                            let selected=draft.value.materials[i].as_ref().and_then(|id|draft.materials.get(id)).and_then(|m|m.graph.clone());
                            let mut seen=std::collections::BTreeSet::new();
                            for (id, m) in &draft.materials {
                                if let Some(g)=&m.graph{
                                    if !seen.insert((g.workflow.clone(),g.node.clone())){continue;}
                                }
                                let active=draft.value.materials[i].as_ref()==Some(id)||m.graph.as_ref().is_some_and(|g|selected.as_ref()==Some(g));
                                if ui.selectable_label(active,graph_name(m)).clicked()&&!active{draft.value.materials[i]=Some(id.clone());}
                            }
                        });
                    if ui
                        .small_button("+")
                        .on_hover_text("Create a shared text material")
                        .clicked()
                        && draft.materials.len() < 64
                    {
                        let id = (1..)
                            .map(|n| format!("text-material-{n}"))
                            .find(|id| !draft.materials.contains_key(id))
                            .unwrap();
                        let surface = text3d::surfaces(doc, layer).0[i].clone();
                        draft.materials.insert(
                            id.clone(),
                            text3d::materials::Material {
                                name: format!("{} {}", layer.name, label_for(i)),
                                surface,
                                graph: None,
                            },
                        );
                        draft.value.materials[i] = Some(id);
                    }
                });
                if draft.value.materials[i].as_deref()==Some(text3d::materials::DEFAULT_ID) {
                    ui.small("Protected Default Matte");
                    return;
                }
                if let Some(m) = draft.value.materials[i]
                    .as_ref()
                    .and_then(|id| draft.materials.get_mut(id))
                {
                    ui.collapsing("Material settings", |ui| {
                        if m.graph.is_some(){ui.label(graph_name(m));}
                        else{ui.text_edit_singleline(&mut m.name);}
                        let mut graph_choices=vec![];
                        if let Ok(book)=aetherflow_headless::workflows::read(doc) {
                            for w in &book.workflows {
                                for n in &w.nodes {
                                    if matches!(n.kind.as_str(),"material"|"mesh_material") {
                                        graph_choices.push((text3d::materials::GraphSource{workflow:w.id.clone(),node:n.id.clone()},format!("{} / {}",w.name,n.name)));
                                    }
                                }
                            }
                        }
                        let label=m.graph.as_ref().and_then(|g|graph_choices.iter().find(|x|&x.0==g)).map(|x|x.1.as_str()).unwrap_or("Local surface");
                        icons::property_row(ui,"Material source",|ui|{
                            egui::ComboBox::from_id_salt("material-graph-source").selected_text(label).show_ui(ui,|ui|{
                                ui.selectable_value(&mut m.graph,None,"Local surface");
                                for (link,name) in &graph_choices {ui.selectable_value(&mut m.graph,Some(link.clone()),name);}
                            });
                        });
                        if m.graph.is_some(){
                            ui.small("Live linked PBR node. Edit its shader and map connections in Assigned Material or the Node Editor.");
                            if let Err(e)=m.resolved(doc){ui.colored_label(egui::Color32::YELLOW,e.to_string());}
                            return;
                        }

                        ui.small("Edit the material’s shader and UV attributes in Assigned Material below.");
                        ui.small("Shared by every text region using this material");
                    });
                }
            });
        }
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| {
            d.remove::<Draft>(key);
            d.insert_temp(cancelled, true);
        });
        return vec![];
    }
    if ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.insert_temp(key, draft));
        return vec![];
    }
    ui.data_mut(|d| d.remove::<Draft>(key));
    let mut commands = vec![];
    for (id, m) in &draft.materials {
        if original.get(id) != Some(m) {
            commands.push(Command::TextMaterial {
                id: id.clone(),
                value: Some(m.clone()),
            });
        }
    }
    if &draft.value != value {
        commands.push(Command::TextExtrusion {
            layer: layer.id.clone(),
            value: Some(draft.value),
        });
    }
    commands
}

/// Project images and live graph outputs are mutually exclusive for each role.
pub(super) fn region_map_picker(
    ui: &mut egui::Ui,
    doc: &Document,
    surface: &mut aetherflow_headless::lighting::Surface,
    role: &str,
) {
    let asset = match role {
        "Image" => &mut surface.texture,
        "Normal" => &mut surface.maps.normal,
        "Roughness" => &mut surface.maps.roughness,
        "Metallic" => &mut surface.maps.metallic,
        "Occlusion" => &mut surface.maps.occlusion,
        _ => return,
    };
    let current = surface
        .maps
        .workflow
        .get(role)
        .cloned()
        .or_else(|| asset.clone());
    let mut selected = current.clone();
    let mut choices = vec![];
    for a in doc.assets.iter().filter(|a| a.kind == "image") {
        choices.push((a.id.clone(), a.name.clone(), false));
    }
    if let Ok(book)=aetherflow_headless::workflows::read(doc){
        for w in &book.workflows{
            for n in &w.nodes{
                if let Some(port)=aetherflow_headless::workflows::shader_image_source_port(n,role){
                    let scoped=aetherflow_headless::workflows::image_reference(&w.id,&n.id,port);
                    // Preserve the exact existing legacy binding when it
                    // resolves to this same option; no rewrite on paint.
                    let choice=current.as_ref().filter(|r|aetherflow_headless::workflows::resolve_image_reference(&book,r).is_ok_and(|(ow,on,op)|ow.id==w.id&&on.id==n.id&&op==port)).cloned().unwrap_or(scoped);
                    choices.push((choice,format!("{} / {} · {port}",w.name,n.name),true));
                }
            }
        }
    }
    let label = current
        .as_ref()
        .and_then(|id| choices.iter().find(|x| &x.0 == id))
        .map(|x| x.1.as_str())
        .unwrap_or(if current.is_some() {
            "Unavailable source"
        } else {
            "None"
        });
    icons::property_row(ui, if role == "Image" { "Albedo" } else { role }, |ui| {
        egui::ComboBox::from_id_salt(("region-map", role))
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut selected, None, "None");
                for (id, label, _) in &choices {
                    ui.selectable_value(&mut selected, Some(id.clone()), label);
                }
            });
    });
    if selected != current {
        *asset = None;
        surface.maps.workflow.remove(role);
        surface.maps.recipes.remove(role);
        if let Some(id) = selected {
            if choices.iter().any(|x| x.0 == id && x.2) {
                surface.maps.workflow.insert(role.into(), id);
            } else {
                *asset = Some(id);
            }
        }
    }
}

fn label_for(i: usize) -> &'static str {
    ["Front", "Back", "Sides", "Bevel"][i]
}
fn profile(ui: &mut egui::Ui, b: &mut text3d::Bevel) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(250.), 130.),
        egui::Sense::drag(),
    );
    let plot = rect.shrink(10.);
    let screen = |p: [f64; 2]| {
        egui::pos2(
            plot.left() + p[0] as f32 * plot.width(),
            plot.bottom() - p[1] as f32 * plot.height(),
        )
    };
    let id = response.id.with("handle");
    if response.drag_started() {
        if let Some(p) = response.interact_pointer_pos() {
            let h = (0..2)
                .min_by(|a, c| {
                    screen(b.controls[*a])
                        .distance(p)
                        .total_cmp(&screen(b.controls[*c]).distance(p))
                })
                .unwrap();
            if screen(b.controls[h]).distance(p) < 16. {
                ui.data_mut(|d| d.insert_temp(id, h));
            }
        }
    }
    if response.dragged() {
        if let (Some(h), Some(p)) = (
            ui.data_mut(|d| d.get_temp::<usize>(id)),
            response.interact_pointer_pos(),
        ) {
            let q = [
                ((p.x - plot.left()) / plot.width()) as f64,
                ((plot.bottom() - p.y) / plot.height()) as f64,
            ];
            for (i, v) in q.into_iter().enumerate() {
                b.controls[h][i] = if h == 0 {
                    v.clamp(0., b.controls[1][i])
                } else {
                    v.clamp(b.controls[0][i], 1.)
                };
            }
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<usize>(id));
    }
    let painter = ui.painter_at(rect);
    let gray = egui::Color32::from_gray(70);
    painter.rect_filled(rect, 3., egui::Color32::from_gray(22));
    for t in [0., 0.25, 0.5, 0.75, 1.] {
        painter.line_segment(
            [screen([t, 0.]), screen([t, 1.])],
            egui::Stroke::new(0.5, gray),
        );
        painter.line_segment(
            [screen([0., t]), screen([1., t])],
            egui::Stroke::new(0.5, gray),
        );
    }
    painter.add(egui::Shape::line(
        (0..=32).map(|i| screen(b.sample(i as f64 / 32.))).collect(),
        egui::Stroke::new(2., egui::Color32::LIGHT_BLUE),
    ));
    for (i, p) in b.controls.iter().enumerate() {
        painter.line_segment(
            [screen([i as f64; 2]), screen(*p)],
            egui::Stroke::new(1., gray),
        );
        painter.circle_filled(screen(*p), 5., egui::Color32::LIGHT_BLUE);
    }
    response.on_hover_text("Bevel cross-section: horizontal = depth, vertical = outward width. Drag either blue handle.");
}

#[cfg(test)]
mod adaptive_tests{
    use super::*;
    use aetherflow_headless::{editor,document::ProjectItem,session::Session};
    #[test]
    fn adaptive_width_pointer_toggle_reports_committed_width_and_one_undo(){
        let mut doc=editor::blank();doc.assets.push(ProjectItem{id:"adaptive-outline".into(),name:"Editable O".into(),kind:"text".into(),size:[100.,100.],color_linear:[1.;4],path:Some(format!("{}/examples/text3d/counter.svg",env!("CARGO_MANIFEST_DIR"))),primitive:None,path_geometry:None,shape:None,duration:None});
        for f in ["project-items.v1","media-sources.v1","live-text.v1"]{editor::feature(&mut doc,f);}doc.extensions.insert(aetherflow_headless::text::EXT.into(),serde_json::json!({"adaptive-outline":aetherflow_headless::text::TextSource{content:"O".into(),..Default::default()}}));
        let (id,Command::ReplaceDocument{document})=editor::instance(&doc,"adaptive-outline").unwrap()else{panic!()};doc=text3d::set(&document,&id,Some(Extrusion{depth:30.,bevel:Some(text3d::Bevel{width:5.,depth:4.,smooth:true,..Default::default()}),..Default::default()})).unwrap();
        let ctx=egui::Context::default();
        fn texts(shape:&egui::Shape,out:&mut Vec<(String,egui::Pos2)>){match shape{egui::Shape::Text(t)=>out.push((t.galley.text().to_owned(),t.pos+t.galley.size()*0.5)),egui::Shape::Vec(v)=>{for s in v{texts(s,out);}},_=>{}}}
        let paint=|doc:&Document,revision,events|{let mut commands=vec![];let layer=doc.composition().layers.iter().find(|l|l.id==id).unwrap();let out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,1400.))),events,..Default::default()},|ui|{commands=show(ui,doc,layer,revision,42);});let mut labels=vec![];for shape in &out.shapes{texts(&shape.shape,&mut labels);} (commands,labels)};
        let (none,labels)=paint(&doc,0,vec![]);assert!(none.is_empty());let pos=labels.iter().find(|(s,_)|s=="Adaptive inward width").expect("visible adaptive native checkbox").1;
        let events=|pressed|vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}];
        assert!(paint(&doc,0,events(true)).0.is_empty());let (commands,_)=paint(&doc,0,events(false));assert_eq!(commands.len(),1);
        assert!(matches!(&commands[0],Command::TextExtrusion{value:Some(e),..}if e.bevel.as_ref().is_some_and(|b|b.adaptive&&b.regularized_transition())));
        let mut session=Session::new(doc.clone()).unwrap();session.apply(session.revision(),&commands).unwrap();let next=session.snapshot().document;let (none,labels)=paint(&next,1,vec![]);assert!(none.is_empty());assert!(labels.iter().any(|(s,_)|s.starts_with("Committed actual:")),"measured adaptive width visible in native panel");
        session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,doc);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,next);
        let (none,labels)=paint(&next,2,vec![]);assert!(none.is_empty());let transition_pos=labels.iter().find(|(s,_)|s=="Smooth width transitions").expect("visible native profile transition checkbox").1;
        let events=|pressed|vec![egui::Event::PointerMoved(transition_pos),egui::Event::PointerButton{pos:transition_pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}];
        assert!(paint(&next,2,events(true)).0.is_empty());let(commands,_)=paint(&next,2,events(false));assert_eq!(commands.len(),1);assert!(matches!(&commands[0],Command::TextExtrusion{value:Some(e),..}if e.bevel.as_ref().is_some_and(|b|b.adaptive_transition==Some(text3d::AdaptiveTransition::Legacy))));
        session.apply(session.revision(),&commands).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,next);
        let mut value=doc.composition().layers.iter().find(|l|l.id==id).unwrap().extrusion.clone().unwrap();value.bevel=None;
        let plain=text3d::set(&doc,&id,Some(value)).unwrap();let (none,labels)=paint(&plain,3,vec![]);assert!(none.is_empty());let pos=labels.iter().find(|(s,_)|s=="Bevel").expect("native create bevel checkbox").1;
        let events=|pressed|vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}];
        assert!(paint(&plain,3,events(true)).0.is_empty());let(commands,_)=paint(&plain,3,events(false));assert_eq!(commands.len(),1);assert!(matches!(&commands[0],Command::TextExtrusion{value:Some(e),..}if e.bevel.as_ref().is_some_and(|b|b.smooth&&b.adaptive&&b.regularized_transition())));
        let mut author=Session::new(plain.clone()).unwrap();author.apply(author.revision(),&commands).unwrap();author.undo(author.revision()).unwrap();assert_eq!(author.snapshot().document,plain);


    }
}
