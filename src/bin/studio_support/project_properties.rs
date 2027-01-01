use super::*;
const DISPLAY: &str = "org.aetherflow.display";
pub(super) fn timecode(doc: &Document) -> bool {
    doc.extensions
        .get(DISPLAY)
        .and_then(|v| v.get("timecode"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}
pub(super) fn frame_label(doc: &Document, frame: i64) -> String {
    if !timecode(doc) {
        return frame.to_string();
    }
    let fps = (doc.composition().fps.seconds().round() as i64).max(1);
    let f = frame.max(0);
    format!(
        "{:02}:{:02}:{:02}:{:02}",
        f / fps / 3600,
        f / fps / 60 % 60,
        f / fps % 60,
        f % fps
    )
}
pub(super) fn background(doc: &Document) -> Option<[u8; 3]> {
    background_for(doc,&doc.composition().id)
}
pub(super) fn background_for(doc:&Document,id:&str)->Option<[u8;3]>{
    serde_json::from_value(doc.extensions.get(DISPLAY)?.get("backgrounds")?.get(id)?.clone()).ok()
}
pub(super) fn set_background(doc:&mut Document,id:&str,color:Option<[u8;3]>){
    if background_for(doc,id)==color{return;}
    match color {
        Some(rgb)=>{
            let display=doc.extensions.entry(DISPLAY.into()).or_insert_with(||serde_json::json!({}));
            if !display.is_object(){*display=serde_json::json!({});}
            if !display.get("backgrounds").is_some_and(|v|v.is_object()){display["backgrounds"]=serde_json::json!({});}
            display["backgrounds"][id]=serde_json::json!(rgb);
        }
        None=>{
            if let Some(colors)=doc.extensions.get_mut(DISPLAY).and_then(|v|v.get_mut("backgrounds")).and_then(|v|v.as_object_mut()){colors.remove(id);}
        }
    }
}

fn water_caustics_fields(ui:&mut egui::Ui,doc:&mut Document,id:&str)->bool{
    use aetherflow_headless::caustic_scope as cs;
    let old=cs::authored(doc,id);let mut next=old.clone();
    let engine=doc.compositions.iter().find(|c|c.id==id).map(|c|c.render_engine.engine).unwrap_or_default();
    let header=egui::CollapsingHeader::new("Water Caustics · native").id_salt(("native-water-caustics",id)).default_open(old.enabled).show(ui,|ui|{
        ui.small("Bounded Advanced 3D water caustics: one editable Water Surface, diffuse native cube floor (+Z face), one completely submerged native cube, one Directional light.");
        fn pick(ui:&mut egui::Ui,label:&str,field:&mut String,items:Vec<(String,String)>,other:&[String]){
            let value=items.iter().find(|(k,_)|k==field).map(|(_,label)|label.clone()).unwrap_or_else(||if field.is_empty(){"Select layer…".into()}else{"Missing selected layer".into()});
            icons::property_row(ui,label,|ui|{
                let chooser=egui::ComboBox::from_id_salt(("native-caustics-layer",label)).selected_text(value).show_ui(ui,|ui|{
                    ui.selectable_value(field,String::new(),"None");
                    for(k,n)in items{ui.add_enabled_ui(!other.contains(&k)||k.as_str()==field.as_str(),|ui|{let r=ui.selectable_value(field,k.clone(),n);
                        #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new(("native-caustics-choice",label,k)),r.rect));
                        #[cfg(not(test))] let _=r;
                    });}
                });
                #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("native-caustics-selector",label)),chooser.response.rect));
                #[cfg(not(test))]let _=chooser;
            });
        }
        pick(ui,"Water Surface",&mut next.water,cs::candidates(doc,id,"water"),&[]);
        pick(ui,"Floor (+Z cap)",&mut next.floor,cs::candidates(doc,id,"floor"),&[next.submerged_cube.clone()]);
        pick(ui,"Submerged Cube",&mut next.submerged_cube,cs::candidates(doc,id,"cube"),&[next.floor.clone()]);
        pick(ui,"Directional Light",&mut next.light,cs::candidates(doc,id,"light"),&[]);
        if [&next.water,&next.floor,&next.submerged_cube,&next.light].iter().any(|v|v.is_empty()){next.enabled=false;}
        let complete=![&next.water,&next.floor,&next.submerged_cube,&next.light].iter().any(|v|v.is_empty());
        let enable=ui.add_enabled(complete,egui::Checkbox::new(&mut next.enabled,"Enable Water Caustics"));
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("native-water-caustics-enable"),enable.rect));
        #[cfg(not(test))]let _=enable;
        if engine==aetherflow_headless::scene_render_settings::Engine::FastRaster{ui.small("Inactive in Fast Raster. Selections are retained for Advanced 3D.");}
        icons::property_row(ui,"Photon quality",|ui|{
            egui::ComboBox::from_id_salt("native-water-photon-quality").selected_text(if next.photon_grid==128{"16,384 photons"}else{"65,536 photons"}).show_ui(ui,|ui|{
                ui.selectable_value(&mut next.photon_grid,128,"16,384 photons");ui.selectable_value(&mut next.photon_grid,256,"65,536 photons");
            })
        });
        ui.small("Use Scene Refraction + Direct Lights/Shadows. Current native tier does not support GI, AO, environment/reflection passes, motion blur, DOF, nested scenes, or Region Render. Unsupported scenes report an error rather than fake caustics.");
    });
    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("native-water-caustics-header"),header.header_response.rect));
    #[cfg(not(test))]let _=header;
    if next==old{return false;}
    cs::set_authored(doc,id,next).is_ok()
}

