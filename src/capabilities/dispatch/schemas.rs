use serde_json::{json, Value};
fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}
pub(super) fn contract() -> Value {
    let id = json!({"type":"string","minLength":1,"maxLength":128});
    let text = json!({"type":"string"});
    let name = json!({"type":"string","minLength":1,"maxLength":256,"pattern":"^[^\\u0000-\\u001F\\u007F-\\u009F]*$"});
    let revision = json!({"type":"integer","minimum":0});
    let dimension = json!({"type":"integer","minimum":1,"maximum":8192});
    let mut time = object(
        json!({"num":{"type":"integer","minimum":1,"maximum":9007199254740991u64},"den":{"type":"integer","minimum":1,"maximum":9007199254740991u64}}),
        &["num", "den"],
    );
    time["description"] = json!("Rational seconds: num divided by den. Composition duration is elapsed seconds, not a frame count.");
    let mut fps = time.clone();
    fps["description"] = json!("Rational frame rate in frames per second: num divided by den.");
    let point = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-1000000,"maximum":1000000}});
    let shapes:Vec<Value>=[("rectangle",2,2),("ellipse",2,2),("polygon",3,256),("bezier",6,768)].into_iter().map(|(kind,min,max)| object(json!({"kind":{"const":kind},"points":{"type":"array","minItems":min,"maxItems":max,"items":point}}),&["kind","points"])).collect();
    let shape = json!({"oneOf":shapes,"description":"Bezier points are absolute anchor/in/out triples; Rust validates topology and finite coordinates"});
    let nullable_shape = json!({"oneOf":[{"type":"null"},shape]});
    let mut prepared = object(
        json!({"prepared":{"const":true},"previewId":revision,"revision":revision,"compositionId":id,"layerId":{"type":"string"},"noChange":{"type":"boolean","description":"Entire proposal compared to live document; does not measure the latest operation."},"operationChanged":{"type":"boolean","description":"Latest operation changed the previous scratch document (or live document for the first operation). False means an absolute assignment made no state change."},"commandCount":{"type":"integer","minimum":1,"maximum":128,"description":"Effective bound is the current grant journalCommands limit."}}),
        &[
            "prepared",
            "previewId",
            "revision",
            "compositionId",
            "layerId",
            "noChange",
            "operationChanged",
            "commandCount",
        ],
    );
    prepared["properties"]["nativePrepareWallMs"]=json!({"type":"number","minimum":0,"description":"Measured local editor-owner prepare time, excludes transport and rendering"});
    // Exact, latest-operation identity delta (no inference from bounded inventory).
    let identity_row=object(json!({"compositionId":id,"layerId":id,"sourceId":{"type":["string","null"]},"name":text,"kind":text}),&["compositionId","layerId","sourceId","name","kind"]);
    for k in ["createdLayers","changedLayers","removedLayers"]{
        prepared["properties"][k]=json!({"type":"array","maxItems":crate::document::MAX_LAYERS,"items":identity_row});
    }
    for k in ["createdLayerCount","changedLayerCount","removedLayerCount","createdAssetCount"]{
        prepared["properties"][k]=json!({"type":"integer","minimum":0});
    }
    prepared["properties"]["createdAssetIds"]=json!({"type":"array","maxItems":crate::document::MAX_PROJECT_ITEMS,"items":id});
    prepared["properties"]["layerId"]["description"]=json!("Explicit layer target, or exactly one native created/changed layer; empty for zero or multiple targets. Use createdLayers/changedLayers for exact latest-operation identities.");
    let mut summary = object(
        json!({"sessionId":revision,"revision":revision,"compositionId":id,"name":text,"width":dimension,"height":dimension,
        "layers":{"type":"array","maxItems":crate::document::MAX_LAYERS,"items":object(json!({"id":id,"name":text}),&["id","name"])}}),
        &[
            "sessionId",
            "revision",
            "compositionId",
            "name",
            "width",
            "height",
            "layers",
        ],
    );
    summary["properties"]["nativeExecutionState"] = json!({"type":"object","description":"Authoritative read-only native identity, target existence, material fingerprints and bounded inventory."});
    summary["properties"]["frameCount"] = json!({"type":"integer","minimum":1,"description":"Exact native composition frame count, not the last frame index."});
    summary["properties"]["lastFrameIndex"] = json!({"type":"integer","minimum":0,"description":"Last valid zero-based native frame index."});
    summary["properties"]["layerOrder"] = json!({"type":"array","maxItems":crate::document::MAX_LAYERS,"items":id,"description":"Authoritative stacking order, bottom-to-top; independent of layer storage order."});
    summary["properties"]["layerOrderConvention"] = json!({"const":"bottom-to-top"});
    summary["required"]
        .as_array_mut()
        .unwrap()
        .extend([json!("layerOrder"), json!("layerOrderConvention")]);
    let mask = object(
        json!({"id":{"type":["string","null"]},"name":{"type":["string","null"]},"shape":shape,"inverted":{"type":"boolean"},"enabled":{"type":"boolean"},"mode":{"type":"string"},"opacity":{"type":"number"},"feather":{"type":"number"},"featherY":{"type":["number","null"],"minimum":0,"maximum":500},"expansion":{"type":"number"}}),
        &[
            "shape",
            "inverted",
            "enabled",
            "mode",
            "opacity",
            "feather",
            "expansion",
        ],
    );
    let rgba = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer","minimum":0,"maximum":255}});
    let source = object(
        json!({"source":{"type":["string","null"]},"content":text,"font":text,"size":{"type":"number"},"spacing":{"type":"number"},"color":rgba,"alignment":text,"family":text,"weight":{"type":"integer"},"font_style":text,"stroke_width":{"type":"number"},"stroke":rgba}),
        &[
            "source",
            "content",
            "font",
            "size",
            "spacing",
            "color",
            "alignment",
            "family",
            "weight",
            "font_style",
            "stroke_width",
            "stroke",
        ],
    );
    let mut layer = object(
        json!({"sessionId":revision,"revision":revision,"compositionId":id,"layerId":id,"name":text,"shape":nullable_shape,"masks":{"type":"array","items":mask},"sourceId":{"type":["string","null"]},"nativePrimitive":{"type":["object","null"],"description":"Exact authored native primitive source recipe, kind, and settings for this scoped layer; null for other source types. Use sourceId (not layerId) with modeling source arguments."},"nativeObjectDimensions":{"type":["object","null"],"description":"Actual native mesh scene-pixel dimensions: sourceLocalAxesDimensions, localAxesDimensionsBeforeRotation, and rotatedWorldAabbExtent (only unparented, unmodified spatial native meshes). Not source size metadata."},"sourceSize":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"},"description":"Asset/reference size metadata; not mesh world dimensions. See nativeObjectDimensions for native mesh extents."},"text":{"oneOf":[{"type":"null"},source]}}),
        &[
            "sessionId",
            "revision",
            "compositionId",
            "layerId",
            "name",
            "shape",
            "masks",
            "sourceId",
            "sourceSize",
            "text",
        ],
    );
    let light_passes=object(json!({"previewDirectLights":{"type":"boolean"},"previewDirectShadows":{"type":"boolean"},"finalDirectLights":{"type":"boolean"},"finalDirectShadows":{"type":"boolean"},"scope":{"type":"string"}}),&["previewDirectLights","previewDirectShadows","finalDirectLights","finalDirectShadows","scope"]);
    summary["properties"]["lightPasses"]=light_passes.clone();
    layer["properties"]["lightPasses"]=json!({"oneOf":[{"type":"null"},light_passes]});
    let current_light=object(json!({
        "kind":{"enum":["point","directional","spot","area","ambient"]},
        "intensity":{"type":"number"},"color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},
        "distance":{"type":"number"},"shadows":{"type":"boolean"},"bias":{"type":"number"},
        "softness":{"type":"number"},"shadowSamples":{"enum":[1,4,8,16]},
        "coneAngle":{"type":"number"},"coneFeather":{"type":"number"},"areaShape":{"enum":["rectangle","square","disk"]},"areaWidth":{"type":"number"},"areaHeight":{"type":"number"},
        "editableFields":{"type":"array","items":{"enum":["intensity","color","distance","shadows","bias","softness","shadowSamples","coneAngle","coneFeather","areaShape","areaWidth","areaHeight"]}}
    }),&["kind","intensity","color","distance","shadows","bias","softness","shadowSamples","coneAngle","coneFeather","areaShape","areaWidth","areaHeight","editableFields"]);
    summary["properties"]["renderSettings"]=json!({"type":"object","description":"Optional full authored native preview/final render engine settings including all default controls; request includeRenderSettings:true"});
    layer["properties"]["textRegionMaterials"]=json!({"type":["array","null"],"description":"Actual Front/Back/Side/Bevel named material assignments and native authored surface; graph-bound rows read-only"});
    layer["properties"]["meshSurfaceSettings"]=json!({"type":["object","null"],"description":"Full current authored direct unshared mesh settings; omitted for shared/unsupported layers"});
    layer["properties"]["bevelWidthReport"]=json!({"type":["object","null"],"description":"Measured adaptive text bevel width range and limited vertices in authored source pixels, not a requested width or screen-space approximation"});
    layer["properties"]["curve3d"]=json!({"type":["object","null"],"description":"Actual native Curve3D source ID, closedness, local XYZ anchors and relative handle vectors, nine native keyed channels per stable knot ID."});
    layer["properties"]["graphMaterial"]=json!({"type":["object","null"],"description":"Actual shared Material ID, editable native workflow/node identity and connected channel roles; no new dependency authorization"});
    layer["properties"]["proceduralHeight"]=json!({"type":["object","null"],"description":"Actual native typed procedural Height workflow/node IDs, effect parameters, resolution and geometric displacement. No arbitrary graph reference grant."});
    layer["properties"]["lightSettings"]=json!({"oneOf":[{"type":"null"},current_light],"description":"Complete current authored native light values including defaults. Patch only editableFields via creative.edit lightSettings."});
    prepared["properties"]["operationNoOp"] = json!({"type":"boolean","description":"No asset, command or replacement preview was created; existing review evidence remains current."});
    prepared["properties"]["message"] = json!({"type":"string"});
    prepared["properties"]["compositionState"] = object(
        json!({"id":id,"name":text,"width":dimension,"height":dimension,"fps":fps,"duration":time,"layers":{"type":"array","maxItems":32,"items":object(json!({"id":id,"name":text}),&["id","name"])},"layerCount":{"type":"integer","minimum":0},"omittedLayerCount":{"type":"integer","minimum":0}}),
        &[
            "id",
            "name",
            "width",
            "height",
            "fps",
            "duration",
            "layers",
            "layerCount",
            "omittedLayerCount",
        ],
    );
    prepared["properties"]["compositionState"]["properties"]["layerOrder"] =
        json!({"type":"array","maxItems":32,"items":id});
    prepared["properties"]["compositionState"]["properties"]["layerOrderConvention"] =
        json!({"const":"bottom-to-top"});
    prepared["properties"]["compositionState"]["properties"]["omittedOrderCount"] =
        json!({"type":"integer","minimum":0});
    prepared["properties"]["compositionState"]["required"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!("layerOrder"),
            json!("layerOrderConvention"),
            json!("omittedOrderCount"),
        ]);
    prepared["properties"]["compositionState"]["properties"]["layers"]["items"] = object(
        json!({"id":id,"name":text,"editableText":{"type":"boolean"},"tracks":{"type":"array","maxItems":4,"items":object(json!({"property":{"type":"string"},"keyCount":{"type":"integer","minimum":0},"changingValues":{"type":"boolean"}}),&["property","keyCount","changingValues"])},"omittedTrackCount":{"type":"integer","minimum":0}}),
        &["id", "name", "editableText", "tracks", "omittedTrackCount"],
    );
    layer["properties"]["stackIndex"] = json!({"type":"integer","minimum":0,"maximum":255,"description":"Index in the actual composition layerOrder; zero is the bottom layer."});
    layer["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("stackIndex"));
    prepared["properties"]["renderedFrames"] = json!({"type":"integer","minimum":0});
    prepared["properties"]["diagnosticsReady"] = json!({"type":"boolean"});
    prepared["properties"]["compositionIds"] =
        json!({"type":"array","minItems":1,"maxItems":3,"items":id});
    prepared["properties"]["variations"] = json!({"type":"array","minItems":1,"maxItems":3,"items":object(json!({"compositionId":id,"name":{"type":"string"},"title":{"type":"string"}}),&["compositionId","name","title"])});
    prepared["properties"]["validation"] = json!({"type":"string"});
    summary["properties"]["fps"] = json!({"type":"object"});
    summary["properties"]["duration"] = json!({"type":"object"});
    for key in ["position", "tracks", "effects", "colorLinear", "size"] {
        layer["properties"][key] = json!({"type":"array"});
    }
    layer["properties"]["type"] = json!({"type":"string"});
    layer["properties"]["visible"] = json!({"type":"boolean"});
    layer["properties"]["opacity"] = json!({"type":"number"});
    for key in ["transform", "expressions"] {
        layer["properties"][key] = json!({"type":"object"});
    }
    for key in ["matte", "parenting"] {
        layer["properties"][key] = json!({"type":["object","null"]});
    }
    layer["properties"]["pathGeometry"] = json!({"oneOf":[{"type":"null"},object(json!({"version":{"const":1},"closed":{"type":"boolean"},"points":{"type":"array","minItems":6,"maxItems":768,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}),&["version","closed","points"])]});
    let mut scratch_layer = layer.clone();
    scratch_layer["properties"]["previewId"] = revision.clone();
    scratch_layer["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("previewId"));
    prepared["properties"]["visualReviewRequired"] = json!({"type":"boolean"});
    prepared["properties"]["nativeMaskIssues"] = json!({"type":"array","items":{"type":"object"}});
    summary["properties"]["layerContext"] = object(
        json!({
            "layers":{"type":"array","maxItems":16,"items":object(json!({
                "id":id,"name":text,"stackIndex":{"type":"integer","minimum":0},"position":point,"size":point,"sourceSize":point,
                "colorLinear":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"number"}},
                "transform":{"type":"object"},"visible":{"type":"boolean"},"opacity":{"type":"number"},"type":text,"scene3d":{"type":"boolean"},
                "sourceId":{"type":["string","null"]},"shapeKind":{"type":["string","null"]},"text":{"type":["object","null"]},
                "tracks":{"type":"array","maxItems":8,"items":{"type":"object"}},"omittedTrackCount":{"type":"integer","minimum":0}
            }),&["id","name","stackIndex","position","size","sourceSize","colorLinear","transform","visible","opacity","type","scene3d","sourceId","shapeKind","text","tracks","omittedTrackCount"])},
            "omittedLayerCount":{"type":"integer","minimum":0},"scope":text
        }),
        &["layers", "omittedLayerCount", "scope"],
    );
    for (k,v) in [("offset",json!({"type":"integer","minimum":0})),("returnedCount",json!({"type":"integer","minimum":0})),("totalLayerCount",json!({"type":"integer","minimum":0})),("nextOffset",json!({"type":["integer","null"],"minimum":0}))]{
        summary["properties"]["layerContext"]["properties"][k]=v;
    }
    summary["properties"]["layerContext"]["properties"]["layers"]["items"]["properties"]["detailsOmitted"]=json!({"type":"boolean"});
    summary["properties"]["nativeWorkflows"]=json!({"type":"array","maxItems":32,"items":{"type":"object"}});
    summary["properties"]["spatialBlueprint"]=json!({"type":"object","description":"Read-only evaluated spatial cages and optional broad-phase hypothetical move query, not render or commit evidence."});
    let spatial_blueprint=object(json!({"frame":{"type":"integer","minimum":0},"includeInactive":{"type":"boolean"},"include2d":{"type":"boolean","description":"Include 2D transform cages, never 3D obstacles."},"plane":{"enum":["xy","xz","yz"]},"layerIds":{"type":"array","maxItems":64,"items":id},"bounds":{"type":"array","minItems":6,"maxItems":6,"items":{"type":"number"},"description":"World [minX,minY,minZ,maxX,maxY,maxZ] bounds filter; unresolved rows remain visible."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":32},"proposedMove":object(json!({"layerIds":{"type":"array","minItems":1,"maxItems":16,"items":id},"worldDelta":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":-1000000,"maximum":1000000}},"obstacleLayerIds":{"type":"array","maxItems":64,"items":id},"clearance":{"type":"number","minimum":0,"maximum":100000}}),&["layerIds","worldDelta"])}),&["frame"]);
    summary["properties"]["visionCandidates"]=json!({"type":"object","description":"Bounded exact authored native projected cage and resolved light metadata; no pixel visibility, occlusion or light causality proof."});
    summary["properties"]["workflowContextPage"]=object(json!({"offset":{"type":"integer","minimum":0},"returnedCount":{"type":"integer","minimum":0},"totalWorkflowCount":{"type":"integer","minimum":0},"nextOffset":{"type":["integer","null"],"minimum":0},"scope":text}),&["offset","returnedCount","totalWorkflowCount","nextOffset","scope"]);
    let mut entries = vec![];
    for (cap,description,properties,required,permissions,result,preconditions,side_effects,undo) in [
        ("composition.inspect","Inspect a scoped composition and stacking order; optional bounded native layer context avoids separate initial property queries",json!({"compositionId":id,"stateOnly":{"type":"boolean","description":"Return bounded native execution state; omitted layer inventory is unknown, not missing."},"targetLayerId":{"type":"string","minLength":1,"maxLength":128,"description":"Optional exact native existence/material fingerprint lookup, independent of inventory truncation."},"includeLayerContext":{"type":"boolean"},"layerContextOffset":{"type":"integer","minimum":0,"description":"Offset in bottom-to-top layer inventory; pass returned nextOffset."},"layerContextLimit":{"type":"integer","minimum":1,"maximum":16,"description":"Native context page size, subject to byte budget."},"workflowContextOffset":{"type":"integer","minimum":0,"description":"Offset in scope-filtered native workflows; pass returned nextOffset."},"workflowContextLimit":{"type":"integer","minimum":1,"maximum":32},"includeWorkflowContext":{"type":"boolean","description":"Include scoped native workflows, exact node IDs, links, sockets, and live output ownership."}, "includeRenderSettings":{"type":"boolean","description":"Include exact current authored Preview/Final pass values and defaults."},"spatialBlueprint":spatial_blueprint,"visionCandidates":object(json!({"frame":{"type":"integer","minimum":0},"rect":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"number","minimum":0},"description":"Original composition pixels [left, top, right, bottom), not scaled preview pixels."},"layerIds":{"type":"array","maxItems":16,"items":id,"description":"Explicit known candidate native layer IDs only."}}),&["frame","rect","layerIds"])}),vec!["compositionId"],vec!["composition-inspect"],summary.clone(),vec!["Existing scoped composition"],vec![],"none"),
        ("timeline.groups","Read virtual timeline group metadata in a granted composition. Page group summaries by offset, or request an exact group ID for its members in bottom-to-top authored stack order.",json!({"compositionId":id,"groupId":id,"offset":{"type":"integer","minimum":0}}),vec!["compositionId"],vec!["composition-inspect"],json!({"type":"object"}),vec!["Existing scoped composition"],vec![],"none"),
        ("timeline.groupEdit","Create, rename, move native layer membership, or remove only an organizational timeline container. No render stack, timing, layer deletion, parenting or transforms change. New IDs begin timeline-group-. Null groupId detaches selected members.",json!({"compositionId":id,"edit":{"oneOf":[object(json!({"action":{"const":"create"},"id":id,"name":name,"layerIds":{"type":"array","maxItems":256,"items":id}}),&["action","id","name"]),object(json!({"action":{"const":"rename"},"id":id,"name":name}),&["action","id","name"]),object(json!({"action":{"const":"move"},"layerIds":{"type":"array","minItems":1,"maxItems":256,"items":id},"groupId":{"type":["string","null"],"maxLength":128}}),&["action","layerIds","groupId"]),object(json!({"action":{"const":"remove"},"id":id}),&["action","id"])]}}),vec!["compositionId","edit"],vec!["composition-update"],prepared.clone(),vec!["Existing granted composition","Unique existing native layer IDs"],vec!["Metadata-only scratch group edit"],"One labeled host-approved action"),
        ("layer.inspect","Inspect scoped text, shape, mask, stacking, native 3D source recipe, transforms, camera, complete authored light settings/defaults and applicable controls, direct-shadow pass status and material metadata",json!({"compositionId":id,"layerId":id}),vec!["compositionId","layerId"],vec!["composition-inspect"],layer,vec!["Existing scoped layer"],vec![],"none"),
        ("layer.rename","Prepare a stable-ID layer rename",json!({"compositionId":id,"layerId":id,"name":name}),vec!["compositionId","layerId","name"],vec!["layer-rename"],prepared.clone(),vec!["Existing granted layer"],vec!["Scratch edit only"],"One labeled host-approved action"),
        ("composition.create","Prepare an empty composition without changing selection",json!({"id":id,"name":name,"width":dimension,"height":dimension,"fps":fps,"duration":time}),vec!["id","name","width","height","fps","duration"],vec!["composition-create"],prepared.clone(),vec!["New globally unique ID","Composition and canvas capacity"],vec!["Scratch composition creation and feature admission"],"One labeled host-approved action"),
        ("composition.update","Prepare selected composition settings. A same-aspect resolution change preserves 3D framing by scaling pixel focal lengths and principal offsets; world transforms and 2D layer coordinates are unchanged. Aspect changes retain legacy reframing.",json!({"compositionId":id,"patch":object(json!({"name":name,"width":dimension,"height":dimension,"fps":fps,"duration":time}),&[])}),vec!["compositionId","patch"],vec!["composition-update"],prepared.clone(),vec!["Existing granted composition","Existing keys and timing remain valid"],vec!["Scratch settings edit only"],"One labeled host-approved action"),
        ("geometry.layerShape","Prepare layer-local primitive or cubic geometry",json!({"compositionId":id,"layerId":id,"shape":nullable_shape}),vec!["compositionId","layerId","shape"],vec!["layer-geometry"],prepared.clone(),vec!["Granted solid layer without native vector-path source","Valid geometry"],vec!["Scratch layer shape and feature admission"],"One labeled host-approved action"),
        ("geometry.maskShape","Prepare geometry for one stable-ID mask",json!({"compositionId":id,"layerId":id,"maskId":id,"shape":shape}),vec!["compositionId","layerId","maskId","shape"],vec!["layer-geometry"],prepared.clone(),vec!["Existing stable mask ID","Animated path topology remains compatible"],vec!["Scratch mask geometry only; tracks preserved"],"One labeled host-approved action"),
        ("text.content","Prepare text content while preserving typography and other instances",json!({"compositionId":id,"layerId":id,"content":{"type":"string","maxLength":16384,"description":"At most 16,384 UTF-8 bytes; actual glyph bounds must fit existing text source limits"}}),vec!["compositionId","layerId","content"],vec!["layer-text-content","owned-text-assets"],prepared.clone(),vec!["Editable text with readable original font","Host-authorized canonical asset root","Project asset capacity"],vec!["Creates a bounded immutable outline in host asset root","Scratch source fork; no shared asset changes","Generated files retained for history/save; filesystem creation is not document-undoable"],"Document edit is undoable; owned outline remains available for redo"),
    ] {
        entries.push(json!({"id":cap,"version":1,"description":description,"parameters":object(properties,&required),"result":result,"permissions":permissions,
            "preconditions":preconditions.into_iter().chain(["Current session and expected revision"]).collect::<Vec<_>>(),"sideEffects":side_effects,"undo":undo,
            "units":"2D canvas pixels: origin top-left, x right and y down; position locates the source-local anchor (default 0,0); positive rotation clockwise; rational seconds and exact frame indices; source-local glyph/shape coordinates",
            "errors":["PROTOCOL_VERSION","SESSION_CONFLICT","REVISION_CONFLICT","PERMISSION_DENIED","CANCELLED","UNKNOWN_CAPABILITY","INVALID_ARGUMENTS","MISSING_OBJECT","INVALID_VALUE","INVALID_TEXT","TEXT_ASSET_IO","TEXT_ASSET_CONFLICT","LIMIT_EXCEEDED","UNSUPPORTED_PROPERTY"],
            "validationErrors":"Existing Rust command/document validation codes propagate unchanged"}));
    }
    let binding = object(
        json!({"compositionId":id,"nameLayerId":id,"titleLayerId":id,"backgroundLayerId":id,"masks":{"type":"array","maxItems":8,"description":"Explicit mask ownership references from inspected layers, not a list of layers affected visually by a mask","items":object(json!({"layerId":{"type":"string","description":"Actual owning layer ID whose layer.inspect masks array contains this mask; never choose an empty-mask layer"},"maskId":{"type":"string","description":"Stable mask ID in that exact owner's masks array"}}),&["layerId","maskId"])},"frame":{"type":"integer","minimum":0}}),
        &[
            "compositionId",
            "nameLayerId",
            "titleLayerId",
            "backgroundLayerId",
            "masks",
            "frame",
        ],
    );
    let production_input = object(
        json!({"binding":binding,"variations":{"type":"array","minItems":1,"maxItems":3,"items":object(json!({"name":{"type":"string","minLength":1,"maxLength":1024},"title":{"type":"string","minLength":1,"maxLength":1024}}),&["name","title"])}}),
        &["binding", "variations"],
    );
    for (cap,description,parameters,result,permissions,effects,undo) in [
        ("composition.duplicate","Duplicate a scoped 2D composition with fresh layer IDs, remapped parenting/mattes and shared source assets",object(json!({"compositionId":id,"id":id,"name":name}),&["compositionId","id","name"]),prepared.clone(),"composition-create + source read",vec!["Private composition/layer copies; source assets stay shared"],"One journal / host approval"),
        ("text.bounds","Measure actual portable outlined text ink at a composition frame; unmasked geometry, not visible-pixel bounds",object(json!({"compositionId":id,"layerId":id,"frame":{"type":"integer","minimum":0}}),&["compositionId","layerId","frame"]),object(json!({"sessionId":revision,"revision":revision,"previewId":revision,"compositionId":id,"layerId":id,"frame":{"type":"integer"},"boundsFormat":{"const":"xywh"},"sourceInkBounds":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"number"},"description":"[x, y, width, height] in source-local pixels"},"compositionInkBounds":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"number"},"description":"[x, y, width, height] in composition pixels; NOT corner coordinates"},"sourceSize":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"space":{"type":"string"},"fontSize":{"type":"number"}}),&["sessionId","revision","compositionId","layerId","frame","sourceInkBounds","compositionInkBounds","sourceSize","space","fontSize"]),"composition-read",vec!["Read bounded existing outline bytes; no font-size estimation"],"none"),
        ("production.lowerThird","Prepare one to three adaptive name/title variations on a supported 2D lower-third template. Select text/background/mask roles from inspection. Preserves font size/height/margins; refuses conflicts. Native geometric checks are not GPU/vision acceptance.",production_input,prepared.clone(),"scoped-lower-third + composition-create + explicit text-asset writes",vec!["Four validated semantic commands per variation in private scratch; at most twelve", "Up to six portable outline files retained for history", "Every authored frame checked, at most 240", "Source composition and text assets unchanged"],"One atomic labeled host approval; file creation separately controlled")
    ] {entries.push(json!({"id":cap,"version":1,"description":description,"parameters":parameters,"result":result,"permissions":match cap {"composition.duplicate"=>vec!["composition-create","composition-inspect"],"text.bounds"=>vec!["composition-inspect"],_=>vec!["lower-third-production","composition-create","owned-text-assets"]},"permissionSummary":permissions,"preconditions":["Current session/revision and scoped grant","Supported 2D ownership and geometry; canonical host text root for production","Fresh duplicate IDs; one to three variations for production"],"sideEffects":effects,"undo":undo,"units":"Source-local and composition pixels; authored frame indices","errors":["PERMISSION_DENIED","MISSING_OBJECT","INVALID_ARGUMENTS","INVALID_TEXT","UNSUPPORTED_PROPERTY","DESIGN_CONFLICT","LIMIT_EXCEEDED","TEXT_ASSET_IO","REVISION_CONFLICT","SESSION_CONFLICT","CANCELLED","TIME_OUT_OF_RANGE"]}));}
    let critique = object(
        json!({"compositionId":id,"finding":{"enum":["none","clipping","overlap","animation","uncertain"]},"evidence":{"type":"string"}}),
        &["compositionId", "finding", "evidence"],
    );
    let review_result = object(
        json!({"previewId":revision,"reviewed":{"const":true},"nativeClear":{"type":"boolean"},"visionIsAdvisory":{"const":true},"humanReviewRequired":{"const":true},"model":{"const":"llava:latest"},"cases":{"type":"array","minItems":1,"maxItems":3,"items":object(json!({"compositionId":id,"vision":critique,"nativeIssues":{"type":"array","items":{"type":"object"}}}),&["compositionId","vision","nativeIssues"])},"frameEvidence":{"type":"array","minItems":1,"maxItems":3,"items":object(json!({"compositionId":id,"referenceCrop":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer"}},"detailCrop":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer"}},"holdFrame":{"type":"integer"},"pngSha256":{"type":"array","minItems":2,"maxItems":6,"items":{"type":"string","pattern":"^[0-9a-f]{64}$"}}}),&["compositionId","pngSha256"])}}),
        &[
            "previewId",
            "reviewed",
            "nativeClear",
            "visionIsAdvisory",
            "humanReviewRequired",
            "model",
            "cases",
            "frameEvidence",
        ],
    );
    for (id,description,parameters,side_effects) in [
        ("production.review","Review all created variations at representative native GPU frames with the enrolled local vision model; native measurements remain authoritative, vision critiques advisory",object(json!({}),&[]),vec!["Bounded off-thread native GPU readback and local inference","Exact latest-preview review evidence; no project mutation"]),
        ("production.correctMasks","Correct only native-measured right-edge text-mask clipping in an exact created variation; preserves font size, graphic height and animation timing; re-review required",object(json!({"compositionId":id}),&["compositionId"]),vec!["One validated repair command appended to the same scratch journal","Old review evidence invalidated"])
    ] {entries.push(json!({"id":id,"version":1,"description":description,"parameters":parameters,"result":if id=="production.review"{review_result.clone()}else{prepared.clone()},"permissions":["lower-third-production"],"preconditions":["Exact current production scratch journal","Host-scoped production permission","Vision review requires enrolled offline runtime; correction requires native measurable clipping"],"sideEffects":side_effects,"undo":"Review none; correction shares one approved task undo","errors":["VISUAL_REVIEW_REQUIRED","NATIVE_CORRECTION_REQUIRED","PERMISSION_DENIED","DESIGN_CONFLICT","REVISION_CONFLICT","SESSION_CONFLICT","NO_TRANSACTION","LIMIT_EXCEEDED","CANCELLED"]}));}
    entries.extend(super::creative_schemas::entries(&prepared));
    entries.push(super::creative_python::schema());
    entries.extend(super::project_inspection::entries());
    entries.push(super::revision_delta::entry());
    entries.push(super::construction_snapshot::schema());
    entries.extend(super::folder_organization::schemas(&prepared));
    let mut scratch_summary = summary;
    scratch_summary["properties"]["previewId"] = revision.clone();
    scratch_summary["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("previewId"));
    json!({"version":1,"coverage":"Scoped composition, text and geometry tools; owner-thread live queue and immutable scratch previews; no model or external transport",
        "envelope":object(json!({"version":{"const":1},"sessionId":revision,"expectedRevision":revision,"capability":{"enum":entries.iter().map(|e|e["id"].clone()).collect::<Vec<_>>()},"arguments":{"type":"object"}}),&["version","sessionId","expectedRevision","capability","arguments"]),
        "unknownCapabilityError":"UNKNOWN_CAPABILITY","capabilities":entries,"limits":{"argumentBytes":65536,"inspectionBytes":1048576,"textPreparationsPerGrant":8,"outlineBytes":4194304,"journalCommands":64,"newCompositionHostCommandMaximum":128,"textPreparationsWithProductionGrant":18,"productionBatchesPerJournal":1},
        "commit":{"exposure":"host-only exact-preview approval","result":revision,"errors":["SESSION_CONFLICT","REVISION_CONFLICT","PERMISSION_DENIED","CANCELLED","NO_TRANSACTION","INVALID_VALUE"]},
        "journal":{"extend":"Registered Invocation evaluated against exact pending scratch state; success rotates preview ID and accumulates validated commands; failure preserves previous journal","preconditions":["Current session/revision and grant","Exact pending preview ID","Within the current host-admitted journal command budget (default64)"],"sideEffects":["State-changing extensions supersede the old preview; idempotent text updates retain the current preview and evidence","Host approval commits accumulated commands as one undo action"],"errors":["NO_TRANSACTION","SESSION_CONFLICT","REVISION_CONFLICT","PERMISSION_DENIED","CANCELLED","LIMIT_EXCEEDED"],"undo":"One atomic labeled host-approved task"},
        "scratch":{"inspectResult":scratch_summary,"layerInspectResult":scratch_layer,"preview":"Opaque composition/frame-bound resident GPU render handle with origin session/revision/preview ID; no filesystem export or CPU fallback","preconditions":["Current exact pending preview","Original grant and scope","Cancellation not requested"],"errors":["NO_TRANSACTION","SESSION_CONFLICT","REVISION_CONFLICT","PERMISSION_DENIED","CANCELLED","TIME_OUT_OF_RANGE","INVALID_ARGUMENTS"],"sideEffects":["Preview may allocate resident GPU resources"],"undo":"none"}})
}
