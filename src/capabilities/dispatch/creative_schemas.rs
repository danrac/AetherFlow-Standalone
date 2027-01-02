use serde_json::{json, Value};
fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}

/// Structural preflight for the exact native operation wire. Only the explicit
/// procedural rectangle recipes are normalized to the canonical Shape operation;
/// unrelated fields, custom geometry, permissions and native validation remain strict.
pub(super) fn preflight_edit_arguments(arguments:&Value)->crate::Result<Value>{
    let mut prepared=arguments.clone();
    let obj=prepared.as_object_mut().ok_or_else(||crate::error("INVALID_ARGUMENTS","arguments","Expected an object with compositionId and operation"))?;
    if !obj.contains_key("operation"){
        return Err(crate::error("INVALID_ARGUMENTS","operation","Expected singular operation object; operationSchema/operationSchemas are discovery metadata"));
    }
    let op=obj.get_mut("operation").unwrap();
    preflight_operation(op,"operation",false)?;
    Ok(prepared)
}
fn invalid_at(path:&str,msg:&str)->crate::Error {crate::error("INVALID_ARGUMENTS",path,msg)}
fn preflight_operation(op:&mut Value,path:&str,in_batch:bool)->crate::Result<()>{
    let m=op.as_object_mut().ok_or_else(||invalid_at(path,"Expected native operation object"))?;
    let kind=m.get("kind").and_then(Value::as_str).ok_or_else(||invalid_at(&format!("{path}.kind"),"Native operation kind required"))?.to_owned();
    if kind=="batch"{
        if in_batch{return Err(invalid_at(path,"Nested native batches are unsupported"))}
        let rows=m.get_mut("operations").and_then(Value::as_array_mut).ok_or_else(||invalid_at(&format!("{path}.operations"),"Native batch requires an operation array"))?;
        if rows.is_empty()||rows.len()>32{return Err(invalid_at(&format!("{path}.operations"),"Native batch requires 1..32 operations"))}
        for (i,row) in rows.iter_mut().enumerate(){preflight_operation(row,&format!("{path}.operations[{i}]"),true)?;}
        return Ok(())
    }
    if matches!(kind.as_str(),"rectangle"|"shape"){
        // Match the geometry schema before invoking the typed document owner.
        // Canonical command/document validation is still the final authority.
        let allowed=if kind=="rectangle"{&["kind","id","name","size","position","color"][..]}else{&["kind","id","name","size","position","color","shape"][..]};
        for key in m.keys(){if !allowed.contains(&key.as_str()){return Err(invalid_at(&format!("{path}.{key}"),"Field is not in this native geometry operation schema"))}}
        for field in ["id","name"]{
            if !m.get(field).is_some_and(Value::is_string){return Err(invalid_at(&format!("{path}.{field}"),"Required string"))}
        }
        for field in ["size","position"]{
            if !m.get(field).and_then(Value::as_array).is_some_and(|a|a.len()==2&&a.iter().all(|v|v.as_f64().is_some_and(f64::is_finite))){
                return Err(invalid_at(&format!("{path}.{field}"),"Required two finite numbers in composition pixels"))
            }
        }
        if !m.get("color").and_then(Value::as_array).is_some_and(|a|a.len()==4&&a.iter().all(|v|v.as_f64().is_some_and(|n|n.is_finite()&&(0.0..=1.0).contains(&n)))){
            return Err(invalid_at(&format!("{path}.color"),"Required four linear RGBA numbers in 0..1; byte RGBA is only for text/style fields"))
        }
        if kind=="rectangle"{
            m.insert("kind".into(),json!("shape"));
        }else if let Some(custom)=m.get_mut("shape").filter(|v|!v.is_null()){
            let geometry=custom.as_object().ok_or_else(||invalid_at(&format!("{path}.shape"),"Expected a geometry object or null"))?;
            let k=geometry.get("kind").and_then(Value::as_str).ok_or_else(||invalid_at(&format!("{path}.shape.kind"),"Geometry kind required"))?;
            if geometry.keys().any(|k|k!="kind"&&k!="points"){return Err(invalid_at(&format!("{path}.shape"),"Only kind and points are geometry fields"))}
            if k=="rectangle"&&!geometry.contains_key("points"){
                // Explicit procedural shorthand. The canonical document has
                // no custom outline and uses the existing rectangle renderer.
                *custom=Value::Null;
            }else{
                let points=geometry.get("points").and_then(Value::as_array).ok_or_else(||invalid_at(&format!("{path}.shape.points"),"Custom geometry requires points; omit shape or use rectangle for a procedural rectangle"))?;
                let count=points.len();
                let valid=match k{"rectangle"|"ellipse"=>count==2,"polygon"=>(3..=256).contains(&count),"bezier"=>(6..=768).contains(&count)&&count.is_multiple_of(3),_=>return Err(invalid_at(&format!("{path}.shape.kind"),"Expected rectangle, ellipse, polygon or bezier"))};
                if !valid{return Err(invalid_at(&format!("{path}.shape.points"),"Custom rectangle/ellipse requires exactly two bounds points; polygon 3..256; bezier 6..768 in triples"))}
                for (i,p) in points.iter().enumerate(){
                    if !p.as_array().is_some_and(|a|a.len()==2&&a.iter().all(|v|v.as_f64().is_some_and(|n|n.is_finite()&&n.abs()<=1e6))){
                        return Err(invalid_at(&format!("{path}.shape.points[{i}]"),"Expected two finite source-local coordinates within native bounds"))
                    }
                }
            }
        }
    }
    if kind=="lightSettings" && m.get("settings").and_then(Value::as_object).is_some_and(|settings|settings.values().any(Value::is_null)){
        return Err(invalid_at(&format!("{path}.settings"),"Omit unchanged light fields; null is not a setting"));
    }
    // Existing typed wire decoder is the general schema authority for every
    // native operation, not only geometry. Add the stable per-operation path
    // to its diagnostic before any native command is built.
    serde_json::from_value::<crate::creative::Operation>(op.clone()).map_err(|e|invalid_at(path,&e.to_string()))?;
    Ok(())
}