pub(super) fn background_field(ui:&mut egui::Ui,color:&mut Option<[u8;3]>){
    icons::property_row(ui,"Viewer Background",|ui|{
        let mut rgb=color.unwrap_or([0,0,0]);
        if ui.color_edit_button_srgb(&mut rgb).on_hover_text("Display only; exports retain alpha").changed(){*color=Some(rgb);}
        if color.is_some() && ui.small_button("Reset").on_hover_text("Default transparency checker; black when solid backdrop is selected").clicked(){*color=None;}
    });
    ui.small("Viewer only · does not affect renders or exports");
}
pub(super) fn boolean_controls(ui:&mut egui::Ui,s:&mut aetherflow_headless::boolean_geometry::Settings,extra_connected:bool,allow_mode_change:bool){
    use aetherflow_headless::boolean_geometry::Operation;
    icons::property_row(ui,"Operation",|ui|{
        let combo=egui::ComboBox::from_id_salt("native-boolean-op").selected_text(s.operation.label()).show_ui(ui,|ui|{
            for op in Operation::ALL{let option=ui.selectable_value(&mut s.operation,op,op.label());
                #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("native-boolean-operation-test",op.label())),option.rect));
                #[cfg(not(test))]let _=option;
            }
        });
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("native-boolean-op-selector-test"),combo.response.rect));
        #[cfg(not(test))]let _=combo;
    });
    let mut rectilinear=s.rectilinear;
    let r=ui.add_enabled(allow_mode_change&&!extra_connected,egui::Checkbox::new(&mut rectilinear,"Rectilinear / Multiple Cutters"));
    #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new("native-boolean-rectilinear-toggle"),r.rect));
    if r.changed(){s.rectilinear=rectilinear;if rectilinear{s.manifold=false;s.extra_transforms=vec![Default::default();6];}else{s.extra_transforms.clear();}}
    let mut manifold=s.manifold;
    let robust=ui.add_enabled(allow_mode_change&&!extra_connected,egui::Checkbox::new(&mut manifold,"Robust Manifold / Multiple Cutters"));
    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("native-boolean-manifold-toggle"),robust.rect));
    if robust.changed(){s.manifold=manifold;if manifold{s.rectilinear=false;if s.extra_transforms.is_empty(){s.extra_transforms=vec![Default::default();6];}}else{s.extra_transforms.clear();}}
    
    if s.rectilinear{ui.small("Exact axis-aligned solid boxes / nested Rectilinear Boolean. A and B required; C–H optional. Difference removes union of all connected cutters; no arbitrary rotation or voxel approximation.");}
    else if s.manifold{ui.small("Robust native closed-mesh Boolean; local XYZ (Y up), no timeline transform bake. Up to eight operands, no imported/open/self-intersecting inputs. Assign output material downstream; actual corner UV/normals and surviving regions are retained. General cut-lip bevel not supported yet.");}
    else{ui.small("Native closed convex operands only. Local XYZ geometry (Y up); timeline layer transforms are not baked. A − B subtracts B from A.");}
    let mut transforms=vec![("Geometry A",&mut s.a),("Geometry B",&mut s.b)];
    transforms.extend(["Geometry C","Geometry D","Geometry E","Geometry F","Geometry G","Geometry H"].into_iter().zip(s.extra_transforms.iter_mut()));
    for (name,t) in transforms{
        egui::CollapsingHeader::new(format!("{name} · local transform")).default_open(name=="Geometry B").show(ui,|ui|{
            for (label,values,lo,hi,speed) in [("Translate (px)",&mut t.translation,-10000.,10000.,0.5),("Rotate (°)",&mut t.rotation,-36000.,36000.,0.2),("Scale",&mut t.scale,0.001,100.,0.01)]{
                ui.label(label);ui.horizontal_wrapped(|ui|{for (axis,v) in values.iter_mut().enumerate(){
                    ui.add(egui::DragValue::new(v).prefix(["X ","Y ","Z "][axis]).range(lo..=hi).speed(speed));
                }});
            }
        });
    }
}
pub(super) fn profile_solid_controls(ui:&mut egui::Ui,form:&mut aetherflow_headless::profile_solid::Form){
    use aetherflow_headless::profile_solid::{Axis,Form};
    match form{
        Form::Fill=>{ui.small("Native planar fill · zero thickness. For volume, connect the original Profile to Extrude Profile instead.");}
        Form::Sweep{segments,scale}=>{
            ui.small("Curve-local XYZ · open ends capped");
            icons::property_row(ui,"Segments",|ui|ui.add(icons::Number::new(segments).range(4..=128)));
            icons::property_row(ui,"Profile scale",|ui|ui.add(icons::Number::new(scale).range(0.001..=10.).speed(0.002)));
        }
        Form::Revolve{axis,offset,degrees,segments}=>{
            ui.small("Partial turns are capped. A full turn welds the seam.");
            ui.horizontal(|ui|{
                ui.label("Axis");
                ui.selectable_value(axis,Axis::X,"X");
                ui.selectable_value(axis,Axis::Y,"Y");
            });
            icons::property_row(ui,"Radial offset",|ui|ui.add(icons::Number::new(offset).range(0.1..=10000.)));
            icons::property_row(ui,"Angle °",|ui|ui.add(icons::Number::new(degrees).range(1.0..=360.)));
            icons::property_row(ui,"Segments",|ui|ui.add(icons::Number::new(segments).range(3..=256)));
        }
        Form::Bevel{depth,width}=>{
            ui.small("Convex profile · both cap rims");
            icons::property_row(ui,"Depth",|ui|ui.add(icons::Number::new(depth).range(0.1..=1000.)));
            icons::property_row(ui,"Bevel width",|ui|ui.add(icons::Number::new(width).range(0.01..=499.99).speed(0.1)));
        }
        Form::RoundedBevel{depth,width,corner_radius,segments,corner_segments}=>{
            ui.small("True round shoulders and outline · static convex 4–8 corners");
            icons::property_row(ui,"Depth",|ui|ui.add(icons::Number::new(depth).range(0.1..=1000.)));
            icons::property_row(ui,"Shoulder radius",|ui|ui.add(icons::Number::new(width).range(0.01..=499.99).speed(0.1)));
            icons::property_row(ui,"Outline corner radius",|ui|ui.add(icons::Number::new(corner_radius).range(0.02..=1000.).speed(0.1)));
            icons::property_row(ui,"Shoulder segments",|ui|ui.add(icons::Number::new(segments).range(2..=6)));
            icons::property_row(ui,"Corner segments",|ui|ui.add(icons::Number::new(corner_segments).range(2..=4)));
            ui.small("Corner radius must exceed shoulder radius and fit adjacent edges. Bounded true Height; no Fine mode.");
        }
    }
}
pub(super) fn deformation_controls(ui:&mut egui::Ui,step:&mut aetherflow_headless::deformation::Step){
    use aetherflow_headless::deformation::{Anchor,Kind};
    let limit=if step.kind==Kind::Twist{360.}else{180.};
    ui.small("Object-local Y deformation axis · locator independent of the mesh transform");
    let angle=icons::property_row(ui,"Angle °",|ui|ui.add(icons::Number::new(&mut step.angle).range(-limit..=limit).speed(0.5)));
    ui.data_mut(|d|d.insert_temp(egui::Id::new("native-modeling-scalar-response"),(angle.id,angle.changed(),angle.dragged()||angle.drag_started(),angle.drag_stopped())));
    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("geometry-numeric-angle-rect"),angle.rect));
    icons::property_row(ui,"Lower limit",|ui|ui.add(icons::Number::new(&mut step.lower).range(-100000. ..=step.upper-0.1)));
    icons::property_row(ui,"Upper limit",|ui|ui.add(icons::Number::new(&mut step.upper).range(step.lower+0.1..=100000.)));
    ui.horizontal(|ui|{ui.label("Anchor");ui.selectable_value(&mut step.anchor,Anchor::Lower,"Lower");ui.selectable_value(&mut step.anchor,Anchor::Upper,"Upper");});
    icons::property_row(ui,"Subdivisions",|ui|ui.add(icons::Number::new(&mut step.subdivisions).range(0..=4)));
    for (label,values,min,max,speed) in [("Locator position",&mut step.position,-100000.,100000.,1.),("Locator rotation °",&mut step.rotation,-36000.,36000.,0.5),("Input scale",&mut step.input_scale,0.01,100.,0.01)]{
        icons::property_row(ui,label,|ui|{let width=icons::property_field_width(ui.available_width(),3);
            for (axis,value) in values.iter_mut().enumerate(){ui.add_sized([width,icons::PROPERTY_ROW_HEIGHT],icons::Number::new(value).prefix(["X ","Y ","Z "][axis]).range(min..=max).speed(speed));}
        });
    }
    ui.small("Limits preserve the anchored section and carry the opposite end rigidly. Increase subdivisions for sharp bends; 65,535 triangle maximum.");
}
pub(super) fn edge_bevel_values(ui:&mut egui::Ui,width:&mut f64,segments:&mut u8,custom_connected:bool){
    let amount=icons::property_row(ui,"Amount",|ui|ui.add(icons::Number::new(width).range(0.1..=100.).speed(0.1)))
        .on_hover_text("Bevel width in source-local pixels. Reduce the width if a facet collapses.");
    ui.data_mut(|d|d.insert_temp(egui::Id::new("native-modeling-scalar-response"),(amount.id,amount.changed(),amount.dragged()||amount.drag_started(),amount.drag_stopped())));
    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("geometry-numeric-bevel-rect"),amount.rect));
    let range=if custom_connected{2..=5}else{1..=12};
    icons::property_row(ui,"Resolution",|ui|ui.add(icons::Number::new(segments).range(range))).on_hover_text(
        if custom_connected{"Custom cross-section · 2–5 segments."}else{"1 = physical chamfer. Native standalone Cube 2–12; ordered convex or certified local dihedral cages 2–5. Facet budget applies."});
}
pub(super) fn edge_bevel_options(ui:&mut egui::Ui,bypass:&mut bool){
    egui::CollapsingHeader::new("Options").id_salt("edge-bevel-options").default_open(false).show(ui,|ui|{
        ui.checkbox(bypass,"Bypass Edge Bevel");
        ui.small("Geometry compatibility").on_hover_text("Certified native Cube, static closed convex Shape/Curve3D Profile, and supported ordered/Chip cages. Curved outlines use actual sampling (up to 14 sides and 3 px chord error). Convex tapered and certified local dihedral cages support ordered bevel and optional Smooth Subdivision; folding, excessive-width and unsupported topology are refused. See the actual connection error for details.");
    });
}
pub(super) fn stone_modifier_controls(ui:&mut egui::Ui,step:&mut aetherflow_headless::stone_modifiers::Step){
    use aetherflow_headless::stone_modifiers::Step;
    if matches!(step,Step::FractureChip{..}){
        ui.weak("Real planar cuts on eligible welded native Cube modeling/deformation chains; legacy closed convex Profile also supported. Disjoint caps allowed; holes and unsafe topology refuse.");
    }else if !matches!(step,Step::EdgeBevel{..}){ui.weak("Terminal actual geometry field. Put Edge Bevel before grooves/ledges; post-field bevel is not supported.");}

    use aetherflow_headless::stone_modifiers::Step::*;
    match step{
        FractureChip{seed,count,depth,scale,irregularity,front_only,focus,bypass,..}=>{
            ui.checkbox(bypass,"Bypass Fracture / Chip");
            icons::property_row(ui,"Seed",|ui|ui.add(icons::Number::new(seed).range(0..=65534)));
            icons::property_row(ui,"Cuts",|ui|ui.add(icons::Number::new(count).range(1..=6)));
            icons::property_row(ui,"Cut depth (px)",|ui|ui.add(icons::Number::new(depth).range(0.1..=200.).speed(0.2)));
            icons::property_row(ui,"Plane scale",|ui|ui.add(icons::Number::new(scale).range(0.2..=4.).speed(0.02)));
            icons::property_row(ui,"Irregularity",|ui|ui.add(icons::Number::new(irregularity).range(0. ..=1.).speed(0.01)));
            ui.checkbox(front_only,"Front corners only");let mut active=focus.is_some();if ui.checkbox(&mut active,"Focus corner (local XY)").changed(){*focus=active.then_some([0.,0.]);}
            if let Some(f)=focus{for (i,v) in f.iter_mut().enumerate(){icons::property_row(ui,["Focus X","Focus Y (up)"][i],|ui|ui.add(icons::Number::new(v).range(-1. ..=1.).speed(0.02)));}}
            ui.small("True closed planar wedge cuts; normalized local XY focus; does not cut an arbitrary interior pocket.");
        },
        EdgeBevel{width,segments,profile,bypass,..}=>{
            edge_bevel_values(ui,width,segments,profile.is_some());
            edge_bevel_options(ui,bypass);
        },
        FractureShoulder{rows,smooth_seams,bypass,..}=>{
            ui.checkbox(bypass,"Bypass Fracture Shoulder");
            ui.small("Explicit real cross-section rows. Local XY is normalized (Y up), offsets are lateral px (+ left of path), heights signed +Z px. Perimeter stays zero, with hard geometric slope boundaries.");
            let n=rows.len();let cols=rows[0].section.len();let mut remove=None;let mut insert=None;
            ui.horizontal_wrapped(|ui|{
                ui.label("Rounded normal seams");
                for j in 1..cols-1{
                    let mut smooth=smooth_seams.contains(&(j as u8));
                    if ui.checkbox(&mut smooth,format!("Band {j} / {}",j+1)).changed(){
                        smooth_seams.retain(|&i|i!=j as u8);
                        if smooth{smooth_seams.push(j as u8);smooth_seams.sort_unstable();}
                    }
                }
            });

            for i in 0..n{ui.push_id(("shoulder-row",i),|ui|{
                ui.horizontal(|ui|{ui.strong(format!("Section row {}",i+1));if n>3&&i>0&&i+1<n&&ui.small_button("Remove row").clicked(){remove=Some(i);}if n<12&&i+1<n&&ui.small_button("Insert midpoint row").clicked(){insert=Some(i);}});
                for axis in 0..2{icons::property_row(ui,["Local X","Local Y (up)"][axis],|ui|ui.add(icons::Number::new(&mut rows[i].point[axis]).range(-1. ..=1.).speed(0.01)));}
                for j in 0..cols{ui.push_id(j,|ui|{
                    let lo=if j>0{rows[i].section[j-1][0]+0.2}else{-100.};let hi=if j+1<cols{rows[i].section[j+1][0]-0.2}else{100.};
                    icons::property_row(ui,format!("Band {} offset px",j+1).as_str(),|ui|ui.add(icons::Number::new(&mut rows[i].section[j][0]).range(lo..=hi).speed(0.1)));
                    if i>0&&i+1<n&&j>0&&j+1<cols{icons::property_row(ui,"Height px",|ui|ui.add(icons::Number::new(&mut rows[i].section[j][1]).range(-100. ..=100.).speed(0.1)));}
                });}
            });}
            if let Some(i)=remove{rows.remove(i);}else if let Some(i)=insert{let a=&rows[i];let b=&rows[i+1];let next=aetherflow_headless::stone_modifiers::ShoulderRow{point:std::array::from_fn(|k|(a.point[k]+b.point[k])*0.5),section:a.section.iter().zip(&b.section).map(|(a,b)|std::array::from_fn(|k|(a[k]+b[k])*0.5)).collect()};rows.insert(i+1,next);}
            ui.horizontal(|ui|{if cols<9&&rows.iter().all(|r|r.section[cols-1][0]-r.section[cols-2][0]>=0.4)&&ui.button("Add bevel band").clicked(){for r in rows.iter_mut(){let a=r.section[cols-2];let b=r.section[cols-1];r.section.insert(cols-1,std::array::from_fn(|k|(a[k]+b[k])*0.5));}}if cols>3&&ui.button("Remove last interior band").clicked(){for r in rows.iter_mut(){r.section.remove(cols-2);}smooth_seams.retain(|&j|usize::from(j)<cols-2);}});
        }
        DirectionalFacet{paths,section,taper,bypass,..}=>{
            ui.checkbox(bypass,"Bypass Directional Facet / Ledge");
            ui.small("True signed local +Z front displacement. Positive section is left of the directed path. Shared cap boundary and mesh XY remain fixed.");
            icons::property_row(ui,"End taper",|ui|ui.add(icons::Number::new(taper).range(0.05..=1.).speed(0.01)));
            let mut insert=None;let mut remove=None;let n=section.len();
            for i in 1..n-1{
                let lo=section[i-1][0]+0.08;let hi=section[i+1][0]-0.08;
                ui.push_id(i,|ui|{
                    ui.horizontal(|ui|{ui.strong(format!("Section point {i}"));if n>3&&ui.small_button("Remove").clicked(){remove=Some(i);}});
                    if lo<=hi{icons::property_row(ui,"Lateral offset",|ui|ui.add(icons::Number::new(&mut section[i][0]).range(lo..=hi).speed(0.01)));}
                    icons::property_row(ui,"Signed height",|ui|ui.add(icons::Number::new(&mut section[i][1]).range(-1. ..=1.).speed(0.01)));
                    if n<9&&section[i+1][0]-section[i][0]>=0.16&&ui.small_button("Insert section midpoint").clicked(){insert=Some(i);}
                });
            }
            if let Some(i)=remove{section.remove(i);}else if let Some(i)=insert{section.insert(i+1,[(section[i][0]+section[i+1][0])*0.5,(section[i][1]+section[i+1][1])*0.5]);}
            let mut remove_path=None;let mut added=false;let total=paths.iter().map(|p|p.knots.len()).sum::<usize>();let count=paths.len();
            for(pi,path)in paths.iter_mut().enumerate(){ui.push_id(("facet",pi),|ui|{
                ui.horizontal(|ui|{ui.strong(format!("Path {}",pi+1));if count>1&&ui.small_button("Remove path").clicked(){remove_path=Some(pi);}});
                let mut remove_knot=None;let n=path.knots.len();for(i,k)in path.knots.iter_mut().enumerate(){ui.push_id(i,|ui|{
                    ui.horizontal(|ui|{ui.label(format!("Knot {}",i+1));if n>2&&ui.small_button("Remove knot").clicked(){remove_knot=Some(i);}});
                    for axis in 0..2{icons::property_row(ui,["Local X","Local Y (up)"][axis],|ui|ui.add(icons::Number::new(&mut k.point[axis]).range(-1. ..=1.).speed(0.01)));}
                    icons::property_row(ui,"Width (px)",|ui|ui.add(icons::Number::new(&mut k.width).range(2. ..=100.).speed(0.1)));
                    icons::property_row(ui,"Amplitude (px)",|ui|ui.add(icons::Number::new(&mut k.depth).range(0.1..=100.).speed(0.1)));
                });}if let Some(i)=remove_knot{path.knots.remove(i);}
                if n<12&&total<32&&!added&&ui.small_button("Insert midpoint knot").clicked(){let j=path.knots.len()-1;let a=&path.knots[j-1];let b=&path.knots[j];let k=aetherflow_headless::stone_modifiers::GrooveKnot::new(std::array::from_fn(|k|(a.point[k]+b.point[k])*0.5),(a.width+b.width)*0.5,(a.depth+b.depth)*0.5);path.knots.insert(j,k);added=true;}
            });}
            if let Some(i)=remove_path{paths.remove(i);}
            if count<4&&total<=30&&!added&&ui.small_button("Add facet path").clicked(){let a=paths[0].knots[0].clone();let b=paths[0].knots[1].clone();let dy=if a.point[1]<0.5&&b.point[1]<0.5{0.2}else{-0.2};let shift=|mut k:aetherflow_headless::stone_modifiers::GrooveKnot|{k.point[1]=(k.point[1]+dy).clamp(-1.,1.);k};paths.push(aetherflow_headless::stone_modifiers::GroovePath{knots:vec![shift(a),shift(b)]});}
            ui.small("Ordered signed section, zero endpoints; width and amplitude in local px. One terminal directional profile replaces radial deform/fissure on this certified planar cap.");
        }
        FissureGroove{paths,seed,irregularity,profile,planar_cap,bypass,..}=>{
            ui.checkbox(bypass,"Bypass Fissure / Groove");let mode=ui.checkbox(planar_cap,"Planar cap (interior fissure)");
            #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new("stone-planar-fissure-mode"),mode.rect));
            #[cfg(not(test))]let _=mode;
            if *planar_cap{ui.small("True local cap incision. Keeps perimeter and beveled sides fixed. Use for interior cracks on curved/straight certified stones after convex bevel.");}
            icons::property_row(ui,"Seed",|ui|ui.add(icons::Number::new(seed).range(0..=65534)));
            icons::property_row(ui,"Irregularity",|ui|ui.add(icons::Number::new(irregularity).range(0. ..=1.).speed(0.01)));
            icons::property_row(ui,"Profile",|ui|ui.add(icons::Number::new(profile).range(0.5..=2.5).speed(0.02)));
            ui.small("Editable front paths, normalized local XY (Y up). Variable width and depth in local px. Up to four branches / 32 knots, terminal true geometry.");
            let total=paths.iter().map(|p|p.knots.len()).sum::<usize>();let count=paths.len();let mut remove=None;let mut added=false;
            for(pi,path)in paths.iter_mut().enumerate(){ui.push_id(pi,|ui|{
                ui.horizontal(|ui|{ui.strong(format!("Path {}",pi+1));if count>1&&ui.small_button("Remove path").clicked(){remove=Some(pi);}});
                let mut remove_knot=None;let n=path.knots.len();for(i,k)in path.knots.iter_mut().enumerate(){ui.push_id(i,|ui|{
                    ui.horizontal(|ui|{ui.label(format!("Knot {}",i+1));if n>2&&ui.small_button("Remove knot").clicked(){remove_knot=Some(i);}});
                    for axis in 0..2{icons::property_row(ui,["Local X","Local Y (up)"][axis],|ui|ui.add(icons::Number::new(&mut k.point[axis]).range(-1. ..=1.).speed(0.01)));}
                    icons::property_row(ui,"Width (px)",|ui|ui.add(icons::Number::new(&mut k.width).range(2. ..=100.).speed(0.1)));
                    icons::property_row(ui,"Depth (px)",|ui|ui.add(icons::Number::new(&mut k.depth).range(0.1..=100.).speed(0.1)));
                });}if let Some(i)=remove_knot{path.knots.remove(i);}
                if n<12&&total<32&&!added&&ui.small_button("Insert midpoint knot").clicked(){let j=path.knots.len()-1;let a=&path.knots[j-1];let b=&path.knots[j];let k=aetherflow_headless::stone_modifiers::GrooveKnot::new(std::array::from_fn(|k|(a.point[k]+b.point[k])*0.5),(a.width+b.width)*0.5,(a.depth+b.depth)*0.5);path.knots.insert(j,k);added=true;}
            });}if let Some(i)=remove{paths.remove(i);}
            if count<4&&total<=30&&!added&&ui.small_button("Add branch").clicked(){let a=paths[0].knots[paths[0].knots.len()/2].clone();let y=if a.point[1]>0.{(a.point[1]-0.4).max(-1.)}else{(a.point[1]+0.4).min(1.)};let b=aetherflow_headless::stone_modifiers::GrooveKnot::new([a.point[0],y],(a.width*0.7).max(2.),(a.depth*0.7).max(0.1));paths.push(aetherflow_headless::stone_modifiers::GroovePath{knots:vec![a,b]});}
            ui.small("Overlapping paths blend by bounded maximum depth. Motion refines a coarser welded groove; Final stays authored. Widen paths if object budget or orientation guard refuses.");
        }
        SurfaceDeform{seed,depth,scale,irregularity,subdivisions,recess,bypass,..}=>{
            ui.checkbox(bypass,"Bypass Surface Deform");icons::property_row(ui,"Seed",|ui|ui.add(icons::Number::new(seed).range(0..=65534)));
            icons::property_row(ui,"Depth (px)",|ui|ui.add(icons::Number::new(depth).range(0. ..=100.).speed(0.1)));
            icons::property_row(ui,"Field frequency",|ui|ui.add(icons::Number::new(scale).range(0.25..=12.).speed(0.05)));
            icons::property_row(ui,"Irregularity",|ui|ui.add(icons::Number::new(irregularity).range(0. ..=1.).speed(0.01)));
            icons::property_row(ui,"Subdivisions",|ui|ui.add(icons::Number::new(subdivisions).range(1..=3)));
            let mut active=recess.is_some();if ui.checkbox(&mut active,"Localized front recess").changed(){*recess=active.then_some(aetherflow_headless::stone_modifiers::Recess{focus:[0.,0.],radius:0.5});}
            if let Some(r)=recess{for(i,v)in r.focus.iter_mut().enumerate(){icons::property_row(ui,["Recess X","Recess Y (up)"][i],|ui|ui.add(icons::Number::new(v).range(-1. ..=1.).speed(0.02)));}icons::property_row(ui,"Recess radius",|ui|ui.add(icons::Number::new(&mut r.radius).range(0.1..=1.5).speed(0.02)));}
            ui.small("Actual welded radial relief; terminal step, 8192-face object budget. No separate closed Height on this recipe.");
        }
    }
}
pub(super) fn fractal_deform_controls(ui:&mut egui::Ui,s:&mut aetherflow_headless::fractal_deform::Settings){
    use aetherflow_headless::fractal_deform::{Direction,Family};
    icons::property_row(ui,"Noise family",|ui|egui::ComboBox::from_id_salt("fractal-deform-family").selected_text(format!("{:?}",s.family)).show_ui(ui,|ui|{
        for(f,label)in [(Family::Regular,"Regular"),(Family::Fbm,"Fractal / fBm"),(Family::Ridged,"Ridged"),(Family::Billow,"Billow")]{ui.selectable_value(&mut s.family,f,label);}
    }));
    icons::property_row(ui,"Direction",|ui|egui::ComboBox::from_id_salt("fractal-deform-direction").selected_text(format!("{:?}",s.direction)).show_ui(ui,|ui|{
        for(f,label)in [(Direction::Radial,"Radial"),(Direction::X,"Local X"),(Direction::Y,"Local Y"),(Direction::Z,"Local Z")]{ui.selectable_value(&mut s.direction,f,label);}
    }));
    icons::property_row(ui,"Amount (px)",|ui|ui.add(icons::Number::new(&mut s.amount).range(-50. ..=50.).speed(0.1)));
    icons::property_row(ui,"Seed",|ui|ui.add(icons::Number::new(&mut s.seed).range(0..=65534)));
    icons::property_row(ui,"Frequency",|ui|ui.add(icons::Number::new(&mut s.frequency).range(0.125..=16.).speed(0.05)));
    if s.family!=Family::Regular{
        icons::property_row(ui,"Octaves",|ui|ui.add(icons::Number::new(&mut s.octaves).range(1..=6)));
        icons::property_row(ui,"Lacunarity",|ui|ui.add(icons::Number::new(&mut s.lacunarity).range(1. ..=3.).speed(0.01)));
        icons::property_row(ui,"Gain",|ui|ui.add(icons::Number::new(&mut s.gain).range(0. ..=1.).speed(0.005)));
    }
    ui.add_enabled(s.subdivisions<=3,egui::Checkbox::new(&mut s.high_detail,"High Detail"));
    let maximum=if s.high_detail{4}else{3};icons::property_row(ui,"Subdivisions",|ui|ui.add(icons::Number::new(&mut s.subdivisions).range(0..=maximum)));
    ui.small(if s.high_detail{"Welded native geometry, up to 32,768 triangles within scene budgets."}else{"Welded native geometry, up to 8,192 triangles. High Detail enables a higher certified budget."});
}
pub(super) fn texture_displace_controls(ui:&mut egui::Ui,s:&mut aetherflow_headless::texture_displace::Settings){
 use aetherflow_headless::texture_displace::Projection;
 icons::property_row(ui,"Projection",|ui|egui::ComboBox::from_id_salt("texture-displace-projection").selected_text(format!("{:?}",s.projection)).show_ui(ui,|ui|{
  for(p,label)in[(Projection::XY,"XY → Z"),(Projection::XZ,"XZ → Y"),(Projection::YZ,"YZ → X")]{ui.selectable_value(&mut s.projection,p,label);}
 }));
 icons::property_row(ui,"Amount (px)",|ui|ui.add(icons::Number::new(&mut s.amount).range(-50. ..=50.).speed(0.1)));
 icons::property_row(ui,"Midlevel",|ui|ui.add(icons::Number::new(&mut s.midlevel).range(0. ..=1.).speed(0.005)));
 for i in 0..2{icons::property_row(ui,if i==0{"Scale U"}else{"Scale V"},|ui|ui.add(icons::Number::new(&mut s.scale[i]).range(0.125..=16.).speed(0.02)));
 icons::property_row(ui,if i==0{"Offset U"}else{"Offset V"},|ui|ui.add(icons::Number::new(&mut s.offset[i]).range(-100. ..=100.).speed(0.01)));}
 icons::property_row(ui,"Repeat",|ui|ui.add(egui::Checkbox::without_text(&mut s.repeat)));
 icons::property_row(ui,"Subdivisions",|ui|ui.add(icons::Number::new(&mut s.subdivisions).range(0..=4)));
 ui.small("Connect a still Image. True welded geometry; up to 32,768 triangles, independent of Material Height.");
}
pub(super) fn guide_picker(ui:&mut egui::Ui,doc:&Document,selected:Option<&str>)->Option<String>{
    let mut picked=None;
    let label=doc.assets.iter().find(|a|Some(a.id.as_str())==selected).map_or("Choose Curve3D…",|a|a.name.as_str());
    egui::ComboBox::from_id_salt("profile-curve-guide").selected_text(label).show_ui(ui,|ui|{
        for a in doc.assets.iter().filter(|a|a.kind=="null"&&doc.extensions.get(aetherflow_headless::curve3d::EXT).and_then(|v|v.get(a.id.as_str())).is_some()){
            if ui.selectable_label(Some(a.id.as_str())==selected,&a.name).clicked(){picked=Some(a.id.clone());}
        }
    });
    picked
}
impl Studio {
    pub(super) fn time_display_settings(&mut self, ui: &mut egui::Ui) {
        let mut doc = self.session.snapshot().document;
        let old = timecode(&doc);
        let mut enabled = old;
        egui::ComboBox::from_label("Time display")
            .selected_text(if enabled { "Timecode" } else { "Frames" })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut enabled, false, "Frames");
                ui.selectable_value(&mut enabled, true, "Timecode (non-drop-frame)");
            });
        if enabled != old {
            let value = doc
                .extensions
                .entry(DISPLAY.into())
                .or_insert_with(|| serde_json::json!({}));
            value["timecode"] = enabled.into();
            self.replace_project(doc);
        }
    }
    pub(super) fn time_field(&mut self, ui: &mut egui::Ui, doc: &Document, frames: i64) {
        if timecode(doc) {
            ui.monospace(frame_label(doc, self.frame))
                .on_hover_text("Non-drop-frame timecode · Drag the ruler to scrub");
        } else if ui
            .add(
                icons::Number::new(&mut self.frame)
                    .range(0..=frames - 1)
                    .prefix("Frame "),
            )
            .changed()
        {
            self.playing = false;
        }
    }
    pub(super) fn primitive_item_controls(&mut self,ui:&mut egui::Ui,id:&str)->bool{
        self.primitive_item_controls_layout(ui,id,None)
    }
    fn primitive_item_controls_layout(&mut self,ui:&mut egui::Ui,id:&str,scope:Option<&properties_layout::Scope>)->bool{
        let doc = self.session.snapshot().document;
        if let Some(owner)=aetherflow_headless::live_geometry_output::asset_owner(&doc,id){
            ui.small("This native geometry is driven by its owning Workflow.");
            if ui.button("Reveal Geometry Output").clicked(){if let Err(e)=self.open_linked_workflow(&owner.workflow,Some(&owner.output)){self.status=e;}}
            return false;
        }
        if let Some((workflow,node))=aetherflow_headless::primitive_workflow::owner(&doc,id){
            ui.small("3D Primitive source is edited in its owning Workflow.");
            if ui.button("Reveal Primitive Node").clicked(){if let Err(e)=self.open_linked_workflow(&workflow,Some(&node)){self.status=e;}}
            return false;
        }
        let Some(item) = doc
            .assets
            .iter()
            .find(|a| a.id == id && a.primitive.is_some())
        else {
            return false;
        };
        let mut primitive = item.primitive.clone().unwrap();
        let mut settings = primitive.source.clone().unwrap_or_default();
        let mut name = item.name.clone();
        let before = (primitive.clone(), settings.clone(), name.clone());
        if scope.is_some(){
            ui.label("Name");ui.text_edit_singleline(&mut name);
        }
        let mut draw=|ui:&mut egui::Ui,this:&mut Studio|{
            if scope.is_some(){
                ui.small("3D source");
                icons::property_row(ui,"Source color",|ui|{icons::color_picker(ui,&mut settings.color);});
            }else{
                icons::property_row(ui,"Name",|ui|{ui.text_edit_singleline(&mut name);});
            }

                if let Some(aetherflow_headless::geometry::Geometry::Boolean(b))=&mut primitive.geometry{
                    let has_extra=!b.extras.is_empty();boolean_controls(ui,&mut b.settings,has_extra,false);
                }else if let Some(aetherflow_headless::geometry::Geometry::Solid(s))=&mut primitive.geometry{
                    ui.label(format!("{} · {}",s.form.name(),s.shape));
                    if s.guide.is_some(){
                        if let Some(pick)=guide_picker(ui,&doc,s.guide.as_deref()){s.guide=Some(pick);}
                    }
                    profile_solid_controls(ui,&mut s.form);
                    if matches!(s.form,aetherflow_headless::profile_solid::Form::RoundedBevel{..}){
                        ui.checkbox(&mut s.metric_uvs,"Continuous metric curved UV").on_hover_text("Front and physical curved edge bands unfold at common texel pitch along arc length. Underside separate.");
                        ui.checkbox(&mut s.fine_relief,"Dense front cap relief").on_hover_text("Refines only the front cap for deeper true geometry Height, tapering to the original curvature-safe shoulder. Lower detail during motion; no scene budget bypass. Steep or folded relief is refused.");
                        if s.fine_relief{
                            ui.checkbox(&mut s.edge_relief,"Sharper local edge relief").on_hover_text("Uses denser near-rim geometry sampling and local signed Height clearance. The actual curved shoulder retains its original curvature limit; the cap cannot enter its lateral reach. No larger triangle budget.");
                            if s.edge_relief{
                                let mut levels=s.linear_levels.unwrap_or([2,2]);let old=levels;
                                ui.horizontal(|ui|{ui.label("Linear subdivisions");ui.label("Preview");ui.add(egui::DragValue::new(&mut levels[0]).range(0..=2));ui.label("Final");ui.add(egui::DragValue::new(&mut levels[1]).range(0..=2));}).response.on_hover_text("Extra cap-only linear sample density before Height; no smoothing or shrinkage. Budget-limited; motion uses the lowest tier.");
                                if levels!=old{s.linear_levels=Some(levels);}
                            }else{s.linear_levels=None;}
                        }else{s.edge_relief=false;s.linear_levels=None;}
                    }else if matches!(s.form,aetherflow_headless::profile_solid::Form::Bevel{..}){
                        ui.checkbox(&mut s.metric_uvs,"Continuous metric edge UV").on_hover_text("Unfold the entire physical bevel perimeter from the top cap at common texel pitch. Underside has a separate planar island. Static straight 4–8 corners only.");
                        ui.checkbox(&mut s.fine_relief,"Fine geometry displacement").on_hover_text("Static four-corner bevel only. 28,672 true refined faces when parked/final; motion keeps 448 faces. Bounded scene ray budget.");
                    }
                }else if let Some(aetherflow_headless::geometry::Geometry::Cube{source,steps})=&mut primitive.geometry{
                    ui.label(format!("Cube · {source}"));
                    for step in steps{ui.push_id(&step.id,|ui|{
                        use aetherflow_headless::quad_model::Operation;
                        match &mut step.op{
                            Operation::Inset{amount,..}=>{ui.label("Inset");ui.add(icons::Number::new(amount).range(0.001..=0.9).speed(0.005));}
                            Operation::Extrude{amount,..}=>{ui.label("Extrude face");ui.add(icons::Number::new(amount).range(0.1..=1000.));}
                            Operation::InsetCaps{caps}=>{for cap in caps{ui.label(format!("{:?} independent inset",cap.face));ui.add(icons::Number::new(&mut cap.amount).range(0.001..=0.9).speed(0.005));}}
                            Operation::ExtrudeCaps{caps}=>{for cap in caps{ui.label(format!("{:?} independent cap",cap.face));ui.add(icons::Number::new(&mut cap.distance).range(0.1..=1000.));ui.add(icons::Number::new(&mut cap.scale).range(0.05..=aetherflow_headless::quad_model::CAP_SCALE_MAX));ui.add(icons::Number::new(&mut cap.roll).range(-45.0..=45.));}}
                            Operation::Bevel{width}=>{ui.label("Edge Bevel");ui.add(icons::Number::new(width).range(0.1..=100.).speed(0.1));}
                            Operation::SegmentedBevel{width,segments,..}=>{ui.label("Segmented Edge Bevel");ui.add(icons::Number::new(width).range(0.1..=100.).speed(0.1));ui.add(icons::Number::new(segments).range(2..=5));}
                            Operation::Smooth{levels,smoothing,crease}=>{
                                ui.label("Subdivision");ui.add(icons::Number::new(levels).range(1..=6));
                                ui.label("Smoothing");ui.add(icons::Number::new(smoothing).range(0.0..=1.).speed(0.01));
                                ui.label("Crease");ui.add(icons::Number::new(crease).range(0.0..=1.).speed(0.01));
                            }
                        }
                    });}
                }else if let Some(aetherflow_headless::geometry::Geometry::Deform(stack))=&mut primitive.geometry{
                    ui.label("Twist / Bend · native source recipe");
                    for step in &mut stack.steps{let id=step.id.clone();ui.push_id(id,|ui|{
                        ui.strong(match step.kind{aetherflow_headless::deformation::Kind::Twist=>"Twist",aetherflow_headless::deformation::Kind::Bend=>"Bend"});
                        deformation_controls(ui,step);
                    });}
                }else if let Some(aetherflow_headless::geometry::Geometry::CellTerraces(s))=&mut primitive.geometry{
                    ui.label(format!("Cell Terrace Profile · {}",s.shape));
                    ui.small("Native closed plates and bevel rings. Shape and GPU material share cell layout. Coordinate controls must be kept synchronized with the Shader workflow.");
                    icons::property_row(ui,"Seed",|ui|{ui.add(icons::Number::new(&mut s.seed).range(0..=65535));});
                    icons::property_row(ui,"Cell Scale",|ui|{ui.add(icons::Number::new(&mut s.cell_scale).range(2.0..=1000.0));});
                    icons::property_row(ui,"Jitter",|ui|{ui.add(icons::Number::new(&mut s.jitter).range(0.0..=1.0));});
                    icons::property_row(ui,"Rotation",|ui|{ui.add(icons::Number::new(&mut s.rotation).range(-360.0..=360.0));});
                    icons::property_row(ui,"Levels",|ui|{ui.add(icons::Number::new(&mut s.levels).range(2..=16));});
                    icons::property_row(ui,"Relief",|ui|{ui.add(icons::Number::new(&mut s.relief).range(0.1..=s.depth*0.3));});
                    icons::property_row(ui,"Plate Bevel",|ui|{ui.add(icons::Number::new(&mut s.bevel).range(0.1..=40.0));});
                    icons::property_row(ui,"Shared Edge Warp",|ui|{ui.add(icons::Number::new(&mut s.edge_warp).range(0.0..=24.0_f64.min(s.cell_scale*0.09)));});
                    icons::property_row(ui,"Jagged Edge Detail",|ui|{ui.add(icons::Number::new(&mut s.edge_raggedness).range(0.0..=6.0));});
                }else if let Some(aetherflow_headless::geometry::Geometry::StoneModifiers(stack))=&mut primitive.geometry{
                    ui.label(format!("Stone Modifiers · {}",stack.source_id()));
                    let graph=aetherflow_headless::modeling_nodes::source_workflow(&doc,id);
                    let linked=graph.is_some();
                    if let Some(name)=graph.as_deref().and_then(|id|aetherflow_headless::workflows::read(&doc).ok()?.workflows.into_iter().find(|w|w.id==id).map(|w|w.name)){
                        ui.add(egui::Label::new(&name).truncate()).on_hover_text(&name);
                    }
                    if ui.button(if linked{"Open Geometry Graph"}else{"Create / Open Geometry Graph"}).on_hover_text("Open the actual editable Modeling graph driving this shared geometry source. All instances keep their independent layer transforms and materials.").clicked(){
                        if let Err(e)=this.open_stone_source_graph(id){this.status=e;}
                    }
                    if linked{
                        ui.small("Geometry is driven by the linked Modeling graph · shared across all source instances.");
                    }else{
                        for step in &mut stack.steps{let id=step.id().to_owned();ui.push_id(id,|ui|stone_modifier_controls(ui,step));}
                    }
                }else if let Some(aetherflow_headless::geometry::Geometry::Shape(g))=&mut primitive.geometry {
                    ui.label(format!("Extrude · {}",g.shape));
                    if let Ok(time)=aetherflow_headless::evaluate::frame_time(doc.composition(), this.frame) {
                        if let Ok(mut depth)=g.depth_at(time) {
                            let changed=ui.horizontal(|ui|{
                                ui.label("Depth");
                                let change=ui.add(icons::Number::new(&mut depth).range(0.1..=1000.)).changed();
                                (change,ui.button("Set key").clicked())
                            }).inner;
                            if changed.0||changed.1 {
                                if let Err(e)=g.edit_depth(time,depth,changed.1){this.status=e.to_string()}
                            }
                            let aetherflow_headless::geometry::Modifier::Extrude{animation,..}=&mut g.modifiers[0];
                            if let Some(track)=animation {
                                ui.small(format!("{} depth keys · linear",track.keys.len()));
                                if track.keys.iter().any(|k|k.time==time)&&ui.button("Remove depth key").clicked(){
                                    track.keys.retain(|k|k.time!=time);
                                    if track.keys.is_empty(){*animation=None;let _=g.edit_depth(time,depth,false);}
                                }
                            }
                            let aetherflow_headless::geometry::Modifier::Extrude{side_tint,..}=&mut g.modifiers[0];
                            icons::property_row(ui,"Side tint",|ui|{icons::color_picker(ui,side_tint);});
                        }
                    }
                } else {
                icons::property_row(ui, "Geometry", |ui| {
                    egui::ComboBox::from_id_salt((id, "geometry"))
                        .selected_text(&primitive.kind)
                        .show_ui(ui, |ui| {
                            for kind in ["cube", "sphere", "cylinder", "plane"] {
                                if ui.selectable_value(&mut primitive.kind, kind.into(), kind).clicked()&&kind=="plane"{primitive.segments=32;}
                            }
                        });
                });
                if primitive.kind=="cube" && ui.button("Create subdivided cube").clicked(){
                    use aetherflow_headless::quad_model::{Operation,Step};
                    this.apply(vec![Command::ModelCube{source:id.to_owned(),steps:vec![Step{
                        id:"smooth".into(),op:Operation::Smooth{levels:2,smoothing:1.,crease:0.}
                    }]}]);
                }
                if !matches!(primitive.kind.as_str(),"cube"|"plane") {
                    icons::property_row(ui, "Segments", |ui| {
                        ui.add(icons::Number::new(&mut primitive.segments).range(8..=64));
                    });
                }
                }
                for (i, axis) in ["Source scale X", "Source scale Y", "Source scale Z"]
                    .iter()
                    .enumerate()
                {
                    icons::property_row(ui, axis, |ui| {
                        ui.add(
                            icons::Number::new(&mut settings.scale[i])
                                .range(0.001..=1000.)
                                .speed(0.01),
                        );
                    });
                }
                if scope.is_none(){
                    icons::property_row(ui,"Source color",|ui|{icons::color_picker(ui,&mut settings.color);});
                }
                ui.small("Shared geometry · layer transforms stay independent");
                ui.small("Source color edits update every instance of this item.");

        };
        if let Some(scope)=scope{
            properties_layout::section(ui,scope,properties_layout::Section::Appearance,"Appearance",false,|ui|draw(ui,self));
        }else{
            egui::CollapsingHeader::new("3D source").id_salt((id,"primitive-source")).default_open(true)
                .show(ui,|ui|draw(ui,self));
        }
        if before != (primitive.clone(), settings.clone(), name.clone()) && self.flush_fields() {
            primitive.source = Some(settings);
            // A pending Timeline field commit during selection must not
            // be replaced by the earlier Project inspector read snapshot.
            let current=self.session.snapshot().document;
            match aetherflow_headless::primitives::edit_source(&current, id, name, primitive) {
                Ok(document) => self.apply(vec![Command::ReplaceDocument { document }]),
                Err(e) => self.status = e.to_string(),
            }
        }
        true
    }
    fn visual_item_model_actions(&mut self,ui:&mut egui::Ui,doc:&Document,item:&aetherflow_headless::document::ProjectItem)->bool{
        let id=item.id.as_str();
        if item.kind=="shape" && item.path_geometry.is_some() && ui.button("Extrude Shape to 3D").on_hover_text("Uses this shared Shape source and its modifiers. Layer overrides stay on the 2D layer.").clicked(){
            self.apply(vec![Command::ExtrudeShape{shape:id.to_owned(),depth:64.}]);
            return true;
        }
        if item.kind=="shape"&&item.path_geometry.is_some(){
            use aetherflow_headless::profile_solid::{Axis,Form,Solid};
            let mut create=None;
            ui.menu_button("Model profile",|ui|{
                if ui.button("Revolve around Y").clicked(){
                    create=Some(Solid{metric_uvs:false,edge_relief:false,linear_levels:None,fine_relief:false,shape:id.to_owned(),guide:None,form:Form::Revolve{axis:Axis::Y,offset:item.size[0]*0.5+10.,degrees:360.,segments:48}});ui.close();
                }
                if ui.button("Bevel profile").clicked(){
                    create=Some(Solid{metric_uvs:false,edge_relief:false,linear_levels:None,fine_relief:false,shape:id.to_owned(),guide:None,form:Form::Bevel{depth:64.,width:5.}});ui.close();
                }
                if ui.button("Rounded bevel profile").clicked(){
                    create=Some(Solid{metric_uvs:true,edge_relief:false,linear_levels:None,fine_relief:false,shape:id.to_owned(),guide:None,
                        form:Form::RoundedBevel{depth:64.,width:5.,corner_radius:9.,segments:3,corner_segments:3}});ui.close();
                }
                ui.separator();
                ui.label("Sweep along");
                let mut has_guide=false;
                // Keep the creation menu flat. A nested ComboBox opens a
                // second popup which can close the parent menu on selection.
                for a in doc.assets.iter().filter(|a|a.kind=="null"&&doc.extensions.get(aetherflow_headless::curve3d::EXT).and_then(|v|v.get(a.id.as_str())).is_some()){
                    has_guide=true;
                    if ui.button(&a.name).clicked(){
                        create=Some(Solid{metric_uvs:false,edge_relief:false,linear_levels:None,fine_relief:false,shape:id.to_owned(),guide:Some(a.id.clone()),form:Form::Sweep{segments:48,scale:0.05}});ui.close();
                    }
                }
                if !has_guide{ui.label("Create a 3D Curve guide first.");}
            });
            if let Some(solid)=create{self.apply(vec![Command::ProfileSolid{solid}]);return true;}
        }
        false
    }
    /// Shared-source data, never Transform Scale or an implicit per-layer edit.
    /// The same native editor::visual_item transaction is used by both panels.
    pub(super) fn visual_item_fields(&mut self,ui:&mut egui::Ui,id:&str,show_size:bool,show_color:bool)->bool{
        let doc=self.session.snapshot().document;
        let Some(item)=doc.assets.iter().find(|a|a.id==id&&matches!(a.kind.as_str(),"solid"|"shape")) else{return false;};
        let mut size=item.size;
        let mut color=item.color_linear.map(|v|v as f32);
        let mut size_changed=false;
        let mut color_changed=false;
        ui.push_id((id,"source-values",show_size,show_color),|ui|{
            if show_color{
                icons::property_row(ui,"Color · linear RGB",|ui|{
                    color_changed|=ui.color_edit_button_rgba_unmultiplied(&mut color).changed();
                });
            }
            if show_size{
                for (axis,label) in [(1,"Height"),(0,"Width")]{
                    icons::property_row(ui,label,|ui|{
                        size_changed|=ui.add(icons::Number::new(&mut size[axis]).range(1.0..=8192.).suffix(" px")).changed();
                    });
                }
            }
        });
        if show_size{
            ui.small(if item.kind=="shape"{"Project Shape item · edits this source, not independent layer copies"}else{"Shared source · updates all instances"});
        }
        if (size_changed||color_changed)&&self.flush_fields() {
            // Preserve fields that were not edited exactly. Use the latest
            // document after flushing pending inspector fields, never a stale
            // replacement snapshot that could discard another edit.
            let current=self.session.snapshot().document;
            let Some(current_item)=current.assets.iter().find(|a|a.id==id) else{return true;};
            let next_color=if color_changed{color.map(f64::from)}else{current_item.color_linear};
            let next_size=if size_changed{size}else{current_item.size};
            match editor::visual_item(&current,id,next_size,next_color){
                Ok(document)=>self.apply(vec![Command::ReplaceDocument{document}]),
                Err(e)=>self.status=e.to_string(),
            }
        }
        true
    }
    /// Modeling and source-level geometry are retained under the selected
    /// layer's advanced Modifiers section; layer-local Shape Contents remain
    /// separate and use their original command path.
    pub(super) fn visual_item_advanced_controls(&mut self,ui:&mut egui::Ui,id:&str,shared_color:bool){
        let doc=self.session.snapshot().document;
        let Some(item)=doc.assets.iter().find(|a|a.id==id&&matches!(a.kind.as_str(),"solid"|"shape"))else{return;};
        if self.visual_item_model_actions(ui,&doc,item){return;}
        if shared_color {
            egui::CollapsingHeader::new("Shared source color")
                .id_salt((id,"properties-shared-source-color"))
                .default_open(false)
                .show(ui,|ui|{self.visual_item_fields(ui,id,false,true);});
        }
        if item.kind=="shape"{self.shape_contents_controls(ui,id);}
    }
    pub(super) fn visual_item_controls(&mut self, ui: &mut egui::Ui, id: &str) -> bool {
        let doc = self.session.snapshot().document;
        let Some(item) = doc.assets.iter().find(|a| a.id == id && matches!(a.kind.as_str(), "solid" | "shape")) else {
            return false;
        };
        if self.visual_item_model_actions(ui,&doc,item){return true;}
        egui::CollapsingHeader::new(if item.shape.is_some() || item.kind == "shape" {
            "Shape source"
        } else {
            "Solid source"
        })
        .id_salt((id, "visual-source"))
        .default_open(true)
        .show(ui, |ui| {
            ui.label(&item.name);
            self.visual_item_fields(ui,id,true,true);
        });
        if item.kind == "shape" {
            self.shape_contents_controls(ui, id);
        }
        true
    }
    pub(super) fn source_color_item_controls(&mut self, ui: &mut egui::Ui, id: &str) -> bool {
        use aetherflow_headless::source_color::{self, Interpretation};
        let doc = self.session.snapshot().document;
        if let Some(item)=doc.assets.iter().find(|item|item.id==id&&item.kind=="video"&&item.path.is_some()){
            use aetherflow_headless::video_input_color::{self,Mode,SourceMetadata};
            let mut detected=video_input_color::cached_detect_source(item);
            let previous=video_input_color::mode(&doc,id);let mut selected=previous;
            let scope=self.project_item_scope(id);ui.label("Name");ui.label(&item.name);
            properties_layout::section(ui,&scope,properties_layout::Section::Appearance,"Appearance",false,|ui|{
                ui.strong("Interpret Footage · Color");
                if detected.is_none()&&ui.button("Inspect raw metadata").clicked(){detected=video_input_color::detect_source(item).ok();}
                icons::property_row(ui,"Detected raw metadata",|ui|{ui.small(match &detected{Some(SourceMetadata::Absent)=>"Untagged".to_owned(),Some(SourceMetadata::Recognized(profile))=>format!("{profile:?}"),Some(SourceMetadata::Unresolved{..})=>"Unsupported or incomplete tagged profile".to_owned(),None=>"Not inspected or raw metadata unavailable".to_owned()});});
                icons::property_row(ui,"Interpret as",|ui|{egui::ComboBox::from_id_salt((id,"video-source-color-mode")).selected_text(selected.label()).show_ui(ui,|ui|{for mode in Mode::CHOICES{let enabled=mode!=Mode::Embedded||detected.as_ref().is_some_and(|m|matches!(m,SourceMetadata::Recognized(_)));ui.add_enabled_ui(enabled,|ui|{ui.selectable_value(&mut selected,mode,mode.label());});}});});
                ui.small("Explicit SDR raw FFmpeg interpretation. Unsupported codecs or advanced routes may require Legacy decoding until separately qualified. Assumed profiles are frozen at import; use Override to change this source.");
                icons::property_row(ui,"Type",|ui|{ui.label("video");});
                ui.small("Shared Project source · every Timeline instance uses this interpretation.");
                for(axis,label)in[(1,"Height"),(0,"Width")]{icons::property_row(ui,label,|ui|{ui.label(format!("{:.0} px",item.size[axis]));});}
                if let Some(duration)=item.duration{icons::property_row(ui,"Duration",|ui|{ui.label(format!("{duration:.2} s"));});}
            });
            if selected!=previous&&self.flush_fields(){let mut current=self.session.snapshot().document;match video_input_color::set(&mut current,id,selected){Ok(())=>self.replace_project(current),Err(e)=>self.status=e.to_string(),}}
            return true;
        }
        let Some(item) = doc.assets.iter().find(|item| item.id == id && source_color::eligible(item)) else {
            return false;
        };
        let name = item.name.clone();
        let detected = source_color::detect(std::path::Path::new(item.path.as_deref().unwrap()));
        let previous = source_color::interpretation(&doc,id);
        let mut selected = previous;
        let scope=self.project_item_scope(id);
        ui.label("Name");ui.label(name);
        let size=item.size;let duration=item.duration;
        properties_layout::section(ui,&scope,properties_layout::Section::Appearance,"Appearance",false,|ui|{
            ui.strong("Interpret Footage · Color");
            icons::property_row(ui,"Detected profile",|ui| {
                ui.small(match &detected {
                    Ok(profile) => profile.label.clone(),
                    Err(e) => format!("Profile unavailable: {e}"),
                });
            });
            icons::property_row(ui,"Interpret as",|ui| {
                egui::ComboBox::from_id_salt((id,"source-color-mode"))
                    .selected_text(selected.label()).show_ui(ui,|ui|{
                    for mode in Interpretation::ALL {
                        let enabled = mode != Interpretation::Embedded ||
                            detected.as_ref().is_ok_and(|p|p.transform.is_some());
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.selectable_value(&mut selected,mode,mode.label());
                        });
                    }
                });
            });
            ui.small("Shared source · color maps enter linear sRGB");
            ui.small("Normal, height, roughness and other numeric maps bypass color conversion.");
            if selected == Interpretation::Legacy {
                ui.small("Legacy source decoding is unchanged; assign a profile to enable color management for this source.");
            } else if selected == Interpretation::PreserveRgb {
                ui.small("Encoded RGB values are preserved as working values. Alpha is still handled separately.");
            }
            for (axis,label) in [(1,"Height"),(0,"Width")]{icons::property_row(ui,label,|ui|{ui.label(format!("{:.0} px",size[axis]));});}
            if let Some(duration)=duration{icons::property_row(ui,"Duration",|ui|{ui.label(format!("{duration:.2} s"));});}
        });
        if selected != previous && self.flush_fields() {
            let mut current=self.session.snapshot().document;
            match source_color::set(&mut current,id,selected).and_then(|_|current.validate()) {
                Ok(()) => self.replace_project(current),
                Err(e) => self.status = e.to_string(),
            }
        }
        true
    }

    pub(super) fn project_comp_properties(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.ux.inspector_project {
            return false;
        }
        let selected=self.project_selection.clone();
        let scope=self.project_item_scope(&selected);
        let asset=self.session.document().assets.iter().find(|a|a.id==selected).cloned();
        if let Some(item)=asset {
            if item.primitive.is_some(){
                return self.primitive_item_controls_layout(ui,&selected,Some(&scope));
            }
            if matches!(item.kind.as_str(),"solid"|"shape"){
                ui.label("Name");ui.label(&item.name);
                properties_layout::section(ui,&scope,properties_layout::Section::Appearance,"Appearance",false,|ui|{
                    self.visual_item_fields(ui,&selected,true,true);
                });
                if item.kind=="shape"{
                    properties_layout::section(ui,&scope,properties_layout::Section::Modifiers,"Modifiers",true,|ui|
                        self.visual_item_advanced_controls(ui,&selected,false));
                }
                return true;
            }
            if self.source_color_item_controls(ui,&selected){return true;}
            // Other real Project assets must never fall through to a stale
            // selected Timeline layer. Preserve identity and source metadata.
            ui.label("Name");ui.label(&item.name);
            properties_layout::section(ui,&scope,properties_layout::Section::Appearance,"Appearance",false,|ui|{
                if let Some(text)=aetherflow_headless::text::source(self.session.document(),&selected){
                    ui.label("Shared text source");ui.label(&text.content);
                }
                icons::property_row(ui,"Type",|ui|{ui.label(&item.kind);});
                for (axis,label) in [(1,"Height"),(0,"Width")]{icons::property_row(ui,label,|ui|{ui.label(format!("{:.0} px",item.size[axis]));});}
                if let Some(duration)=item.duration{icons::property_row(ui,"Duration",|ui|{ui.label(format!("{duration:.2} s"));});}
                ui.small("This is a Project source. Layer transforms, effects and masks belong to Timeline instances.");
            });
            return true;
        }
        // Project-linked cameras/lights/nulls are real canonical layer IDs,
        // not assets. Only select the exact active-comp layer to reuse its
        // native Properties. Other comps require an explicit reveal.
        let linked=self.session.document().compositions.iter().find_map(|c|c.layers.iter().find(|l|l.id==selected).map(|l|(c.id.clone(),l.name.clone())));
        if let Some((comp,name))=linked{
            if comp==self.session.document().composition().id&&self.flush_fields(){
                self.select_layer(&selected);self.sync_fields();return false;
            }
            ui.label("Name");ui.label(name);
            if ui.button("Reveal layer in Timeline").clicked()&&self.flush_fields(){
                self.activate_comp(&comp);
                if self.session.document().composition().id==comp{self.select_layer(&selected);}
            }
            return true;
        }
        let mut doc = self.session.snapshot().document;
        let Some(index) = doc
            .compositions
            .iter()
            .position(|c| c.id == self.project_selection)
        else {
            ui.label("Select a Project item to edit its source properties.");
            return true;
        };
        let id = doc.compositions[index].id.clone();
        let old_layout=self.ux.prefs.composition_render_settings;
        let changed=composition_properties(ui,&mut doc,&id,self.session.session_id(),&mut self.ux.prefs.composition_render_settings,&mut self.ux.project_settings);
        if self.ux.prefs.composition_render_settings!=old_layout{self.save_preferences();}
        if changed {
            // Preview-pass-only controls do not re-author geometry, sources
            // or workflow topology. Use the native typed command (one
            // validated transaction) instead of rebuilding all sources.
            // Timeline bridges may fingerprint full source compositions;
            // their existing conservative refresh path remains unchanged.
            if let Some(settings)=preview_only_render_settings_patch(self.session.document(),&doc,&id){
                self.apply(vec![Command::CreativeRenderSettings{composition:id,settings}]);
                return true;
            }
            let validation = doc.validate().and_then(|()| {
                let mut check = doc.clone();
                check.active_composition = Some(id);
                editor::timeline_frames(&check).map(|_| ())
            });
            match validation {
                Ok(()) => {
                    let refreshed = if doc
                        .extensions
                        .contains_key(aetherflow_headless::workflows::EXT)
                    {
                        aetherflow_headless::workflows::read(&doc)
                            .and_then(|book| aetherflow_headless::workflows::store(&mut doc, &book))
                    } else {
                        Ok(())
                    };
                    match refreshed {
                        Ok(()) => self.replace_project(doc),
                        Err(error) => self.status = error,
                    }
                }
                Err(e) => self.status = e.to_string(),
            }
        }
        true
    }
}

fn preview_only_render_settings_patch(before:&Document,after:&Document,id:&str)
    ->Option<aetherflow_headless::creative::scene_controls::RenderSettingsPatch>{
    use aetherflow_headless::creative::scene_controls::{self,PassPatch,RenderSettingsPatch};
    if !aetherflow_headless::workflows::timeline_bridges(before).ok()?.bridges.is_empty(){return None;}
    let old=before.compositions.iter().find(|c|c.id==id)?;
    let new=after.compositions.iter().find(|c|c.id==id)?;
    if old.render_engine.preview==new.render_engine.preview{return None;}
    // Only the edited composition's preview pass may differ. Feature
    // enrollment done by the full Properties form is intentionally not
    // copied; the typed native transaction enrolls all actual dependencies.
    if before.required_features.iter().any(|f|!after.required_features.contains(f)){return None;}
    let mut same=after.clone();
    same.compositions.iter_mut().find(|c|c.id==id)?.render_engine.preview=old.render_engine.preview;
    same.required_features=before.required_features.clone();
    if &same!=before{return None;}
    let pass:PassPatch=serde_json::from_value(scene_controls::passes_inspection(&new.render_engine.preview)).ok()?;
    let patch=RenderSettingsPatch{preview:Some(pass),..Default::default()};
    // Native dependency normalization must reproduce the requested value
    // exactly; invalid/ambiguous combinations take the ordinary validator.
    if patch.apply(&old.render_engine).ok()?!=new.render_engine{return None;}
    Some(patch)
}