pub(super) fn entries(prepared: &Value) -> Vec<Value> {
    let id = json!({"type":"string","minLength":1,"maxLength":128});
    let text = json!({"type":"string","maxLength":16384});
    let number = json!({"type":"number"});
    let world3 = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":-1000000,"maximum":1000000}});
    let scale3 = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0.000001,"maximum":1000}});
    let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":number});
    let color = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"number","minimum":0,"maximum":1}});
    let rgba = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer","minimum":0,"maximum":255}});
    let mut time = object(
        json!({"num":{"type":"integer"},"den":{"type":"integer","minimum":1}}),
        &["num", "den"],
    );
    time["description"] = json!("Rational elapsed seconds: num divided by den. Keyframe times, layer timing and durations use seconds; frame indices belong to preview APIs.");
    // A procedural rectangle is independent of custom outline geometry.
    // Explicit custom bounds use two source-local points; polygon/cubic
    // geometry keeps the renderer's strict point-count contracts.
    let shape = json!({"oneOf":[
        object(json!({"kind":{"const":"rectangle"}}),&["kind"]),
        object(json!({"kind":{"enum":["rectangle","ellipse"]},"points":{"type":"array","minItems":2,"maxItems":2,"items":pair}}),&["kind","points"]),
        object(json!({"kind":{"const":"polygon"},"points":{"type":"array","minItems":3,"maxItems":256,"items":pair}}),&["kind","points"]),
        object(json!({"kind":{"const":"bezier"},"points":{"type":"array","minItems":6,"maxItems":768,"items":pair,"description":"Multiple of three; source-local anchor/incoming/outgoing triples"}}),&["kind","points"])
    ],"description":"Omit, null, or {kind:rectangle} for a basic full-size procedural rectangle; custom geometry requires explicit source-local points. Rectangle/ellipse custom bounds use exactly two points."});
    let key = object(
        json!({"time":time,"value":{"description":"Raw native property value, not an object wrapping the property name. Opacity is a number from 0 to 1; rotation is a number of degrees; position, anchor and scale are two-number arrays. The enclosing track.property selects the meaning."},"tangents":{"type":["object","null"],"properties":{"incoming":pair,"outgoing":pair,"incoming_mode":{"enum":["linear","bezier"]},"outgoing_mode":{"enum":["linear","bezier","hold"]}},"required":["incoming","outgoing"],"additionalProperties":false}}),
        &["time", "value"],
    );
    let track = object(
        json!({"property":id,"interpolation":{"enum":["linear","smooth","hold","weighted"]},"keys":{"type":"array","minItems":1,"maxItems":16384,"items":key}}),
        &["property", "interpolation", "keys"],
    );
    let style = object(
        json!({"content":text,"fontId":id,"size":{"type":"number","minimum":1,"maximum":512},"tracking":{"type":"number","minimum":-512,"maximum":512},"leading":{"type":["number","null"],"minimum":1,"maximum":1080,"description":"Baseline-to-baseline leading in source pixels; null means automatic 120% font size."},"color":rgba,"alignment":{"enum":["start","middle","end"]},"weight":{"type":"integer","minimum":100,"maximum":900},"fontStyle":{"enum":["normal","italic","oblique"]},"strokeWidth":{"type":"number","minimum":0,"maximum":64},"stroke":rgba}),
        &["content", "fontId", "size"],
    );
    let ids = json!({"type":"array","minItems":1,"maxItems":64,"items":id});
    let mut operations = vec![];
    for (kind, props, required) in [
        (
            "instance",
            json!({"source":id,"id":id,"name":text,"position":pair}),
            vec!["source", "id", "name", "position"],
        ),
        (
            "rectangle",
            json!({"id":id,"name":text,"size":pair,"position":pair,"color":color}),
            vec!["id","name","size","position","color"],
        ),
        (
            "shape",
            json!({"id":id,"name":text,"size":pair,"position":pair,"color":color,"shape":{"oneOf":[{"type":"null"},shape]}}),
            vec!["id", "name", "size", "position", "color"],
        ),
        (
            "text",
            json!({"id":id,"name":text,"position":pair,"style":style}),
            vec!["id", "name", "position", "style"],
        ),
        (
            "textStyle",
            json!({"layer":id,"style":style}),
            vec!["layer", "style"],
        ),
        (
            "textContent",
            json!({"layer":id,"content":text}),
            vec!["layer", "content"],
        ),
        ("textBaselines",json!({"layer":id,"offsets":{"type":"object","maxProperties":256,"additionalProperties":{"type":"number","minimum":-512,"maximum":512},"description":"Sparse canonical decimal string keys for zero-based Unicode character starts, e.g. {\"2\":12} raises the third glyph by 12 source pixels. Empty clears. Independently shaped single grapheme only, preserve original text crop."}}),vec!["layer","offsets"]),
        ("guideLayer",json!({"layer":id,"enabled":{"type":"boolean"}}),vec!["layer","enabled"]),
        ("solo",json!({"layer":id,"enabled":{"type":"boolean"}}),vec!["layer","enabled"]),
        ("scaleLink",json!({"layer":id,"linked":{"type":"boolean"}}),vec!["layer","linked"]),
        (
            "property",
            json!({"layer":id,"property":{"type":"string","description":"Native animated property or name/color/size/visible/edgeFeather (static; native 2D shape, 0–500 composition pixels)"},"value":{"description":"Raw native value: position, anchor, scale and size are [x,y] arrays; rotation is degrees; opacity is a number0..1; visible is boolean; name is string; color accepts exact sRGB hex strings #RRGGBB or #RRGGBBAA (preferred for supplied swatches; Rust converts to linear) or existing native linear RGBA0..1 arrays. Copy supplied hex values exactly; do not approximate sRGB bytes as linear channels. Other names use layer.inspect propertyNames and native validation."}}),
            vec!["layer", "property", "value"],
        ),
        (
            "track",
            json!({"layer":id,"track":track}),
            vec!["layer", "track"],
        ),
        (
            "removeTrack",
            json!({"layer":id,"property":id}),
            vec!["layer", "property"],
        ),
        ("remove", json!({"layer":id}), vec!["layer"]),
        (
            "duplicate",
            json!({"layer":id,"id":id,"name":text}),
            vec!["layer", "id", "name"],
        ),
        ("order", json!({"layers":{"type":"array","minItems":1,"maxItems":crate::document::MAX_LAYERS,"uniqueItems":true,"items":id}}), vec!["layers"]),
        (
            "parent",
            json!({"layer":id,"parent":{"type":["string","null"]},"time":time}),
            vec!["layer", "parent", "time"],
        ),
        ("nullLayer",json!({"id":id,"assetId":id,"name":text,"spatial":{"type":"boolean"}}),vec!["id","assetId","name","spatial"]),
        ("rigging",json!({"layer":id,"constraints":{"type":"array","maxItems":9,"items":{"oneOf":[{"type":"object","additionalProperties":false,"required":["kind","source","sourceChannel","targetChannel","multiplier","offset"],"properties":{"kind":{"const":"driven"},"source":id,"sourceChannel":{"enum":["positionX","positionY","positionZ","rotationX","rotationY","rotationZ","scaleX","scaleY","scaleZ"]},"targetChannel":{"enum":["positionX","positionY","positionZ","rotationX","rotationY","rotationZ","scaleX","scaleY","scaleZ"]},"multiplier":{"type":"number","minimum":-1000000,"maximum":1000000},"offset":{"type":"number","minimum":-1000000,"maximum":1000000},"limits":{"oneOf":[{"type":"null"},{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}]}}},{"type":"object","additionalProperties":false,"required":["kind","target","axis"],"properties":{"kind":{"const":"lookAt"},"target":id,"axis":{"enum":["positiveZ","negativeZ"]},"rotationOffset":world3}}]}}}),vec!["layer","constraints"]),
        ("anchor3d",json!({"layer":id,"anchor":world3,"time":time}),vec!["layer","anchor","time"]),
        ("twoBoneIk",json!({"layer":id,"constraint":object(json!({"middle":id,"target":id,"pole":id,"upperLength":{"type":"number","minimum":0.01,"maximum":100000},"lowerLength":{"type":"number","minimum":0.01,"maximum":100000},"minBend":{"type":"number","minimum":0,"maximum":179.9},"maxBend":{"type":"number","minimum":0,"maximum":179.9},"enabled":{"type":"boolean"}}),&["middle","target","pole","upperLength","lowerLength","minBend","maxBend","enabled"])}),vec!["layer","constraint"]),
        ("removeTwoBoneIk",json!({"layer":id}),vec!["layer"]),
        ("cubeUvPlacement",json!({"layer":id,"placements":{"type":"array","maxItems":6,"items":object(json!({"face":{"enum":["front","back","left","right","top","bottom"]},"scale":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-64,"maximum":64}},"offset":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-1024,"maximum":1024}},"rotationDegrees":{"type":"number","minimum":-3600,"maximum":3600}}),&["face","scale","offset","rotationDegrees"])}}),vec!["layer","placements"]),
        (
            "transform3d",
            json!({"layer":id,"position":world3,"rotation":world3,"scale":scale3}),
            vec!["layer","position","rotation","scale"],
        ),
        (
            "profileSolid",
            json!({"solid":{"oneOf":[
                object(json!({"shape":id,"guide":id,"form":object(json!({"kind":{"const":"sweep"},"segments":{"type":"integer","minimum":4,"maximum":128},"scale":{"type":"number","minimum":0.001,"maximum":10}}),&["kind","segments","scale"])}),&["shape","guide","form"]),
                object(json!({"shape":id,"form":object(json!({"kind":{"const":"revolve"},"segments":{"type":"integer","minimum":3,"maximum":256},"axis":{"enum":["x","y"]},"offset":{"type":"number","minimum":0.1,"maximum":10000},"degrees":{"type":"number","minimum":1,"maximum":360}}),&["kind","segments","axis","offset","degrees"])}),&["shape","form"]),
                object(json!({"shape":id,"metricUvs":{"type":"boolean","description":"Continuous metric top + edge chart, static 4–8 straight convex corners"},"fineRelief":{"type":"boolean","description":"Full 28,672 true relief triangles, static four corners only; motion 448"},"form":object(json!({"kind":{"const":"bevel"},"depth":{"type":"number","minimum":0.1,"maximum":1000},"width":{"type":"number","minimum":0.01,"exclusiveMaximum":500}}),&["kind","depth","width"])}),&["shape","form"]),
                object(json!({"shape":id,"metricUvs":{"type":"boolean","description":"Continuous curved arc-length edge chart"},"fineRelief":{"type":"boolean","description":"Adaptive dense front cap Height; curvature-safe shoulder"},"edgeRelief":{"type":"boolean"},"linearLevels":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":2}},"form":object(json!({"kind":{"const":"roundedBevel"},"depth":{"type":"number","minimum":0.1,"maximum":1000},"width":{"type":"number","minimum":0.01,"exclusiveMaximum":500},"cornerRadius":{"type":"number","minimum":0.02,"maximum":1000},"segments":{"type":"integer","minimum":2,"maximum":6},"cornerSegments":{"type":"integer","minimum":2,"maximum":4}}),&["kind","depth","width","cornerRadius","segments","cornerSegments"])}),&["shape","form"])
            ]}}),
            vec!["solid"],
        ),
        (
            "extrudeShape",
            json!({"shape":id,"depth":{"type":"number","minimum":0.1,"maximum":1000}}),
            vec!["shape","depth"],
        ),
        (
            "modelCube",
            json!({"source":id,"steps":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"object","additionalProperties":false,"required":["id","op"],"properties":{"id":id,"op":{"type":"object","required":["kind"],"properties":{"kind":{"enum":["inset","extrude","smooth"]},"amount":{"type":"number"},"faces":{"type":"array","items":{"enum":["top","bottom","left","right","front","back"]}},"levels":{"type":"integer","minimum":1,"maximum":6},"smoothing":{"type":"number","minimum":0,"maximum":1},"crease":{"type":"number","minimum":0,"maximum":1}}}}}}}),
            vec!["source","steps"],
        ),
        (
            "primitive",
            json!({"primitive":{"enum":["cube","sphere","cylinder","plane"]}}),
            vec!["primitive"],
        ),
        (
            "camera",
            json!({"view":{"type":"object","description":"Native camera orbit pose. Required target:[world X,Y,Z], yaw and pitch in degrees, distance in world units (2–100000). Yaw ±360, pitch ±89. Optional focal (1–100000), roll degrees. Camera uses positive Z toward viewer; Y increases down. Rust validates bounds."}}),
            vec!["view"],
        ),
        (
            "light",
            json!({"lightKind":{"enum":["directional","point","spot","area","ambient"]}}),
            vec!["lightKind"],
        ),
        (
            "lightLinkGroup",
            json!({"settings":{"type":"object","additionalProperties":false,
                "required":["name","lights","receivers"],"properties":{
                    "name":{"type":"string","minLength":1,"maxLength":128},
                    "lights":{"type":"array","items":id,"uniqueItems":true,"maxItems":8,"description":"Existing native scene light layer IDs, including Ambient. Empty means no native scene lights."},
                    "receivers":{"type":"array","items":id,"uniqueItems":true,"minItems":1,"maxItems":256,"description":"Existing actual native 3D receiver layer IDs; each may belong to only one group."}
                }}}),vec!["settings"],
        ),
        (
            "lightSettings",
            json!({"layer":id,"settings":{"type":"object","additionalProperties":false,"minProperties":1,
                "description":"Patch only supplied fields on an existing native light. Existing kind, transform and tracks are preserved. Inspect lightSettings.editableFields before editing; native validation rejects inapplicable fields. Global Preview/Final pass and other layers remain unchanged.",
                "properties":{
                    "intensity":{"type":"number","minimum":0,"maximum":100,"description":"All kinds; multiplier."},
                    "color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1},"description":"All kinds; linear RGB."},
                    "distance":{"type":"number","minimum":1,"maximum":100000,"description":"Point/Spot falloff in world pixels only."},
                    "shadows":{"type":"boolean","description":"Directional/Point/Spot/Area native opaque geometric shadows. Ambient cannot cast shadows; actual rendering also requires composition Direct Lights and Direct Shadows enabled."},
                    "bias":{"type":"number","minimum":0.0001,"maximum":10,"description":"Directional/Point/Spot/Area world-unit self-intersection bias."},
                    "softness":{"type":"number","minimum":0,"maximum":10000,"description":"Point/Spot world-pixel radius; Directional angular radius 0–15 degrees. Area uses actual emitter size; Ambient has no shadow spread."},
                    "shadowSamples":{"enum":[1,4,8,16],"description":"Directional/Point/Spot shadow sampling. Area uses native transport sampling; Ambient has none."},
                    "coneAngle":{"type":"number","minimum":1,"maximum":179,"description":"Spot full cone degrees only."},
                    "coneFeather":{"type":"number","minimum":0,"maximum":100,"description":"Spot percent only."},
                    "barnDoorEnabled":{"type":"boolean","description":"Spot only; toggles four independent angular shutters without modifying authored values or tracks."},
                    "barnDoorLeft":{"type":"number","minimum":0,"maximum":100,"description":"Spot local -X angular cut: 0 open, 100 on beam axis."},
                    "barnDoorRight":{"type":"number","minimum":0,"maximum":100,"description":"Spot local +X angular cut: 0 open, 100 on beam axis."},
                    "barnDoorTop":{"type":"number","minimum":0,"maximum":100,"description":"Spot local -Y angular cut: 0 open, 100 on beam axis."},
                    "barnDoorBottom":{"type":"number","minimum":0,"maximum":100,"description":"Spot local +Y angular cut: 0 open, 100 on beam axis."},
                    "barnDoorFeather":{"type":"number","minimum":0,"maximum":15,"description":"Spot only; each blade's inward angular feather in degrees, independent of cone and shadow softness."},
                    "areaShape":{"enum":["rectangle","square","disk"],"description":"Physical emitter shape; square/disk share Width (size/diameter); independent rectangle Height keys must be removed first."},
                    "areaWidth":{"type":"number","minimum":1,"maximum":10000,"description":"Area physical emitter width in world pixels only."},
                    "areaHeight":{"type":"number","minimum":1,"maximum":10000,"description":"Area physical emitter height in world pixels only."}
                }}}),
            vec!["layer","settings"],
        ),
        ("cameraDofMethod",json!({"layer":id,"method":{"enum":["physicalAperture","hardwareDepthBlur"],"description":"Physical Aperture is native sampled optics (Advanced 3D only). Hardware Depth Blur is explicit approximate fully lit opaque 3D visibility-depth filtering with a bounded 24-pixel CoC and 25-pixel overscan; Advanced or Fast Raster, Preview and Final. Unsupported optical or alpha scopes refuse explicitly; no silent method switch."}}),vec!["layer","method"]),
        (
            "renderSettings",
            json!({"settings":crate::creative::scene_controls::render_patch_schema()}),
            vec!["settings"],
        ),
        (
            "mappedTextMaterial",
            json!({"material":crate::creative::scene_controls::mapped_text_schema()}),
            vec!["material"],
        ),
        (
            "surfaceSettings",
            json!({"layer":id,"settings":crate::creative::scene_controls::surface_patch_schema()}),
            vec!["layer","settings"],
        ),
        (
            "curve3d",
            json!({"settings":crate::creative::curve3d::schema()}),
            vec!["settings"],
        ),
        (
            "editCurve3d",
            json!({"settings":crate::creative::curve3d::schema()}),
            vec!["settings"],
        ),
        (
            "assignExistingMaterial",
            json!({"materialId":id,"layers":{"type":"array","minItems":1,"maxItems":64,"uniqueItems":true,"items":id}}),
            vec!["materialId","layers"],
        ),
        (
            "materialInstanceVariation",
            json!({"layer":id,"value":{"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,"required":["master"],"properties":{"master":id,"projectionScale":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-64,"maximum":64}},"parameters":{"type":"object","maxProperties":8,"additionalProperties":{"type":"object","minProperties":1,"additionalProperties":{"type":"number"},"description":"Only actual bound static stock noise node seed/scale/gain/edge wear parameters, checked against native manifest."}}}}]}}),
            vec!["layer","value"],
        ),
        (
            "graphMaterial",
            json!({"settings":crate::creative::graph_material::schema()}),
            vec!["settings"],
        ),
        (
            "proceduralHeight",
            json!({"layer":id,"settings":crate::creative::procedural_height::schema()}),
            vec!["layer","settings"],
        ),
        (
            "material",
            json!({"layer":id,"surface":{"type":"object","description":"Native material, not a graph. Required enabled:boolean, color:[linear R,G,B], roughness, specular and emission numbers. Optional model conventional, metallicRoughness, or holdout (opaque native geometry, no channels), metallic 0–1, ior 1–3, emission_color:[R,G,B], smooth:boolean. Omit unsupported secondary maps and optical features. Preserve any existing material via layer.inspect before changing."},"light":{"type":"object","description":"Composition-wide lighting (this is not an individual light layer). Required ambient, intensity, color:[linear R,G,B], direction:[world X,Y,Z] from surface to light. Preserve the existing composition lighting when editing a material; use actual light and property operations for individual native lights."}}),
            vec!["layer", "surface", "light"],
        ),
        (
            "textExtrusion",
            json!({"layer":id,"value":{"oneOf":[{"type":"null"},object(json!({"version":{"const":1},"depth":{"type":"number","minimum":0.1,"maximum":1000},"side_color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}},"bevel":{"oneOf":[{"type":"null"},object(json!({"width":{"type":"number","minimum":0.01,"maximum":100},"depth":{"type":"number","minimum":0.01,"maximum":500},"segments":{"type":"integer","minimum":1,"maximum":16},"smooth":{"type":"boolean","description":"Optional analytic smooth bevel profile shading, default false."},"adaptive":{"type":"boolean","description":"Optional locally limited inward bevel on valid glyph contours, default false. Preserves outer silhouette and counter topology; newly enabled adaptive bevel defaults to regularized width transitions."},"adaptiveTransition":{"enum":["regularized","legacy"],"description":"Native adaptive width transition. Omit on newly enabled adaptive bevel for regularized default; existing legacy saved omission remains unchanged. Explicit legacy opt-out."},"controls":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0,"maximum":1}}}}),&["width","depth","segments","controls"])]},"materials":{"type":"array","minItems":4,"maxItems":4,"items":{"type":["string","null"]}}}),&["version","depth","side_color"])]}}),
            vec!["layer", "value"],
        ),
        (
            "masks",
            json!({"layer":id,"masks":{"type":"array","maxItems":64,"items":{"type":"object"}}}),
            vec!["layer", "masks"],
        ),
        ("adjustmentLayer",json!({"id":id,"name":text}),vec!["id","name"]),
        ("layerEffect",json!({"layer":id,"effectId":id,"effectKind":id,"enabled":{"type":"boolean"},"amount":number,"params":{"type":"object","maxProperties":64,"additionalProperties":{"type":"number"}}}),vec!["layer","effectId"]),
        (
            "effects",
            json!({"layer":id,"effects":{"type":"array","maxItems":64,"items":{"type":"object"}}}),
            vec!["layer", "effects"],
        ),
        (
            "align",
            json!({"layers":ids,"axis":{"enum":["x","y"]},"coordinate":number}),
            vec!["layers", "axis", "coordinate"],
        ),
        (
            "stagger",
            json!({"layers":ids,"property":id,"from":{},"to":{},"start":time,"duration":time,"step":time,"interpolation":{"enum":["linear","smooth","hold","weighted"]}}),
            vec![
                "layers",
                "property",
                "from",
                "to",
                "start",
                "duration",
                "step",
                "interpolation",
            ],
        ),
    ] {
        let mut p = props;
        p["kind"] = json!({"const":kind});
        let mut req = vec!["kind"];
        req.extend(required);
        let mut operation = object(p, &req);
        let description=match kind {
            "instance" => "Create a layer in the target composition referencing an existing authorized asset/composition ID. Creating a precomposition alone does not place it: instance its comp ID into the intended parent and inspect the actual parent layer/source graph.",
            "rectangle" => "Create a procedural full-size editable native 2D rectangle. This is NOT a native 3D mesh. For native solid geometry use primitive or a live modeling recipe; use a 2D shape only as a deliberate modeling profile when appropriate. Supply size, position and linear RGBA fill; no custom points or shape field. Use shape for explicit custom geometry.",
            "shape" => "Create an editable rectangle or custom vector shape. Position and size use composition pixels; color is linear RGBA 0..1. Omit shape, null, or {kind:rectangle} means procedural rectangle. Custom rectangle/ellipse bounds require exactly two source-local points, polygon >=3, cubic triples >=6.",
            "text" => "Create native editable typography with a new layer ID and a fontId returned by fonts.inspect. Use textStyle or textContent to revise an existing text layer. Source wording is style.content; text color uses sRGB8 RGBA 0..255.",
            "textContent" => "Modify source wording on an existing native editable text layer; use its stable layer ID.",
            "textStyle" => "Modify typography on an existing native editable text layer; use its stable layer ID and an inspected native font ID.",
            "order" => "Set layer stacking order using every existing layer ID exactly once, bottom-to-top. This changes overlap without creating replacement layers.",
            "property" => "Assign a property on an existing layer. Position/anchor are pixel pairs, scale is a ratio pair, rotation is degrees, opacity is a 0..1 scalar. Inspect layer.inspect for native property names.",
            "track" => "Create or replace editable native keyframes in rational seconds. Core 2D properties: position/anchor use pixel pairs, scale uses ratio pairs, rotation uses degrees, opacity uses a 0..1 ratio. Inspect layer.inspect.propertyNames for further native properties.",
            _ => "",
        };
        if !description.is_empty() {
            operation["description"] = json!(description);
        }
        if kind == "instance" {
            operation["properties"]["source"]["description"] =
                json!("Existing authorized stable asset/composition ID from project.inspect");
        }
        operations.push(operation);
    }
    let timing = object(
        json!({"start":time,"inPoint":time,"outPoint":time}),
        &["start", "inPoint", "outPoint"],
    );
    let stroke = object(
        json!({"enabled":{"type":"boolean"},"width":{"type":"number","minimum":0},"colorLinear":{"oneOf":[{"type":"null"},color]},"cap":{"enum":["butt","round","square"]},"join":{"enum":["miter","round","bevel"]},"miterLimit":{"type":"number","minimum":1,"maximum":4}}),
        &["enabled", "width", "cap", "join", "miterLimit"],
    );
    let path_style = object(
        json!({"version":{"const":1},"fillEnabled":{"type":"boolean"},"stroke":stroke,"trimStart":number,"trimEnd":number,"trimOffset":number,"taperStartLength":number,"taperEndLength":number,"startTipWidth":number,"endTipWidth":number}),
        &[
            "version",
            "fillEnabled",
            "stroke",
            "trimStart",
            "trimEnd",
            "trimOffset",
            "taperStartLength",
            "taperEndLength",
            "startTipWidth",
            "endTipWidth",
        ],
    );
    let modifier = object(
        json!({"version":{"const":1},"id":id,"kind":{"enum":["array","transform","drift","wiggle"]},"enabled":{"type":"boolean"},"per_instance":{"type":"boolean"},"copies":{"type":"integer","minimum":1},"seed":{"type":"integer","minimum":0},"shuffle":{"type":"boolean"},"values":{"type":"object","additionalProperties":{"type":"number"}},"tracks":{"type":"array","items":track}}),
        &[
            "version",
            "id",
            "kind",
            "enabled",
            "per_instance",
            "copies",
            "seed",
            "shuffle",
            "values",
            "tracks",
        ],
    );
    operations.push(object(
        json!({"kind":{"const":"audioMicrofade"},"layer":id,
            "fadeInMs":{"type":"integer","minimum":0,"maximum":25},
            "fadeOutMs":{"type":"integer","minimum":0,"maximum":25}}),
        &["kind", "layer", "fadeInMs", "fadeOutMs"],
    ));
    for (kind, value) in [
        ("timing", json!({"oneOf":[{"type":"null"},timing]})),
        (
            "blend",
            json!({"type":"string","enum":crate::document::BLEND_MODES}),
        ),
        ("trackMatte", json!({"oneOf":[{"type":"null"},object(json!({"layer":id,"mode":{"enum":crate::document::MATTE_MODES}}),&["layer","mode"])]})),
        ("pathStyle", json!({"oneOf":[{"type":"null"},path_style]})),
        (
            "modifiers",
            json!({"type":"array","maxItems":8,"items":modifier}),
        ),
    ] {
        operations.push(object(
            json!({"kind":{"const":kind},"layer":id,"value":value}),
            &["kind", "layer", "value"],
        ));
    }
    operations.push(object(json!({"kind":{"const":"distribute"},"layers":{"type":"array","minItems":2,"maxItems":64,"uniqueItems":true,"items":id},"axis":{"enum":["x","y"]},"start":number,"end":number}),&["kind","layers","axis","start","end"]));
    let geometry = object(
        json!({"version":{"const":1},"closed":{"type":"boolean"},"points":{"type":"array","minItems":6,"maxItems":768,"items":pair,"description":"Local pixel-edge coordinates in anchor/incoming/outgoing triples. One cubic contour, with native topology validation."}}),
        &["version", "closed", "points"],
    );
    operations.push(object(json!({"kind":{"const":"path"},"id":id,"assetId":id,"name":text,"geometry":geometry,"size":pair,"position":pair,"color":color,"sourceKind":{"enum":["solid","shape"],"description":"Default solid (legacy editable path). Use shape for a dedicated editable Shape asset usable as a native modeling profile. Fresh distinct id and assetId."},"style":{"oneOf":[{"type":"null"},path_style]}}),&["kind","id","assetId","name","geometry","size","position","color"]));
    operations.push(object(
        json!({"kind":{"const":"editPath"},"layer":id,"assetId":id,"geometry":geometry}),
        &["kind", "layer", "assetId", "geometry"],
    ));
    let mut reassign = object(
        json!({"kind":{"const":"reassign"},"layer":id,"source":id}),
        &["kind", "layer", "source"],
    );
    reassign["description"]=json!("Compatible 2D source IDs only. Preserves transforms, timing, effects and masks; source size/shape/path style follows the new source.");
    operations.push(reassign);
    let model_steps=operations.iter().find(|op|op["properties"]["kind"]["const"]=="modelCube").unwrap()["properties"]["steps"].clone();
    let profile_solid=operations.iter().find(|op|op["properties"]["kind"]["const"]=="profileSolid").unwrap()["properties"]["solid"].clone();
    let deform_step=object(json!({"id":id,"kind":{"enum":["twist","bend"]},
        "position":world3,"rotation":world3,"lower":{"type":"number","minimum":-100000,"maximum":100000},
        "upper":{"type":"number","minimum":-100000,"maximum":100000},"angle":{"type":"number","minimum":-360,"maximum":360},
        "anchor":{"enum":["lower","upper"]},"subdivisions":{"type":"integer","minimum":0,"maximum":4},
        "inputScale":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0.01,"maximum":100},"description":"Optional explicit upstream mesh-axis scale before this modifier; default [1,1,1]."}}),
        &["id","kind","position","rotation","lower","upper","angle","anchor","subdivisions"]);
    let focus=json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-1,"maximum":1},"description":"Normalized local XY, Y up."});
    let recess=object(json!({"focus":focus,"radius":{"type":"number","minimum":0.1,"maximum":1.5}}),&["focus","radius"]);
    let knot=object(json!({"point":focus,"width":{"type":"number","minimum":2,"maximum":100},"depth":{"type":"number","minimum":0.1,"maximum":100}}),&["point","width","depth"]);
    let groove_path=object(json!({"knots":{"type":"array","minItems":2,"maxItems":12,"items":knot}}),&["knots"]);
    let stone_steps=json!({"type":"array","minItems":1,"maxItems":8,"items":{"oneOf":[
      object(json!({"kind":{"const":"directionalFacet"},"id":id,"paths":{"type":"array","minItems":1,"maxItems":4,"items":groove_path},"section":{"type":"array","minItems":3,"maxItems":9,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-1,"maximum":1}},"description":"Ordered signed cross-section [offset,height fraction], from [-1,0] to [1,0], offsets separated by .08; positive offset is left of directed local XY path, positive height is outward +Z."},"taper":{"type":"number","minimum":0.05,"maximum":1},"bypass":{"type":"boolean"}}),&["kind","id","paths","section","taper"]),
      object(json!({"kind":{"const":"fissureGroove"},"id":id,"paths":{"type":"array","minItems":1,"maxItems":4,"items":groove_path},"seed":{"type":"integer","minimum":0,"maximum":65534},"irregularity":{"type":"number","minimum":0,"maximum":1},"profile":{"type":"number","minimum":0.5,"maximum":2.5},"planarCap":{"type":"boolean","description":"True uses bounded interior cap incision on surviving planar front; false preserves legacy radial fissure."},"bypass":{"type":"boolean"}}),&["kind","id","paths","seed","irregularity","profile"]),
      object(json!({"kind":{"const":"fractureChip"},"id":id,"seed":{"type":"integer","minimum":0,"maximum":65534},"count":{"type":"integer","minimum":1,"maximum":6},"depth":{"type":"number","minimum":0.1,"maximum":200},"scale":{"type":"number","minimum":0.2,"maximum":4},"irregularity":{"type":"number","minimum":0,"maximum":1},"frontOnly":{"type":"boolean"},"focus":focus,"bypass":{"type":"boolean"}}),&["kind","id","seed","count","depth","scale","irregularity","frontOnly"]),
      object(json!({"kind":{"const":"edgeBevel"},"id":id,"width":{"type":"number","minimum":0.1,"maximum":100},"segments":{"type":"integer","minimum":1,"maximum":12,"default":1,"description":"Actual native built-in bevel resolution; omit for one-segment legacy bevel."},"bypass":{"type":"boolean"}}),&["kind","id","width"]),
      object(json!({"kind":{"const":"surfaceDeform"},"id":id,"seed":{"type":"integer","minimum":0,"maximum":65534},"depth":{"type":"number","minimum":0,"maximum":100},"scale":{"type":"number","minimum":0.25,"maximum":12},"irregularity":{"type":"number","minimum":0,"maximum":1},"subdivisions":{"type":"integer","minimum":1,"maximum":3},"recess":recess,"bypass":{"type":"boolean"}}),&["kind","id","seed","depth","scale","irregularity","subdivisions"])
    ]}});
    let stone_source=json!({"oneOf":[object(json!({"kind":{"const":"cube"},"source":id}),&["kind","source"]),object(json!({"kind":{"const":"profile"},"shape":id,"depth":{"type":"number","minimum":0.1,"maximum":1000}}),&["kind","shape","depth"])]});
    let object_geometry=json!({"oneOf":[
        object(json!({"kind":{"const":"primitive"},"primitive":{"enum":["cube","plane"]}}),&["kind","primitive"]),
        object(json!({"kind":{"const":"primitive"},"primitive":{"enum":["sphere","cylinder"]},"segments":{"type":"integer","minimum":8,"maximum":64,"description":"Actual mesh subdivisions, default 32. Use 64 for higher silhouette detail."}}),&["kind","primitive"]),
        object(json!({"kind":{"const":"modelCube"},"source":{"type":"string","minLength":1,"maxLength":128,"description":"Existing authorized native cube asset ID (sourceId or earlier object.assetId), never a layer ID."},"steps":model_steps}),&["kind","source","steps"]),
        object(json!({"kind":{"const":"extrudeShape"},"shape":{"type":"string","minLength":1,"maxLength":128,"description":"Actual authorized closed Shape source asset ID, not layer ID."},"depth":{"type":"number","minimum":0.1,"maximum":1000}}),&["kind","shape","depth"]),
        object(json!({"kind":{"const":"profileSolid"},"solid":profile_solid}),&["kind","solid"]),
        object(json!({"kind":{"const":"stoneModifiers"},"source":stone_source,"steps":stone_steps.clone()}),&["kind","source","steps"]),
        object(json!({"kind":{"const":"deform"},"source":{"type":"string","description":"Authorized native cube, sphere or cylinder asset ID, not layer ID."},"steps":{"type":"array","minItems":1,"maxItems":8,"items":deform_step.clone()}}),&["kind","source","steps"])
    ]});
    let object_surface=object(json!({"color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1},"description":"Linear RGB; three components, not a hex string."},"roughness":{"type":"number","minimum":0,"maximum":1},"metallic":{"type":"number","minimum":0,"maximum":1},"smooth":{"type":["boolean","null"]}}),&["color","roughness","metallic"]);
    let mut relative_scale=scale3.clone();
    relative_scale["description"]=json!("Relative local-axis scale ratios, mutually exclusive with dimensions.");
    let exact_dimensions=json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1000000},"description":"Positive local-axis X,Y,Z lengths in actual native scene pixels BEFORE rotation; only an open Plane requires exactly zero Z and positive X/Y. Prefer this for measured dimensions. Native geometry normalization is handled by the host. Mutually exclusive with scale."});
    let mut native_object=object(json!({"id":id,"assetId":id,"name":text,"geometry":object_geometry,"position":world3,"rotation":world3,"scale":relative_scale,"dimensions":exact_dimensions,"surface":object_surface,"visible":{"type":"boolean","description":"Defaults true; set false for an intentional construction source layer, without deleting its geometry asset."}}),&["id","assetId","name","geometry","position","rotation","surface"]);
    native_object["description"]=json!("Choose exactly one sizing field. Prefer dimensions (actual scene-pixel lengths before rotation) when a user gives world measurements; use scale only for relative ratios.");
    native_object["oneOf"]=json!([{"required":["scale"]},{"required":["dimensions"]}]);
    operations.push(object(json!({"kind":{"const":"object3d"},"object":native_object}),&["kind","object"]));
    operations.push(crate::creative::workflow::operation_schema());
    operations.push(object(json!({"kind":{"const":"attachStoneGraph"},"layer":id,"assetId":id}),&["kind","layer","assetId"]));
    operations.push(object(json!({"kind":{"const":"editRoundedEdgeRelief"},"layer":id,"assetId":id,"enabled":{"type":"boolean"},"linearLevels":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":2}}}),&["kind","layer","assetId","enabled"]));
    let mut stone_steps=stone_steps;
    let shoulder_row=object(json!({"point":focus,"section":{"type":"array","minItems":3,"maxItems":9,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-100,"maximum":100}},"description":"Ordered [lateral px, signed +Z px] pairs, zero outer and end rows"}}),&["point","section"]);
    stone_steps["items"]["oneOf"].as_array_mut().unwrap().push(object(json!({"kind":{"const":"fractureShoulder"},"id":id,"rows":{"type":"array","minItems":3,"maxItems":12,"items":shoulder_row},"smoothSeams":{"type":"array","maxItems":7,"uniqueItems":true,"items":{"type":"integer","minimum":1,"maximum":7}},"bypass":{"type":"boolean"}}),&["kind","id","rows"]));
    operations.push(object(json!({"kind":{"const":"editStoneModifiers"},"layer":id,"assetId":id,"steps":stone_steps}),&["kind","layer","assetId","steps"]));
    operations.push(object(json!({"kind":{"const":"editDeformation"},"layer":id,"assetId":id,"steps":{"type":"array","minItems":1,"maxItems":8,"items":deform_step}}),&["kind","layer","assetId","steps"]));
    let items = json!({"oneOf":operations});
    operations.push(object(json!({"kind":{"const":"batch"},"operations":{"type":"array","minItems":1,"maxItems":32,"items":items}}),&["kind","operations"]));
    for operation in &mut operations {
        let description=match operation["properties"]["kind"]["const"].as_str().unwrap() {
            "instance"=>"Add a layer referencing an existing asset/precomp; creating a precomp does not instance it in the parent.",
            "rectangle"=>"Create a procedural editable native 2D rectangle from size, position and fill; NOT a native 3D mesh. Use object3d for native solids.",
            "shape"=>"Create a procedural rectangle (omit shape or null) or explicit custom geometry with validated source-local points.",
            "text"=>"Create editable source text using a host-discovered font ID; text color is RGBA8. Measure resulting ink bounds.",
            "textStyle"=>"Replace an existing text source style while preserving layer transforms and animation. Requires source content, discovered fontId and size.",
            "textContent"=>"Change existing native text wording while preserving its other style properties.",
            "textBaselines"=>"Set native independent per-character vertical baseline offsets by zero-based Unicode scalar index and positive-up source pixels; preserve original wording, font, Source Text tracks and other layers. Empty clears. Current source-frame-preserving scope rejects offsets outside the original text bounds." ,
            "guideLayer"=>"Use the actual native Guide Layer switch on an eligible independent same-composition 2D still/solid. Guide remains in the editor view but is excluded from Final and clean previews. Same native dependency refusal as Studio; no source conversion.",
            "solo"=>"Set the native Solo flag on an existing ordinary artwork layer, without changing visibility, animation, or other layers.",
            "scaleLink"=>"Set native transform scale linking for existing artwork; no values, keyframes or camera/light edits.",
            "property"=>"Set a layer base property. Existing animation tracks override authored base values; inspect tracks before changing an animated property.",
            "track"=>"Create or replace one native editable property keyframe track using rational seconds and raw native values.",
            "removeTrack"=>"Remove one named animation track while retaining the layer's other tracks.",
            "remove"=>"Remove an existing layer within the authorized composition scope.",
            "duplicate"=>"Duplicate a native layer with a new stable ID and name, retaining its editable properties.",
            "order"=>"Set the complete bottom-to-top draw stack. Later layer IDs draw over earlier IDs. Include every existing layer ID exactly once.",
            "parent"=>"Configure native parenting at composition time preserving current world pose. 3D child may inherit a 3D Null (XYZ affine) or 2D Null (actual XY plane affine, unit Z). Ordinary 2D parenting unchanged; 2D child to 3D parent, cycles and unsupported spaces refuse.",
            "nullLayer"=>"Create a true non-rendering native Null with distinct fresh layer/asset IDs and name. spatial:true creates 3D Null with native XYZ transform; false creates ordinary 2D Null. Use parent to bind existing layers.",
            "rigging"=>"Replace a layer’s native 3D rig constraints atomically (empty clears). Typed same-composition local position/rotation/scale drivers map source * multiplier + offset with optional limits; one Look At aims positive/negative Z at another native 3D layer’s evaluated world pivot. Use negative Z for camera. Base transforms and keys remain editable and unchanged. Cycles, cross-composition and conflicting rotation owners refuse.",
            "twoBoneIk"=>"Create or replace one native two-segment rigid 3D Null IK constraint. layer is the independent upper Null; middle must be parented to it; independent target and pole Nulls in same composition. Four distinct owners, zero anchors, unit scales. Lengths in scene units, bend limits 0–179.9 degrees (0 straight), enabled false restores authored FK. Rigid child geometry follows native parents. No skeletal skinning. Inspect layer.inspect twoBoneIK for retained authored constraint.",
            "removeTwoBoneIk"=>"Remove the exact upper Null's native IK constraint and return to authored FK without changing transforms or keys.",
            "anchor3d"=>"Move static XYZ anchor independently, compensating position to preserve evaluated current pose of ordinary spatial mesh or plain 3D Null. Position key values shift together; timing/tangents and rotation/scale tracks remain. Motion-node overrides, mesh children and modifiers refuse.",
            "cubeUvPlacement"=>"Non-destructive per-face native Cube UV charts. Replace the complete six-face sparse placement list; empty resets all. Each selected face scales around UV center, rotates and offsets; negative scale flips one side. All connected base/normal/roughness/metallic/occlusion/emission maps follow exactly the same chart. Whole-object global mapping remains unchanged. Raw Cube UV-only; other mesh topology, triplanar, geometric displacement and shader Bump refuse.",
            "transform3d"=>"Set one existing native 3D layer's base XYZ position (world pixels), rotation (degrees), and scale (ratios), atomically as one journal command. Does not change anchor, tracks or parent; tracks still override base values.",
            "curve3d"=>"Create an editable native 3D Curve Null with fresh stable layer/asset IDs, fixed closedness and ordered knot IDs. Poses in rational seconds start at 0; each pose supplies matching knots with XYZ anchors and relative incoming/outgoing handle vectors in local scene pixels. Native linear/hold scalar tracks. Sweep guide uses assetId (not layer ID); earlier fresh guide may be referenced in the same batch.",
            "editCurve3d"=>"Replace authored poses on a single-use native Curve3D with matching layer/source IDs, unchanged name, closedness and ordered knot IDs. All live Sweep consumers must be confined to the same authorized composition and their profile sources readable; unknown graph/other shared dependencies are refused. Inspect curve3d first. Editable native guide, not a baked mesh.",
            "profileSolid"=>"Reference a static closed Shape asset. Sweep uses a Curve3D asset ID in local space. Revolve uses a positive radial offset beyond the profile and caps partial turns. Bevel requires a strictly convex profile and width below half depth. RoundedBevel adds genuine quarter-round shoulders and rounded outline corners; static straight 4–8 convex corners, compatible radii, 2–6 shoulder segments and 2–4 corner segments. Rounded closed Height keeps strict curvature bounds on shoulders; fineRelief optionally enables a dense flat front cap with deeper thickness-bounded Height, tapered to the shoulder. Opt-in metricUvs unfolds the top and edge bands continuously; fineRelief increases actual displacement density for a static four-corner hard profile or activates adaptive dense cap relief for certified rounded profiles.",
            "extrudeShape"=>"Extrude an existing closed Shape asset by depth in pixels. Use its actual sourceId from layer.inspect, not the layer ID. No holes, open paths or partial trims. Retain editable source asset and hide unused source layer.",
            "workflowEdit"=>"Create or edit a scoped native modeling Workflow with stable node IDs and exact typed sockets, using 1–32 atomic actions. Select workflowEdit in creative.operations for native node catalog/defaults. CreateOutput produces a live native 3D layer in the authorized composition; inspect includeWorkflowContext for actual ownership and graph. No direct JSON graph import. Graph-owned primitives, approved native sources, modeled geometry, exact enabled stock Voronoi/Turbulence/Gradient/Levels, Texture Maps, Composite/Matte and socket-driven PBR Material/Set Material are admitted. Bind Object Layer to approved existing simple 2D layers or native MoGraph controllers; createMoGraph on a new Object Layer with approved original source creates exactly one native controller. Native Instances → MoGraph Layer Output → Layer Stack/Viewer; live 3D Geometry input uses its original cube source. Native 3D Instance source also accepts authorized Object Layer Geometry or Geometry Collection. configureCollection exposes 4–8 sockets; configureInstanceCollections exposes typed Geometry and Material Collections and sequential or seeded random selection. Connect valid collection to create one real native controller, then inspect its distribution ID and configureInstances in a subsequent edit. Native scope/certification remains enforced. No duplicated composition or secondary published preview. setMuted matches native graph manual bypass/unavailable behavior. Shader resolution 16–1024; mapped materials are whole-object only. Add a native composition node and bindComposition to an already approved 2D live texture composition (all transitive sources readable); its Layer output is the rendered Image, not baked media. Use matching scalar roles or Texture Maps Normal. Creation of source compositions remains separately permission-gated. Select Profile Regions uses explicit profileRegionRange 0–2 (Front, Back, Sides); Cube Select Faces still uses faceRange 0–5. Selected-region materials remain certified scalar opaque native only. Inspect actual Instance distribution and Field IDs on the bound controller; configureInstances switches the same native Array/Matrix/Surface with bounded counts and scoped mesh target; configureFieldStack combines 1–8 existing native leaf fields only.",
            "attachStoneGraph"=>"Fork one selected native Stone Modifiers layer into a fresh source with an actual attached editable Modeling graph. Preserves original source, all other instances, layer material and transform. Both recipe and original base must be granted. Future editStoneModifiers forks retain actual graph linkage.",
            "editRoundedEdgeRelief"=>"Fork a Fine Rounded source for sharper cap Height; fresh ID and source grants required. linearLevels is [Preview,Final],0–2; motion lowest. Shoulder bounded; material and transforms unchanged.",
            "editStoneModifiers"=>"Fork the selected native Stone Modifiers source with a fresh assetId and native convex Shape or closed static local XY Curve3D Profile (bounded curved-outline certification). Order fractureChip and edgeBevel before terminal surfaceDeform, fissureGroove, directionalFacet or up to 3 disjoint fractureShoulder steps (signed cross-section rows; smoothSeams blends internal bands). Fissure uses 1–4 editable paths (32 total knots), each normalized XY point and variable px width/depth, seed and profile, real welded front geometry. Explicit planarCap:true selects interior Z-only incision on a surviving planar front cap, fixed perimeter and bounded 3:1 slope; omission preserves original radial geometry. A groove/ledge is nonconvex terminal geometry; Edge Bevel must precede it. Fringe fractureChip can precede Edge Bevel. Existing source and all other instances stay intact. Both recipe and original base source must be granted. No arbitrary Boolean or shader Height on the new mesh.",
            "editDeformation"=>"Edit the Twist/Bend stack of an existing approved 3D layer with native primitive base by forking a fresh source assetId. The original source and other instances remain intact. Existing asset and base both need host read permission; node-authored profile recipes require editing in Node Editor.",
            "modelCube"=>"Derive a live mesh from an existing native cube asset; source is the actual sourceId from layer.inspect, not layerId. New output remains a separate live recipe; keep input asset and hide unused source layer. Unique step IDs. Inset or extrude require named faces and amount (inset fraction 0.001–0.9 or outward depth 0.1–1000). Optional final smooth requires levels, smoothing and crease.",
            "object3d"=>"Create a complete native 3D object atomically with fresh layer id and assetId, actual primitive/live geometry, XYZ position (scene px; Y down), XYZ rotation (degrees), local dimensions or relative scale (native source size 320), and metallic-roughness surface. Earlier assetId may feed modelCube in a batch; grants and native validation apply. Hide construction sources with visible=false. Ordered Twist/Bend uses independent local Y locator position/rotation, lower/upper px limits, anchor, bounded subdivision, and optional inputScale. No composition lighting change.",
            "primitive"=>"Create a true editable native 3D mesh instance from cube, sphere, cylinder or open two-triangle Plane (UV material alpha decals, no volume). Host assigns asset and layer IDs; input only kind=primitive and primitive name. Default native mesh world extent for a cube is 204.8 scene pixels; asset size metadata 320×320 is not geometry extent. Instance at canvas center with initial rotation [15,25,0]. Prefer object3d.dimensions for explicit scene-unit sizing. Use returned layer ID with transform3d (world position, rotation degrees, scale ratios), property name, and material. Do not invent radius, height, id or name fields here.",
            "camera"=>"Set a native camera from an editor Navigation pose.",
            "light"=>"Create a supported native directional, point, spot, area or ambient light. Host assigns layer ID; input only kind=light and lightKind. Inspect resulting layer; use lightSettings to patch native color/intensity/shadows and transform3d for placement and aim.",
            "lightLinkGroup"=>"Create an editable native Light Linking provider for the authorized composition. Only selected existing scene light IDs illuminate the named receivers directly; unlinked receivers receive all. Shadow casters remain in the common geometry and indirect bounce is real. Environment and legacy non-layer key/fill stay independent. Existing linked receivers require native explicit reassignment.",
            "lightSettings"=>"Atomically patch an existing native light in the granted composition. Set shadows:true for actual geometric shadows; inspect current defaults and editableFields. Use only fields applicable to the existing light kind. Tracks still override authored base values. No composition-wide render-pass changes.",
            "cameraDofMethod"=>"Select the actual finite-aperture or GPU depth-map blur method of one scope-authorized existing camera. Preserve authored enable, aperture, focus, keys and all other cameras; no automatic enable or engine switch. Hardware choice is explicitly approximate and bounded; inspect camera.depthOfField.",
            "renderSettings"=>"Atomically patch native composition Preview and/or Final passes, and optional SDR toneMapping exposureEv/filmic/gamutCompression (raw EXR/HDR unaffected). Optional environment set/clear uses only an approved still-image source, intensity 0–100, yaw in degrees and reflection strength 0–100; existing Preview/Final environmentDiffuse/environmentReflections independently enable these contributions. No sky background implied. Omit unchanged controls; other lights/materials/compositions untouched. Read exact current values using composition.inspect includeRenderSettings:true. Native geometry AO/reflections/rough reflection denoise/GI/refraction/DOF, not fake effects. Existing adaptive preview caps still apply.",
            "mappedTextMaterial"=>"Create a fresh named, opaque-default metallicRoughness mapped material using authorized existing still image assets and native extruded text UVs. Optional raw numeric normalSource, roughnessSource, metallicSource, cavity (assetId and strength 0–1) share the region UV mapping. Cavity affects local ambient visibility, not geometry or direct light. Bind one region or all faces atomically; no existing shared material edit, graph or geometric displacement. Inspect textRegionMaterials.surface.maps for actual bindings.",
            "materialInstanceVariation"=>"Set or reset one assigned native whole opaque mesh Material Instance variation; preserve the master. Exact owner, master ID, projectionScale and vetted upstream static stock parameter overrides; null clears. Same composition and authorized source assets only.",
            "assignExistingMaterial"=>"Assign one exact existing native graph material ID, owned by this scoped composition, to 1–64 distinct direct native 3D mesh layer IDs in a single operation. The existing provider, graphs, geometry sources and transforms remain unchanged. Only authorized target geometry and source-free stock or explicitly approved still-image dependencies; no name matching, face-level/Instance override, fresh provider or permission expansion.",
            "graphMaterial"=>"Create a fresh editable shared native Material graph provider and assign it to 1–16 authorized 3D mesh layers. Use explicit typed albedo, normal, roughness, metallic, occlusion and height sockets, approved local existing image or simple composition source IDs or a typed fresh gradient/turbulence/Voronoi node. No arbitrary graph IDs or external paths. Optional Invert except Normal. Layered source builds editable native RGB Levels, luma-mask Mix and Multiply from earlier local leaf IDs; no arbitrary graph references or direct layered Color as Normal. deriveMap takes a separately approved image/simple composition/procedural pattern and creates real native Texture Maps for its matching numeric socket; no scalar Normal, nested derivation or Albedo output. Triplanar requires opaque albedo; nonzero Height uses certified closed mesh geometry. All composition dependencies must be in approved read scope. For a native Alpha/Holdout provider, set holdout:true, channels:[], projection:uv, displacement:0; the same group is depth-matted, lower 2D is preserved.",
            "proceduralHeight"=>"Create and bind a genuine editable native 2D procedural Height graph for an authorized unshared UV-mapped PBR mesh (Gradient, Turbulence or Voronoi). Actual bounded geometry displacement, no baked image, arbitrary graph references, shared source mutation or 3D/triplanar mapping. WorldZ default; certified imported planar SurfaceNormal or certified native closed surface normal opt-in. Rebinds only this layer, retains previous graph. Inspect proceduralHeight for generated graph/node IDs and settings.",
            "surfaceSettings"=>"Patch an existing unshared native 3D mesh surface (including authorized existing UV, raw height and Local Cavity image IDs, explicit clear and native bounded displacement). Preserve omitted settings and exact composition lighting. Inspect meshSurfaceSettings first. No shared material/graph edits; native validators enforce geometry-specific controls.",
            "material"=>"Configure native surface material and composition lighting using the supported native fields.",
            "textExtrusion"=>"Configure supported native3D text extrusion, or remove it with null.",
            "masks"=>"Replace the layer's editable native mask stack with validated mask geometry and parameters.",
            "adjustmentLayer"=>"Create native full-frame editable Adjustment Layer above all current artwork and below existing top Guide layers. Preserves existing layer order; refuses interleaved Guide ordering.",
            "layerEffect"=>"Append a certified stock Image effect or native Density 3D (density3d) using fresh stable effectId and exact effectKind, or patch an existing same-kind effect by ID. Discover native defaults with effects.inspect; actual Density 3D supports procedural fog source_shape=3 and opaque depth_clip=1. Preserves other effects, masks and tracks. Refuses parameter changes to animated/expression-controlled values, unsupported effects or unowned baked simulation.",
            "effects"=>"Replace a supported native effect stack; discover effect IDs and parameter contracts first.",
            "align"=>"Align chosen layers' authored position anchors on one axis; this is not measured world-bounds alignment.",
            "stagger"=>"Author offset editable animation tracks from native values and rational start/duration/step times.",
            "timing"=>"Set supported native layer timing, or clear the timing override with null.",
            "audioMicrofade"=>"Set an audio-only ramp of up to 25 ms on each edge of a timed media layer. Leaves the source and picture timing intact.",
            "blend"=>"Set a supported native layer blending mode.",
            "trackMatte"=>"Set a native independent track matte by exact source layer ID in this composition and alpha, alpha-inverted, luma or luma-inverted mode. A new source is hidden in the normal layer stack like Timeline. Null clears the link without changing other visibility. No self, cycles or external composition source." ,
            "pathStyle"=>"Set native vector fill/stroke, trim and taper style, or clear the layer override with null.",
            "modifiers"=>"Replace supported native array/transform/drift/wiggle modifiers with validated parameters.",
            "distribute"=>"Evenly distribute authored position anchors along an axis between specified endpoints; not world bounds.",
            "path"=>"Create an editable native cubic vector path; points are anchor/in/out triples in source-local pixels. Use sourceKind=shape (default solid) for a dedicated Shape modeling profile, then reference its exact assetId in a later extrudeShape or profileSolid within the same batch. Hide the 2D construction layer with visible=false; keep its asset.",
            "editPath"=>"Edit native cubic path geometry through a forked source, preserving other source instances.",
            "reassign"=>continue,
            "batch"=>"Apply 1–32 dependent native operations atomically in one scratch journal and one eventual Undo; later operations may use earlier created IDs. Max 64 native commands; no nested batches. Prefer batching related edits over calling creative.edit for each property. Distinct static raw-mesh translations can share native preparation; other operations retain sequential validation.",
            _=>unreachable!("registered native operation"),
        };
        operation["description"] = json!(description);
    }
    let discovery_description=format!("Discover native operation kinds and exact schemas. Omit kinds for the catalogue; select kinds for complete contracts. No permission changes. Native vocabulary: {}",operations.iter().map(|op|format!("{}: {}",op["properties"]["kind"]["const"].as_str().unwrap(),op["description"].as_str().unwrap_or("").chars().take(96).collect::<String>())).collect::<Vec<_>>().join("; "));
    let operation_names = operations
        .iter()
        .map(|op| op["properties"]["kind"]["const"].clone())
        .collect::<Vec<_>>();
    let check_layers = json!({"type":"array","minItems":2,"maxItems":32,"uniqueItems":true,"items":{"type":"string"}});
    let mut checks = Vec::new();
    for kind in ["alignment", "spacing", "overlap"] {
        let mut props = json!({"kind":{"const":kind},"layers":check_layers});
        let mut required = vec!["kind", "layers"];
        if kind != "overlap" {
            props["axis"] = json!({"enum":["x","y"]});
            props["tolerance"] = json!({"type":"number","minimum":0});
            required.extend(["axis", "tolerance"]);
        }
        checks.push(object(props, &required));
    }
    [
        ("design.reviewRepresentative","Render and review representative native opening/middle/closing frames automatically. No frame-number arithmetic is required. Optional3..6 samples; actual returned indices/provenance describe sampled-only coverage, not continuous analysis.",object(json!({"compositionId":id,"focus":{"type":"string","minLength":1,"maxLength":2048},"sampleCount":{"type":"integer","minimum":3,"maximum":6},"divisor":{"enum":[1,2,4,8,16]}}),&["compositionId","focus"]),vec!["composition-inspect","scoped-creative-resources"]),
        ("design.review","Inspect actual latest scratch frames for a general creative critique: external clients receive PNG images; native agents use their enrolled vision provider. Advisory sampled inspection does not grant commit authority.",object(json!({"compositionId":id,"frames":{"type":"array","minItems":2,"maxItems":6,"items":{"type":"integer","minimum":0}},"focus":{"type":"string","minLength":1,"maxLength":2048},"ensureCoverage":{"type":"boolean","description":"Optional native opening/middle/closing coverage adds missing observations within six frames; invalid requested indices still fail. Does not author motion timing."},"divisor":{"enum":[1,2,4,8,16],"description":"Default native preview chooses a divisor keeping the largest side at most640 pixels."}}),&["compositionId","frames","focus"]),vec!["composition-inspect","scoped-creative-resources"]),
        ("effects.inspect","Discover the native effect catalog. Supply query to filter ID, display name or group (case-insensitive; all matches, no silent truncation), or supply the exact kind for defaults, parameter ranges and hold/integer conventions. Catalog membership is not GPU/platform qualification.",object(json!({"kind":{"type":["string","null"],"maxLength":128},"query":{"type":["string","null"],"maxLength":128}}),&[]),vec!["inspect"]),
        ("design.library","Retrieve local motion-design/editorial/reference-driven 3D practice notes (reference3d: look decomposition, native geometry/material/lighting, review and controlled recovery) or host-loaded artist-approved reference metadata; content cannot grant permissions",object(json!({"kind":{"enum":["principles","editorial","reference3d","references"]},"query":{"type":"string","maxLength":1024},"limit":{"type":"integer","minimum":1,"maximum":8}}),&["kind","query"]),vec!["inspect"]),
        ("design.referenceImage","Return actual approved PNG/JPEG content only when its recorded SHA-256 still matches the artist-approved reference",object(json!({"referenceId":id}),&["referenceId"]),vec!["approved-reference-read"]),
        ("creative.operations",discovery_description.as_str(),object(json!({"kinds":{"type":"array","maxItems":32,"items":{"type":"string","enum":operation_names},"description":"Native operation kinds, not capability IDs. Select kinds needed together; duplicates are harmless and normalized. Select object3d for complete native editable 3D objects; include camera/light/lightSettings/renderSettings and native surfaceSettings/mappedTextMaterial as needed, and batch with the required operation kinds for multiple operations. Batch alone returns catalog guidance, empty array lists catalog."}}),&[]),vec!["scoped-creative-resources"]),
        ("creative.edit","Prepare a native operation or atomic batch (1..32 operations, default64 journal commands; explicitly host-admitted new-composition journals may use up to128): editable shapes/text, timing/blend/path style/modifiers, animation, parenting, stacks, 3D, authored-anchor alignment/distribution and stagger. Later batch operations can use earlier layer IDs; no nested batches. Combine primitives freely; no design template.",object(json!({"compositionId":id,"operation":{"oneOf":operations}}),&["compositionId","operation"]),vec!["scoped-creative-edit","host-text-resources"]),
        ("fonts.inspect","List host-authorized font IDs for editable text; tool arguments cannot choose paths",object(json!({}),&[]),vec!["scoped-creative-resources"]),
        ("design.diagnostics","Report deterministic sampled 2D bounds/safe-area/document/timing findings as warnings or errors; intentional offscreen animation is allowed",object(json!({"compositionId":id,"frames":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"integer","minimum":0}},"safeMargin":{"type":"number","minimum":0},"checks":{"type":"array","maxItems":32,"items":{"oneOf":checks}}}),&["compositionId","frames"]),vec!["composition-inspect"]),
    ].into_iter().map(|(id,description,parameters,permissions)|json!({"id":id,"version":1,"description":description,"parameters":parameters,"result":match id {
        "creative.edit"=>json!({"type":"object","properties":{"revision":{"type":"integer"},"compositionId":{"type":"string"},"operationChanged":{"type":"boolean"}},"required":["revision","compositionId","operationChanged"],"oneOf":[prepared.clone(),object(json!({"revision":{"type":"integer"},"compositionId":{"type":"string"},"operationChanged":{"const":false},"operationNoOp":{"const":true},"message":{"type":"string"},"layerId":{"type":"string"},"createdLayers":{"type":"array","maxItems":0},"changedLayers":{"type":"array","maxItems":0},"removedLayers":{"type":"array","maxItems":0},"createdAssetIds":{"type":"array","maxItems":0},"createdLayerCount":{"const":0},"changedLayerCount":{"const":0},"removedLayerCount":{"const":0},"createdAssetCount":{"const":0}}),&["revision","compositionId","operationChanged","operationNoOp","message"])]}),
        "creative.operations"=>object(json!({"format":{"const":"aetherflow.creative-operations"},"available":{"type":"array"},"selectedKinds":{"type":"array","items":{"type":"string"}},"operationSchema":{"type":"object"},"selectionGuidance":{"type":"string"},"workflowNodeCatalog":{"type":"array"},"workflowGuidance":{"type":"object"},"capabilityCoverage":{"type":"object"}}),&["format","available","selectedKinds"]),
        "effects.inspect"=>object(json!({"effects":{"type":"array","items":{"type":"object"}},"availability":{"type":"string"}}),&["effects","availability"]),
        "design.review"|"design.reviewRepresentative"=>object(json!({"previewId":{"type":"integer"},"frameEvidence":{"type":"array"},"images":{"type":"array"},"analysis":{"type":"string"}}),&["previewId","frameEvidence","analysis"]),
        "fonts.inspect"=>object(json!({"fonts":{"type":"array","items":object(json!({"id":{"type":"string"},"fileName":{"type":"string"},"available":{"type":"boolean"}}),&["id","fileName","available"])}}),&["fonts"]),
        "design.library"=>object(json!({"kind":{"type":"string"},"query":{"type":"string"},"results":{"type":"array","maxItems":8,"items":{"type":"object"}},"policy":{"type":"string"}}),&["kind","query","results","policy"]),
        "design.referenceImage"=>object(json!({"referenceId":{"type":"string"},"sha256":{"type":"string"},"rights":{"type":"string"},"provenance":{"type":"string"},"image":object(json!({"data":{"type":"string"},"mimeType":{"enum":["image/png","image/jpeg"]}}),&["data","mimeType"])}),&["referenceId","sha256","rights","provenance","image"]),
        _=>object(json!({"sessionId":{"type":"integer"},"revision":{"type":"integer"},"previewId":{"type":["integer","null"]},"compositionId":{"type":"string"},"frames":{"type":"array"},"analysis":{"type":"string"},"boundsFormat":{"const":"xyxy"},"issues":{"type":"array"},"measurements":{"type":"array"},"validDocument":{"type":"boolean"}}),&["sessionId","revision","previewId","compositionId","frames","analysis","issues","measurements","validDocument"])
    },"units":"2D canvas pixels: origin top-left, x right and y down; creation position is the top-left placement; new editable shape/text/path layers initialize centered anchors without moving their content; position edits locate the current source-local anchor; 2D rotation degrees clockwise; linear RGBA 0..1 for shapes, sRGB8 RGBA 0..255 for text; scale ratios; rational seconds for keys; exact composition frame indices for review","preconditions":["Current session/revision","Host-authorized composition and resources","Native command/document validation"],"sideEffects":if id=="creative.edit"{vec!["Private scratch commands","Text creates bounded portable outline files retained for history"]}else{vec![]},"permissions":permissions,"undo":if id=="creative.edit"{"One labeled task transaction; outline files retained for redo"}else{"none"},"limits":{"argumentsBytes":65536,"journalCommands":64,"frames":16,"textBytes":16384,"outlineBytes":4194304},"errors":["PERMISSION_DENIED","INVALID_ARGUMENTS","INVALID_REFERENCE","INVALID_TEXT","TEXT_ASSET_CONFLICT","TEXT_ASSET_IO","MISSING_OBJECT","REVISION_CONFLICT","SESSION_CONFLICT","LIMIT_EXCEEDED","UNSUPPORTED_PROPERTY","CANCELLED"],"validationErrors":"Native validation error codes propagate unchanged; complex native material/effect schemas are partial and Rust is authoritative"})).collect()
}

/// Filter the executable operation schema, never a competing hand-maintained tool taxonomy.
/// Machine-readable refinements for the bounded native 2D property setter.
/// The standard public operation remains authoritative, including read scope.
fn native_2d_property_values()->Value{
    let pair=|items:Value|json!({"type":"array","minItems":2,"maxItems":2,"items":items});
    let units=json!({"type":"number","minimum":0,"maximum":1});
    let signed_pixels=json!({"type":"number","minimum":-1000000000,"maximum":1000000000});
    json!({
        "position":pair(signed_pixels.clone()),
        "anchor":pair(signed_pixels),
        "size":pair(json!({"type":"number","exclusiveMinimum":0,"maximum":1000000000})),
        "scale":pair(json!({"type":"number","minimum":0.000001,"maximum":1000})),
        "rotation":{"type":"number","minimum":-1000000000,"maximum":1000000000},
        "opacity":units,
        "visible":{"type":"boolean"},
        "color":{"oneOf":[
            {"type":"string","pattern":"^#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?$"},
            {"type":"array","minItems":4,"maxItems":4,"items":units}
        ]}
    })
}

pub(super) fn operations(kinds: &[String]) -> crate::Result<Value> {
    let entries = entries(&json!({}));
    let all = entries.iter().find(|e| e["id"] == "creative.edit").unwrap()["parameters"]
        ["properties"]["operation"]["oneOf"]
        .as_array()
        .unwrap()
        .clone();
    if kinds.len() > 32 || kinds.iter().any(|kind| {
            !all.iter()
                .any(|op| op["properties"]["kind"]["const"] == kind.as_str())
        })
    {
        return Err(crate::error(
            "INVALID_ARGUMENTS",
            "kinds",
            &format!("Choose up to32 native operation kinds, not capability IDs. Available kinds: {}",all.iter().filter_map(|op|op["properties"]["kind"]["const"].as_str()).collect::<Vec<_>>().join(", ")),
        ));
    }
    let available = all
        .iter()
        .map(|op| json!({"kind":op["properties"]["kind"]["const"],"description":op["description"],"requiredFields":op["required"]}))
        .collect::<Vec<_>>();
    let mut seen=std::collections::BTreeSet::new();
    let kinds:Vec<_>=kinds.iter().filter(|kind|seen.insert((*kind).clone())).cloned().collect();
    let batch_only=kinds.len()==1&&kinds[0]=="batch";
    let mut result = json!({"format":"aetherflow.creative-operations","available":available,"selectedKinds":if batch_only{vec![]}else{kinds.clone()},"policy":"Capability metadata only; host grants, native validation and transaction limits remain authoritative","workflowGuidance":{
        "discovery":["composition.inspect (includeLayerContext, includeWorkflowContext, includeRenderSettings)","layer.inspect for exact existing native IDs, transforms, animation and effect IDs","creative.operations with selected kinds","effects.inspect with exact kind for parameters and runtime availability"],
        "decisionOrder":["Inspect approved reference and current native baseline first","Protect existing geometry, keyed tracks and source identity; choose the smallest reversible native operation","Batch independent native edits in one scratch journal, then render one representative interactive candidate; inspect actual artifact","Use ordinary native exact preview for commit evidence; commit only accepted current scratch revision, one Undo; no unsupported fallback","Stop and report native refusal; revise only the rejected argument or choose an explicitly supported alternate route. Limit retries to one corrected route before reassessing."],
        "routes":[{"intent":"global color grade","operations":["adjustmentLayer","layerEffect"],"constraints":"Native 2D top adjustment below Guides; only certified stock effects with stable IDs. Existing render settings unchanged.","cost":"Post composite only when existing resident-stage eligibility holds; never promise cache hit."},{"intent":"adjust one glyph baseline in existing animated text","operations":["textBaselines"],"constraints":"Inspect exact editable native text layer and choose the zero-based Unicode character index. Use canonical decimal string keys, e.g. offsets:{\"2\":12} raises the third character by 12 source pixels; {} clears all baseline overrides. This is a complete sparse map; preserve any other intended offsets. Do not reconstruct text, replace Source Text tracks, split the timer, or move the entire layer.","cost":"One native text source style edit; existing animation keys and text frame stay unchanged. Verify through actual native exact render."},{"intent":"hide part of retained animated layer","operations":["property","trackMatte","shape"],"constraints":"A native solid/shape matte can clip without modifying authored timer keys. Move an existing static baseline first if sufficient; a flag gap is separate independent geometry. Existing keys must be inspected before property changes.","cost":"Prefer one native matte or a static transform to rebuilding animated text."},{"intent":"lighting or AO/reflective pass changes","operations":["lightSettings","renderSettings"],"constraints":"Use composition.inspect includeRenderSettings:true and layer.inspect lightSettings; check engine effective passes and separate Preview/Final. Do not reduce Final for editing.","cost":"Recomputes lighting when changed; interactive Quarter/Half is separate and explicitly approximate."},{"intent":"native material map","operations":["graphMaterial","workflowEdit","assignExistingMaterial"],"constraints":"Inspect exact typed ports and approved source IDs; preserve material owner and geometry. Proof one representative surface before propagating.","cost":"Mapped branch changes may rerender/materialize textures."}]}});
    if !all.iter().any(|op|op["properties"]["kind"]["const"]=="trackMatte"){if let Some(routes)=result["workflowGuidance"]["routes"].as_array_mut(){routes.retain(|r|r["intent"]!="hide part of retained animated layer");}}
    // Catalog-derived capability coverage, not a raw Session command dispatch
    // or grant. Public names appear only if their actual native schemas exist.
    let registered_ops=all.iter().filter_map(|op|op["properties"]["kind"]["const"].as_str()).collect::<std::collections::BTreeSet<_>>();
    let native_contract=super::schemas::contract();
    let registered_tools=native_contract["capabilities"].as_array().into_iter().flatten().filter_map(|tool|tool["id"].as_str()).collect::<std::collections::BTreeSet<_>>();
    let group_specs=[
      ("layers",&["shape","path","editPath","instance","duplicate","remove","order","reassign","adjustmentLayer","property","guideLayer","solo","scaleLink"][..],&["layer.rename","layer.inspect","geometry.layerShape"][..]),
      ("compositions",&[][..],&["composition.create","composition.duplicate","composition.update","composition.inspect"][..]),
      ("textMotion",&["text","textStyle","textContent","textBaselines","track","removeTrack","timing","parent","align","distribute","stagger"][..],&["text.content","text.bounds","fonts.inspect"][..]),
      ("masksEffects",&["masks","effects","layerEffect","trackMatte","blend","modifiers"][..],&["effects.inspect","geometry.maskShape"][..]),
      ("geometryModeling",&["cubeUvPlacement","workflowEdit","nullLayer","anchor3d","rigging","twoBoneIk","removeTwoBoneIk","primitive","object3d","curve3d","editCurve3d","profileSolid","modelCube","extrudeShape","editDeformation","attachStoneGraph","editRoundedEdgeRelief","editStoneModifiers","transform3d"][..],&["layer.inspect","composition.inspect"][..]),
      ("materialsLights",&["graphMaterial","assignExistingMaterial","proceduralHeight","surfaceSettings","material","mappedTextMaterial","textExtrusion","light","lightSettings","camera","cameraDofMethod","lightLinkGroup","renderSettings"][..],&["layer.inspect","composition.inspect","effects.inspect"][..]),
      ("projectAssets",&["instance","reassign"][..],&["project.inspect","project.revisionDelta","asset.inspect","project.folderTree","project.organizeFolders"][..]),
      ("proof",&["batch"][..],&["creative.operations","design.diagnostics","design.review","design.reviewRepresentative","design.referenceImage"][..]),
    ];
    let rows=group_specs.iter().map(|(category,ops,tools)|json!({"category":category,"creativeOperations":ops.iter().filter(|op|registered_ops.contains(**op)).collect::<Vec<_>>(),"nativeCapabilities":tools.iter().filter(|tool|registered_tools.contains(**tool)).collect::<Vec<_>>() })).collect::<Vec<_>>();
    result["capabilityCoverage"]=json!({"registeredCreativeOperationCount":registered_ops.len(),"registeredNativeCapabilityCount":registered_tools.len(),"groups":rows,"gateway":"Use the authenticated native transaction/render/import/session tools; discover exact current grant, never infer permission from catalogue membership.","notExposed":["Raw ReplaceDocument or unrestricted Session commands","Permission, file path and pairing bypass","Generic arbitrary plug-in parameters and external source IDs","Unqualified native operations such as camera activation, composition/asset deletion, full expression/auto-key authoring; use only currently discovered typed operations."],"scope":"Capability catalog, not exhaustive AetherFlow UI parity. Discover the current grant separately."});
    if kinds.iter().any(|k|k=="workflowEdit"){result["workflowNodeCatalog"]=crate::creative::workflow::catalog();}
    if batch_only {
        result["selectionGuidance"]=json!("A batch groups selected native kinds, not a standalone edit. Select batch together with the actual kinds, e.g. [object3d, camera, light, batch] for editable native 3D authoring. Choose only operations relevant to the current task.");
        return Ok(result);
    }
    if !kinds.is_empty() {
        let primitives = all
            .iter()
            .filter(|op| {
                op["properties"]["kind"]["const"] != "batch"
                    && kinds
                        .iter()
                        .any(|kind| op["properties"]["kind"]["const"] == kind.as_str())
            })
            .cloned()
            .collect::<Vec<_>>();
        let mut selected = primitives.clone();
        if kinds.iter().any(|kind| kind == "batch") {
            if primitives.is_empty() {
                return Err(crate::error(
                    "INVALID_ARGUMENTS",
                    "kinds",
                    "Batch requires at least one selected primitive kind",
                ));
            }
            let mut batch = all
                .iter()
                .find(|op| op["properties"]["kind"]["const"] == "batch")
                .unwrap()
                .clone();
            batch["properties"]["operations"]["items"] = json!({"oneOf":primitives});
            selected.push(batch);
        }
        result["operationSchema"] = json!({"oneOf":selected});
        if crate::creative::batch_diagnostics_enabled() && kinds.iter().any(|k|k=="property"){
            result["native2DPropertyValueSchemas"]=native_2d_property_values();
        }

    }
    Ok(result)
}