pub(super) fn composition_properties(ui: &mut egui::Ui, doc: &mut Document, id: &str,session:u64,layout:&mut properties_layout::RenderSettingsView,open_project_settings:&mut bool) -> bool {
    let Some(index) = doc.compositions.iter().position(|c| c.id == id) else {
        return false;
    };
    let scope=properties_layout::composition_scope(session,doc,id);
    let c = &mut doc.compositions[index];
    ui.strong("Composition");
    let mut changed = false;
    ui.push_id(("project_comp_properties", id), |ui| {
        icons::property_row(ui, "Name", |ui| {
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut c.name)
                        .desired_width((ui.available_width() - 8.).max(0.)),
                )
                .changed();
        });
        icons::property_row(ui, "Dimensions", |ui| {
            let width=icons::property_field_width(ui.available_width(),2);
            let w=ui.add_sized([width,icons::PROPERTY_ROW_HEIGHT],icons::Number::new(&mut c.width).prefix("W ").range(1..=4096).suffix(" px"));
            let h=ui.add_sized([width,icons::PROPERTY_ROW_HEIGHT],icons::Number::new(&mut c.height).prefix("H ").range(1..=4096).suffix(" px"));
            changed|=w.changed()||h.changed();
            #[cfg(test)] ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("composition-dimensions",id)),[w.rect,h.rect]));
        });
        icons::property_row(ui, "Frame rate", |ui| {
            egui::ComboBox::from_id_salt(("project_comp_fps", id))
                .width(ui.available_width())
                .selected_text(format!("{:.3}", c.fps.seconds()))
                .show_ui(ui, |ui| {
                    for (n, d) in [
                        (24, 1),
                        (25, 1),
                        (30, 1),
                        (60, 1),
                        (24000, 1001),
                        (30000, 1001),
                        (60000, 1001),
                    ] {
                        let fps = Time::new(n, d).unwrap();
                        changed |= ui
                            .selectable_value(&mut c.fps, fps, format!("{:.3}", fps.seconds()))
                            .changed();
                    }
                });
        });
        let mut seconds = c.duration.seconds();
        let duration = icons::property_row(ui, "Duration", |ui| {
            ui.add(
                icons::Number::new(&mut seconds)
                    .range(0.001..=3600.)
                    .speed(0.1)
                    .suffix(" s"),
            )
        });
        if duration.changed() {
            c.duration = Time::new((seconds * 1000000.).round() as i64, 1000000).unwrap();
            changed = true;
        }
    });
    let mut color=background_for(doc,id);
    let old=color;
    background_field(ui,&mut color);
    if old!=color{set_background(doc,id,color);changed=true;}
    let properties_layout::RenderSettingsView{open,tab}=layout;
    properties_layout::controlled_section(ui,&scope,properties_layout::Section::RenderSettings,"Render Settings",open,|ui|{
        use properties_layout::RenderSettingsTab;
        properties_layout::render_settings_tabs(ui,tab);
        {
            let c=&mut doc.compositions[index];
            match *tab{
                RenderSettingsTab::Engine=>changed|=alpha::render_engine_properties(ui,&mut c.scene_samples,&mut c.render_engine),
                RenderSettingsTab::MotionBlur=>changed|=alpha::motion_settings(ui,&mut c.motion_blur),
                RenderSettingsTab::ColorManagement=>(),
            }
        }
        let c=&doc.compositions[index];
    let custom_render_engine = !c.render_engine.is_default();
    let custom_engine=!c.render_engine.engine.is_default();
    let mapped_secondary=c.render_engine.preview.mapped_secondary||c.render_engine.final_render.mapped_secondary;let directional_diffuse=c.render_engine.preview.directional_diffuse_transport||c.render_engine.final_render.directional_diffuse_transport;let diffuse_gi_denoise=c.render_engine.preview.diffuse_gi_denoise||c.render_engine.final_render.diffuse_gi_denoise;let diffuse_paths=c.render_engine.preview.diffuse_path_samples>0||c.render_engine.final_render.diffuse_path_samples>0;let bounded_dispatch=c.render_engine.preview.bounded_scene_dispatch||c.render_engine.final_render.bounded_scene_dispatch;let wavefront=c.render_engine.preview.wavefront_diffuse_gi||c.render_engine.final_render.wavefront_diffuse_gi;let banded=c.render_engine.preview.wavefront_banded_residency||c.render_engine.final_render.wavefront_banded_residency;let local_shadow=c.render_engine.preview.local_opaque_shadow_acceleration||c.render_engine.final_render.local_opaque_shadow_acceleration;
    if c.scene_samples > 1 {
        editor::feature(doc, "scene-antialias.v1");
        if doc.compositions.iter().any(|c| c.scene_samples >= 16) {
            editor::feature(doc, "scene-quality.v1");
        }
    }
    if custom_render_engine { editor::feature(doc, "render-engine-properties.v1"); }
    if custom_engine{editor::feature(doc,aetherflow_headless::scene_render_settings::ENGINE_FEATURE);}
    if mapped_secondary{editor::feature(doc,aetherflow_headless::scene_render_settings::MAPPED_SECONDARY_FEATURE);}
    if directional_diffuse{editor::feature(doc,aetherflow_headless::scene_render_settings::DIRECTIONAL_DIFFUSE_FEATURE);}
    if diffuse_gi_denoise{editor::feature(doc,aetherflow_headless::scene_render_settings::DIFFUSE_GI_DENOISE_FEATURE);}
    if bounded_dispatch{editor::feature(doc,aetherflow_headless::scene_render_settings::BOUNDED_SCENE_DISPATCH_FEATURE);}
    if wavefront{editor::feature(doc,aetherflow_headless::scene_render_settings::WAVEFRONT_DIFFUSE_GI_FEATURE);}
    if banded{editor::feature(doc,aetherflow_headless::scene_render_settings::WAVEFRONT_BANDED_RESIDENCY_FEATURE);}
    if local_shadow{editor::feature(doc,aetherflow_headless::scene_render_settings::LOCAL_OPAQUE_SHADOW_FEATURE);}
    if diffuse_paths{editor::feature(doc,aetherflow_headless::scene_render_settings::DIFFUSE_PATH_SAMPLES_FEATURE);}
    editor::feature(doc, "motion-blur.v1");
    if *tab==RenderSettingsTab::Engine{changed|=water_caustics_fields(ui,doc,id);}
    if *tab==RenderSettingsTab::ColorManagement{
        use aetherflow_headless::color_finishing::{self,ProofView};
            let working=aetherflow_headless::project_color::working_space(doc).map(|s|s.label()).unwrap_or("Invalid project working space");
            let assumed=aetherflow_headless::assumed_input::get(doc).map(|s|s.label()).unwrap_or("Invalid project assumed input");
            icons::property_row(ui,"Project working space",|ui|{ui.label(working);});
            icons::property_row(ui,"Project assumed input color",|ui|{ui.label(assumed);});
            icons::property_row(ui,"Project processing depth",|ui|{ui.label(format!("{} bpc",aetherflow_headless::precision::depth(doc)));});
            icons::property_row(ui,"Project still format",|ui|{ui.label(aetherflow_headless::export::image_format(doc).label());});
            icons::property_row(ui,"Project default output",|ui|{ui.label(color_finishing::output(doc).label());});
            if ui.button("Project Settings…").clicked(){*open_project_settings=true;}
            ui.small("Project-wide working space, assumed input, precision and output defaults belong to Project Settings.");
            ui.separator();
            ui.strong("Composition preview and tone");
            let old=color_finishing::proof(doc,id);let mut proof=old;
            icons::property_row(ui,"Preview proof",|ui|{
                egui::ComboBox::from_id_salt((id,"display-proof")).selected_text(proof.label())
                    .show_ui(ui,|ui|{for v in ProofView::ALL{ui.selectable_value(&mut proof,v,v.label());}});
            });
            if proof!=old {changed|=color_finishing::set_proof(doc,id,proof).is_ok();}
            ui.small("SDR sRGB presentation canvas, OS-managed monitor profile on macOS. Soft proof is a simulation, not calibrated display HDR/EDR; exports unaffected.");
            let old=doc.compositions.iter().find(|c|c.id==id).unwrap().render_engine.tone_mapping;
            let mut ev=old.exposure_ev();let mut filmic=old.filmic;let mut gamut_compression=old.gamut_compression;
            icons::property_row(ui,"Exposure EV",|ui|{ui.add(icons::Number::new(&mut ev).range(-10. ..=10.).speed(0.05));});
            ui.checkbox(&mut filmic,"Filmic highlight rolloff").on_hover_text("Opt-in neutral highlight shoulder; applies after compositing to SDR viewing/export, not raw EXR or lighting.");
            ui.checkbox(&mut gamut_compression,"Compress out-of-gamut colors").on_hover_text("Opt-in SDR target-gamut fit preserving linear luminance and chromatic direction when representable. In-gamut colors and raw HDR/EXR unchanged.");
            if let Ok(mut tone)=color_finishing::ToneMapping::from_ev(ev,filmic){
                tone.gamut_compression=gamut_compression;
                if tone!=old {
                    doc.compositions.iter_mut().find(|c|c.id==id).unwrap().render_engine.tone_mapping=tone;
                    if !tone.is_default(){editor::feature(doc,"render-engine-properties.v1");editor::feature(doc,color_finishing::TONE_FEATURE);}
                    if tone.gamut_compression{editor::feature(doc,color_finishing::GAMUT_FEATURE);}
                    changed=true;
                }
            }
            ui.small("Exposure, rolloff and gamut compression affect this composition's SDR display, PNG/TIFF and movie exports; scene-linear EXR stays raw.");


    }
    });
    changed
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_management_properties_proof_and_default_output_are_independent_and_undoable() {
        use aetherflow_headless::color_finishing::{self,ProofView,OutputProfile};
        let (tx, _) = mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        let id=studio.session.snapshot().document.composition().id.clone();
        studio.project_selection=id.clone();studio.ux.inspector_project=true;
        studio.ux.prefs.composition_render_settings=properties_layout::RenderSettingsView{open:true,tab:properties_layout::RenderSettingsTab::ColorManagement};
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let frame=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut input=egui::RawInput::default();input.screen_rect=Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,2200.)));input.events=events;
            let mut out=ctx.run_ui(input,|ui|{egui::CentralPanel::default().show(ui,|ui|assert!(s.project_comp_properties(ui)));});
            out.textures_delta.clear();out
        };
        let at=|out:&egui::FullOutput,text:&str|{
            out.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()==text=>Some(t.pos+t.galley.size()*0.5),_=>None}).unwrap_or_else(||panic!("missing control {text}"))
        };
        let click=|s:&mut Studio,pos:egui::Pos2|{
            for pressed in [true,false]{frame(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
            frame(s,vec![])
        };
        frame(&mut studio,vec![]);let out=frame(&mut studio,vec![]);
        let before=studio.session.snapshot().document;
        let out=click(&mut studio,at(&out,"Legacy SDR view"));
        let out=click(&mut studio,at(&out,"Display P3 gamut soft proof"));
        assert_eq!(color_finishing::proof(&studio.session.snapshot().document,&id),ProofView::DisplayP3);
        assert_eq!(color_finishing::output(&studio.session.snapshot().document),OutputProfile::Legacy);
        let changed=studio.session.snapshot().document;
        assert_eq!(color_finishing::proof(&changed,&id),ProofView::DisplayP3);
        assert_eq!(aetherflow_headless::export::image_format(&changed),aetherflow_headless::export::ImageFormat::Png8);
        assert_eq!(color_finishing::output(&changed),OutputProfile::Legacy);
        assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        let rev=studio.session.revision();
        click(&mut studio,at(&out,"Project Settings…"));
        assert!(studio.ux.project_settings,"the composition tab opens the one actual Project Settings owner");
        assert_eq!(studio.session.revision(),rev);assert_eq!(studio.session.snapshot().document,changed);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document,before);
    }
    #[test]
    fn native_color_management_filmic_toggle_is_composition_scoped_and_undoable() {
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        let id=studio.session.snapshot().document.composition().id.clone();
        studio.project_selection=id.clone();studio.ux.inspector_project=true;
        studio.ux.prefs.composition_render_settings=properties_layout::RenderSettingsView{open:true,tab:properties_layout::RenderSettingsTab::ColorManagement};
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let frame=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut input=egui::RawInput::default();input.screen_rect=Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,2200.)));input.events=events;
            let mut out=ctx.run_ui(input,|ui|{egui::CentralPanel::default().show(ui,|ui|assert!(s.project_comp_properties(ui)));});
            out.textures_delta.clear();out
        };
        frame(&mut studio,vec![]);let out=frame(&mut studio,vec![]);
        let pos=out.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()=="Filmic highlight rolloff"=>Some(t.pos+t.galley.size()*0.5),_=>None}).expect("actual Checkbox label");
        let before=studio.session.snapshot().document;
        for pressed in [true,false]{frame(&mut studio,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
        frame(&mut studio,vec![]);
        let after=studio.session.snapshot().document;
        assert!(after.composition().render_engine.tone_mapping.filmic);
        assert_eq!(before.composition().render_engine.preview,after.composition().render_engine.preview);
        assert_eq!(before.composition().render_engine.final_render,after.composition().render_engine.final_render);
        assert_eq!(aetherflow_headless::color_finishing::output(&before),aetherflow_headless::color_finishing::output(&after));
        assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document,before);
        let out=frame(&mut studio,vec![]);
        let pos=out.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()=="Compress out-of-gamut colors"=>Some(t.pos+t.galley.size()*0.5),_=>None}).expect("actual gamut checkbox");
        for pressed in [true,false]{frame(&mut studio,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
        frame(&mut studio,vec![]);
        let fit=studio.session.snapshot().document;
        assert!(fit.composition().render_engine.tone_mapping.gamut_compression);
        assert!(!fit.composition().render_engine.tone_mapping.filmic);
        assert!(fit.required_features.iter().any(|f|f==aetherflow_headless::color_finishing::GAMUT_FEATURE));
        assert_eq!(Document::parse(&fit.serialize().unwrap()).unwrap(),fit);
        studio.session.undo(studio.session.revision()).unwrap();assert_eq!(studio.session.snapshot().document,before);
    }
    #[test]
    fn renderer_properties_render_in_narrow_and_wide_composition_inspector() {
        for width in [260., 500.] {
            let mut doc=editor::blank();
            let id=doc.composition().id.clone();
            let ctx=egui::Context::default();
            let mut layout=properties_layout::RenderSettingsView::default();
            let mut link=false;
            let scope=properties_layout::composition_scope(1,&doc,&id);
            let mut draw=|doc:&mut Document,layout:&mut properties_layout::RenderSettingsView,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,700.))),..Default::default()},|ui|{
                composition_properties(ui,doc,&id,1,layout,&mut link);
            });
            let _=draw(&mut doc,&mut layout,vec![]);
            assert!(!properties_layout::section_geometry(&ctx,&scope,properties_layout::Section::RenderSettings).unwrap().2);
            let pos=properties_layout::section_geometry(&ctx,&scope,properties_layout::Section::RenderSettings).unwrap().1.center();
            for pressed in [true,false]{let _=draw(&mut doc,&mut layout,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
            assert!(layout.open);
            drop(draw);
            // Match the real docked Properties scroll container. The
            // expanded render options deliberately exceed a short viewport;
            // verify the controls are reachable at both widths by scrolling.
            let mut visible=std::collections::BTreeSet::new();
            for offset in [0.,400.,800.,1200.,1600.] {
                let mut out=ctx.run_ui(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,700.))),
                    ..Default::default()
                }, |ui| {
                    egui::ScrollArea::vertical().id_salt("renderer-properties-test")
                        .vertical_scroll_offset(offset).show(ui,|ui|{composition_properties(ui,&mut doc,&id,1,&mut layout,&mut link);});
                });
                out.textures_delta.clear();
                for shape in &out.shapes {if let egui::Shape::Text(t)=&shape.shape {
                    visible.insert(t.galley.text().to_owned());
                }}
            }
            for label in ["Engine / Render","Lighting & Shadows","Environment",
                "Direct surface lights","Direct surface shadows","Environment diffuse light",
                "Environment reflections","PBR scene reflections","Geometry ambient occlusion","Surface transmission (legacy background)","Traced scene refraction (closed dielectric)","Preview","Final"] {
                assert!(visible.contains(label), "missing {label} at width {width}");
            }
            assert!(doc.composition().render_engine.is_default());
        }
    }
    #[test]
    fn native_preview_diffuse_gi_checkbox_typed_transaction_preserves_final_and_undo(){
        use properties_layout::{RenderSettingsTab,RenderSettingsView};
        let root=std::env::temp_dir().join(format!("preview-gi-toggle-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,root.clone());
        let mut doc=editor::blank();let first=doc.composition().id.clone();
        let mut other=doc.composition().clone();other.id="untouched-composition".into();other.name="Untouched".into();
        other.layers.clear();other.layer_order.clear();doc.compositions.push(other);
        editor::feature(&mut doc,"composition-instances.v1");doc.validate().unwrap();
        s.session=Session::new(doc.clone()).unwrap();s.session.saved(&s.session.snapshot());
        s.project_selection=first.clone();s.ux.inspector_project=true;
        s.ux.prefs.composition_render_settings=RenderSettingsView{open:true,tab:RenderSettingsTab::Engine};
        let ctx=egui::Context::default();ctx.all_styles_mut(|st|st.animation_time=0.);
        let frame=|s:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(460.,1800.))),..Default::default()},|ui|assert!(s.project_comp_properties(ui)));out.textures_delta.clear();};
        let click=|s:&mut Studio,pos:egui::Pos2|{for pressed in [true,false]{frame(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}frame(s,vec![]);};
        frame(&mut s,vec![]);frame(&mut s,vec![]);
        let pos=|label:&str,which:&str|ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("render-pass-control",label,which))).unwrap()).center();
        let before=s.session.snapshot();
        click(&mut s,pos("Diffuse GI","Preview"));
        let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1);
        assert!(after.document.composition().render_engine.preview.diffuse_bounce);
        assert_eq!(after.document.composition().render_engine.final_render,before.document.composition().render_engine.final_render);
        assert_eq!(after.document.compositions[1],before.document.compositions[1]);
        assert!(!after.document.required_features.iter().any(|f|f=="motion-blur.v1"),"render-only typed command does not enroll unrelated motion feature");
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
        s.session.redo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,after.document);
        frame(&mut s,vec![]);click(&mut s,pos("Diffuse GI","Preview"));
        assert!(!s.session.document().composition().render_engine.preview.diffuse_bounce);
        let mut final_change=after.document.clone();final_change.composition_mut().render_engine.final_render.diffuse_bounce=true;
        assert!(preview_only_render_settings_patch(&before.document,&final_change,&first).is_none());
        let mut dims=after.document.clone();dims.composition_mut().width+=1;
        assert!(preview_only_render_settings_patch(&before.document,&dims,&first).is_none());
        let mut invalid_bridge=before.document.clone();invalid_bridge.extensions.insert(aetherflow_headless::workflows::TIMELINE_BRIDGES_EXT.into(),serde_json::json!("bad"));
        assert!(preview_only_render_settings_patch(&invalid_bridge,&after.document,&first).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn actual_composition_card_dimensions_tabs_profile_persistence_and_exact_source_undo(){
        use properties_layout::{RenderSettingsTab,RenderSettingsView,Section};
        let var="AETHERFLOW_LOCAL_TEST_PROFILE";
        struct Restore {old:Option<std::ffi::OsString>,home:Option<std::ffi::OsString>}
        impl Drop for Restore {fn drop(&mut self){if let Some(old)=&self.old{std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE",old);}else{std::env::remove_var("AETHERFLOW_LOCAL_TEST_PROFILE");}if let Some(home)=&self.home{std::env::set_var("HOME",home);}else{std::env::remove_var("HOME");}}}
        let _restore=Restore{old:std::env::var_os(var),home:std::env::var_os("HOME")};
        let root=std::env::temp_dir().join(format!("composition-render-card-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();let root=root.canonicalize().unwrap();
        let home=root.join("isolated-home");std::fs::create_dir_all(&home).unwrap();std::env::set_var("HOME",&home);
        let a=root.join("profile-a");let b=root.join("profile-b");
        for dir in [&a,&b]{std::fs::create_dir_all(dir).unwrap();std::fs::write(dir.join(".aetherflow-local-test-profile"),b"AetherFlow local test profile v1\n").unwrap();}
        let make=||{let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);Studio::from_parts(tx,rx,root.clone())};
        std::env::set_var(var,&a);
        assert_eq!(aetherflow_headless::app_profile::local_test_path("preferences.json"),Some(a.join("AetherFlow/preferences.json")));
        let mut s=make();s.load_startup_preferences();assert_eq!(s.ux.prefs.composition_render_settings,RenderSettingsView::default());
        let mut doc=editor::blank();let first=doc.composition().id.clone();let mut other=doc.composition().clone();other.id="unselected-comp".into();other.name="Other".into();other.layers.clear();other.layer_order.clear();doc.compositions.push(other);
        editor::feature(&mut doc,"composition-instances.v1");doc.active_composition=Some(first.clone());doc.validate().unwrap();
        s.session=Session::new(doc.clone()).unwrap();s.session.saved(&s.session.snapshot());
        s.project_selection=first.clone();s.ux.inspector_project=true;
        let ctx=egui::Context::default();ctx.all_styles_mut(|st|st.animation_time=0.);
        let frame=|s:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(400.,1100.))),..Default::default()},|ui|assert!(s.project_comp_properties(ui)));out.textures_delta.clear();out};
        let labels=|out:&egui::FullOutput|out.shapes.iter().filter_map(|sh|if let egui::Shape::Text(t)=&sh.shape{Some((t.galley.text().to_owned(),t.pos+t.galley.size()*0.5))}else{None}).collect::<Vec<_>>();
        let tap=|s:&mut Studio,pos:egui::Pos2|{for pressed in [true,false]{frame(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}frame(s,vec![])};
        frame(&mut s,vec![]);let out=frame(&mut s,vec![]);let l=labels(&out);
        assert!(l.iter().any(|x|x.0=="Dimensions"));assert!(l.iter().any(|x|x.0=="Duration"));
        assert!(!l.iter().any(|x|x.0=="Width"||x.0=="Height"||x.0=="3D antialiasing"||x.0=="Motion Blur"||x.0=="Color Management"));
        let dims:[Rect;2]=ctx.data(|d|d.get_temp(egui::Id::new(("composition-dimensions",&first)))).unwrap();
        assert!((dims[0].center().y-dims[1].center().y).abs()<0.1&&dims[0].right()<dims[1].left());
        let original=s.session.snapshot();
        // Actual W Number edit, source comp only.
        tap(&mut s,dims[0].center());frame(&mut s,vec![egui::Event::Text("777".into())]);
        frame(&mut s,vec![egui::Event::Key{key:egui::Key::Enter,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::NONE}]);
        let changed=s.session.snapshot();
        assert_eq!(changed.document.composition().width,777);
        assert_eq!(changed.document.composition().height,original.document.composition().height);
        assert_eq!(changed.document.compositions[1],original.document.compositions[1]);
        assert_eq!(changed.revision,original.revision+1);s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,original.document);
        let before=s.session.snapshot();
        let scope=properties_layout::composition_scope(s.session.session_id(),s.session.document(),&first);
        frame(&mut s,vec![]);let header=properties_layout::section_geometry(&ctx,&scope,Section::RenderSettings).unwrap().1;
        let out=tap(&mut s,header.center());assert!(s.ux.prefs.composition_render_settings.open);
        let l=labels(&out);assert!(l.iter().any(|x|x.0=="3D antialiasing"));assert!(!l.iter().any(|x|x.0=="Render Engine Properties"||x.0=="Shutter Angle"||x.0=="Preview proof"));
        assert!(s.session.current(&before),"opening card must not dirty project or create history");
        let tab=l.iter().find(|x|x.0=="Motion Blur").unwrap().1;
        let out=tap(&mut s,tab);assert_eq!(s.ux.prefs.composition_render_settings.tab,RenderSettingsTab::MotionBlur);
        let l=labels(&out);assert!(l.iter().any(|x|x.0=="Shutter Angle"));assert!(!l.iter().any(|x|x.0=="3D antialiasing"||x.0=="Preview proof"));
        assert!(s.session.current(&before));
        let checkbox=l.iter().filter(|x|x.0=="Motion Blur").max_by(|a,b|a.1.y.total_cmp(&b.1.y)).unwrap().1;
        tap(&mut s,checkbox);
        let edited=s.session.snapshot();assert!(edited.document.composition().motion_blur.enabled);
        assert_eq!(edited.document.compositions[1],before.document.compositions[1]);assert_eq!(edited.revision,before.revision+1);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
        s.project_selection="unselected-comp".into();let out=frame(&mut s,vec![]);let l=labels(&out);
        assert_eq!(s.ux.prefs.composition_render_settings.tab,RenderSettingsTab::MotionBlur);assert!(l.iter().any(|x|x.0=="Shutter Angle"));
        let out=tap(&mut s,l.iter().find(|x|x.0=="Color Management").unwrap().1);
        assert_eq!(s.ux.prefs.composition_render_settings.tab,RenderSettingsTab::ColorManagement);
        let l=labels(&out);assert!(l.iter().any(|x|x.0=="Preview proof"));assert!(!l.iter().any(|x|x.0=="Shutter Angle"||x.0=="3D antialiasing"));
        let mut reopened_open=make();reopened_open.load_startup_preferences();
        assert_eq!(reopened_open.ux.prefs.composition_render_settings,RenderSettingsView{open:true,tab:RenderSettingsTab::ColorManagement});
        let scope=properties_layout::composition_scope(s.session.session_id(),s.session.document(),"unselected-comp");
        let h=properties_layout::section_geometry(&ctx,&scope,Section::RenderSettings).unwrap().1;
        tap(&mut s,h.center());assert!(!s.ux.prefs.composition_render_settings.open);
        let project=s.session.snapshot().document;
        assert_eq!(project,before.document,"card and tabs must not enter authored project");
        let prefs:ux::Preferences=serde_json::from_slice(&std::fs::read(a.join("AetherFlow/preferences.json")).unwrap()).unwrap();
        assert_eq!(prefs.composition_render_settings,RenderSettingsView{open:false,tab:RenderSettingsTab::ColorManagement});
        let mut reopened=make();reopened.load_startup_preferences();assert_eq!(reopened.ux.prefs.composition_render_settings,prefs.composition_render_settings);
        reopened.session=Session::new(project.clone()).unwrap();reopened.session.saved(&reopened.session.snapshot());assert!(!reopened.session.dirty());
        std::env::set_var(var,&b);assert_eq!(aetherflow_headless::app_profile::local_test_path("preferences.json"),Some(b.join("AetherFlow/preferences.json")));let mut clean=make();clean.load_startup_preferences();assert_eq!(clean.ux.prefs.composition_render_settings,RenderSettingsView::default());
        clean.session=Session::new(project.clone()).unwrap();clean.session.saved(&clean.session.snapshot());
        assert!(!clean.session.dirty());assert_eq!(clean.session.snapshot().document,reopened.session.snapshot().document);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn display_mode_roundtrip_preserves_frame_arithmetic() {
        let mut d = editor::blank();
        let count = editor::timeline_frames(&d).unwrap();
        assert_eq!(frame_label(&d, 25), "25");
        d.extensions
            .insert(DISPLAY.into(), serde_json::json!({"timecode":true}));
        d.composition_mut().fps = Time::new(30000, 1001).unwrap();
        assert_eq!(frame_label(&d, 1800), "00:01:00:00");
        d.composition_mut().fps = Time::new(24, 1).unwrap();
        assert_eq!(frame_label(&d, 25), "00:00:01:01");
        let round: Document = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert!(timecode(&round));
        assert_eq!(editor::timeline_frames(&round).unwrap(), count);
    }
}
#[cfg(test)]
mod source_tests {
    use super::*;
    #[test]
    fn source_color_properties_select_assigned_profile_and_undo() {
        use aetherflow_headless::source_color::{self, Interpretation};
        let root = std::env::temp_dir().join(format!("afs-color-ui-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("plate.png");
        image::RgbaImage::from_pixel(2,2,image::Rgba([204,102,51,128])).save(&path).unwrap();
        let item = aetherflow_headless::media::import(&path,&root.join("Media"),"color-source".into()).unwrap();
        let id=item.id.clone();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, root.clone());
        let mut doc=s.session.snapshot().document;
        doc.assets.push(item);
        editor::feature(&mut doc,"project-items.v1");
        editor::feature(&mut doc,"media-sources.v1");
        s.apply(vec![Command::ReplaceDocument {document:doc}]);
        s.project_selection=id.clone();s.ux.inspector_project=true;
        let before=s.session.snapshot().document;
        let ctx=egui::Context::default();
        ctx.all_styles_mut(|style|style.animation_time=0.0);
        let frame=|s:&mut Studio,events:Vec<egui::Event>| {
            let mut input=egui::RawInput::default();
            input.screen_rect=Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,600.)));
            input.events=events;
            let mut output=ctx.run_ui(input,|ui| {
                egui::CentralPanel::default().show(ui,|ui|assert!(s.project_comp_properties(ui)));
            });
            output.textures_delta.clear();output
        };
        let text=|output:&egui::FullOutput,expected:&str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text()==expected=>Some(t.pos+t.galley.size()*0.5),
                _=>None,
            }).unwrap_or_else(||panic!("missing source color control: {expected}"))
        };
        let click=|s:&mut Studio,position:egui::Pos2| {
            for pressed in [true,false] {
                frame(s,vec![egui::Event::PointerMoved(position),egui::Event::PointerButton {
                    pos:position,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE
                }]);
            }
            frame(s,vec![])
        };
        frame(&mut s,vec![]);
        let output=frame(&mut s,vec![]);
        let _=text(&output,"Interpret Footage · Color");
        let _=text(&output,"Detected profile");
        let output=click(&mut s,text(&output,"Legacy (unchanged)"));
        click(&mut s,text(&output,"Display P3"));
        let changed=s.session.snapshot().document;
        assert_eq!(source_color::interpretation(&changed,&id),Interpretation::DisplayP3);
        assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,before);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore="requires explicit authorized SDR video fixture"]
    fn video_source_color_properties_select_override_and_undo() {
        use aetherflow_headless::{video_input_color::{self,Mode,SdrProfile},assumed_input::{self,AssumedInputSpace}};
        let root = std::env::temp_dir().join(format!("afs-color-ui-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let path_source=std::env::var_os("AFS_REVIEW_SDR_VIDEO").expect("Provide the authorized local qualification fixture explicitly");
        let path=std::path::Path::new(&path_source);
        let (tx, _) = mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,root.clone());
        let initial=assumed_input::set(&s.session.snapshot().document,AssumedInputSpace::Rec709).unwrap();
        let prepared=aetherflow_headless::media::PreparedImport::prepare_with_input_color(path,&root.join("Media"),true).unwrap();
        let(doc,id,_)=prepared.install(&initial).unwrap();prepared.commit();assert_eq!(video_input_color::mode(&doc,&id),Mode::Assumed(SdrProfile::Rec709));
        s.apply(vec![Command::ReplaceDocument{document:doc}]);
        s.project_selection=id.clone();s.ux.inspector_project=true;
        let before=s.session.snapshot().document;
        let ctx=egui::Context::default();
        ctx.all_styles_mut(|style|style.animation_time=0.0);
        let frame=|s:&mut Studio,events:Vec<egui::Event>| {
            let mut input=egui::RawInput::default();
            input.screen_rect=Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,600.)));
            input.events=events;
            let mut output=ctx.run_ui(input,|ui| {
                egui::CentralPanel::default().show(ui,|ui|assert!(s.project_comp_properties(ui)));
            });
            output.textures_delta.clear();output
        };
        let text=|output:&egui::FullOutput,expected:&str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text()==expected=>Some(t.pos+t.galley.size()*0.5),
                _=>None,
            }).unwrap_or_else(||panic!("missing source color control: {expected}"))
        };
        let click=|s:&mut Studio,position:egui::Pos2| {
            for pressed in [true,false] {
                frame(s,vec![egui::Event::PointerMoved(position),egui::Event::PointerButton {
                    pos:position,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE
                }]);
            }
            frame(s,vec![])
        };
        frame(&mut s,vec![]);
        let output=frame(&mut s,vec![]);
        let _=text(&output,"Interpret Footage · Color");
        let _=text(&output,"Detected raw metadata");
        let output=click(&mut s,text(&output,"Assumed Rec.709 at import"));
        click(&mut s,text(&output,"Override sRGB"));
        let changed=s.session.snapshot().document;
        assert_eq!(video_input_color::mode(&changed,&id),Mode::Explicit(SdrProfile::Srgb));
        assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,before);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn selected_primitive_root_exposes_properties_without_layer_selection() {
        for kind in ["cube", "sphere", "cylinder", "plane"] {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
            let (mut doc, layer) =
                aetherflow_headless::primitives::add(&s.session.snapshot().document, kind).unwrap();
            let id = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.id == layer)
                .unwrap()
                .source
                .clone()
                .unwrap();
            doc.composition_mut().layers.clear();
            doc.composition_mut().layer_order.clear();
            aetherflow_headless::lighting::prune(&mut doc);
            s.apply(vec![Command::ReplaceDocument { document: doc }]);
            s.project_selection = id;
            s.ux.inspector_project = true;
            let ctx = egui::Context::default();
            let mut out = ctx.run_ui(Default::default(), |ui| {
                assert!(s.project_comp_properties(ui));
            });
            out.textures_delta.clear();
            for expected in [
                "3D source",
                "Source scale X",
                "Source scale Y",
                "Source scale Z",
                "Source color",
            ] {
                assert!(
                    out.shapes.iter().any(
                        |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==expected)
                    ),
                    "missing {expected} for {kind}"
                );
            }
        }
    }
    #[test]
    fn selected_root_item_exposes_properties_without_an_instance() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = s.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let id = doc
            .assets
            .iter()
            .find(|a| a.kind == "solid")
            .unwrap()
            .id
            .clone();
        doc.composition_mut().layers.clear();
        doc.composition_mut().layer_order.clear();
        s.apply(vec![Command::ReplaceDocument { document: doc }]);
        s.project_selection = id;
        s.ux.inspector_project = true;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            assert!(s.project_comp_properties(ui))
        });
        out.textures_delta.clear();
        for expected in ["Width", "Height", "Color · linear RGB"] {
            assert!(
                out.shapes.iter().any(
                    |shape| matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text()==expected)
                ),
                "missing {expected}"
            );
        }
    }
}

#[cfg(test)]
mod native_water_caustics_pointer{
 use super::*;
 #[test]
 fn actual_composition_water_caustics_selection_enable_and_undo(){
  use aetherflow_headless::caustic_scope as cs;
  use properties_layout::{RenderSettingsTab,RenderSettingsView};
  let path=std::path::PathBuf::from(std::env::var_os("AF_WATER_CAUSTIC_AUTHORING_FIXTURE").expect("actual authored native Water Surface fixture"));
  let doc=Document::parse(&std::fs::read(path).unwrap()).unwrap();
  let(doc,additional)=aetherflow_headless::primitives::add(&doc,"cube").unwrap();let cid=doc.composition().id.clone();
  let old=cs::authored(&doc,&cid);assert!(old.enabled&&old.floor!=additional);
  let root=std::env::temp_dir().join(format!("native-water-caustics-ui-{}",uuid::Uuid::new_v4()));
  std::fs::create_dir_all(&root).unwrap();let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
  let mut s=Studio::from_parts(tx,rx,root.clone());s.session=Session::new(doc.clone()).unwrap();s.session.saved(&s.session.snapshot());
  s.project_selection=cid.clone();s.ux.inspector_project=true;s.ux.prefs.composition_render_settings=RenderSettingsView{open:true,tab:RenderSettingsTab::Engine};
  let ctx=egui::Context::default();ctx.all_styles_mut(|st|st.animation_time=0.);
  let frame=|s:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(500.,3000.))),..Default::default()},|ui|assert!(s.project_comp_properties(ui)));out.textures_delta.clear();};
  let click=|s:&mut Studio,pos:egui::Pos2|{for pressed in [true,false]{frame(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}frame(s,vec![]);};
  frame(&mut s,vec![]);frame(&mut s,vec![]);
  let before=s.session.snapshot();
  let pos=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("native-caustics-selector","Floor (+Z cap)")))).unwrap().center();
  click(&mut s,pos);frame(&mut s,vec![]);
  let pos=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("native-caustics-choice","Floor (+Z cap)",additional.clone())))).unwrap().center();
  click(&mut s,pos);let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1);let mut expected=old.clone();expected.floor=additional;assert_eq!(cs::authored(&after.document,&cid),expected);
  s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
  frame(&mut s,vec![]);let rev=s.session.revision();
  let pos=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("native-water-caustics-enable"))).unwrap().center();click(&mut s,pos);
  let mut off=old.clone();off.enabled=false;assert_eq!(cs::authored(s.session.document(),&cid),off);assert_eq!(s.session.revision(),rev+1);
  s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
  let _=std::fs::remove_dir_all(root);
 }
}
