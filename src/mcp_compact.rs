//! Opt-in compact discovery presentation for small-context local clients.
//! All commands still execute through the same native owner and grant.
use serde_json::{json,Value};
const DISCOVERY_LIMIT:usize=24*1024;
fn size(value:&Value)->usize{serde_json::to_vec(value).map_or(usize::MAX,|b|b.len())}
fn err(message:&str)->crate::Error{crate::error("INVALID_ARGUMENTS","discovery",message)}
fn bounded(value:Value)->crate::Result<Value>{if size(&value)>DISCOVERY_LIMIT{Err(err("Selected discovery is too large; request fewer operation kinds or one workflow action/node at a time."))}else{Ok(value)}}
pub(super)fn tools(tools:&mut [Value],native:&Value){
 for tool in tools{
  let name=tool["name"].as_str().unwrap_or("").to_owned();
  if name=="aetherflow.session"{tool["description"]=json!("Current authorized session and revision; assets omitted by default. Request an explicit assetOffset and assetLimit (1–8) for a bounded exact asset page.");tool["inputSchema"]=super::object_schema(json!({"assetOffset":{"type":"integer","minimum":0},"assetLimit":{"type":"integer","minimum":1,"maximum":8}}),&[]);continue}
  if name=="aetherflow.capabilities"{tool["description"]=json!("List authorized capability names, or request one exact native contract by name. For creative.edit use creative.operations with selected kinds.");tool["inputSchema"]=super::object_schema(json!({"name":{"type":"string","maxLength":128}}),&[]);continue}
  if !native["capabilities"].as_array().into_iter().flatten().any(|t|t["id"]==name){continue}
  if name=="creative.edit"{
   let kinds=tool["inputSchema"]["properties"]["arguments"]["properties"]["operation"]["oneOf"].as_array().into_iter().flatten().filter_map(|v|v["properties"]["kind"]["const"].as_str().map(str::to_owned)).collect::<Vec<_>>();
   tool["description"]=json!("Prepare native editable scratch. Discover exact required fields via creative.operations for selected kinds; render and commit through native tools. Native validation rejects unsupported fields or scope.");
   tool["inputSchema"]["properties"]["arguments"]=super::object_schema(json!({"compositionId":{"type":"string"},"operation":{"type":"object","required":["kind"],"properties":{"kind":{"enum":kinds}},"description":"Exact selected native operation fields from creative.operations; native validation is authoritative."}}),&["compositionId","operation"]);
  }else if name=="creative.operations"{
   tool["description"]=json!("List operation kinds or fetch exact selected native schemas. For workflowEdit select workflowActions and workflowNodeKinds separately; all names are catalog-derived.");
   let args=&mut tool["inputSchema"]["properties"]["arguments"]["properties"];
   args["workflowActions"]=json!({"type":"array","maxItems":4,"items":{"type":"string"}});
   args["workflowNodeKinds"]=json!({"type":"array","maxItems":4,"items":{"type":"string"}});
  }else if size(&tool["inputSchema"])>1600{
   tool["description"]=json!(format!("{}: request its exact native contract via aetherflow.capabilities name before calling. Native validation is authoritative.",name));
   tool["inputSchema"]["properties"]["arguments"]=json!({"type":"object","description":"Native arguments from the exact capability contract."});
  }
 }
}
pub(super)fn session(mut context:Value,offset:usize,limit:usize)->crate::Result<Value>{
 if limit>8||offset>1_000_000||(limit==0&&offset!=0){return Err(err("Request an explicit asset page of one to eight entries."))}
 if let Some(assets)=context.as_object_mut().and_then(|o|o.remove("assets")){
  let assets=assets.as_array().ok_or_else(||err("Native asset inventory unavailable."))?;
  let count=assets.len();if offset>count{return Err(err("Asset page starts beyond the native inventory."))}
  let page=assets.iter().skip(offset).take(limit).cloned().collect::<Vec<_>>();let next=offset+page.len();
  context["assets"]=json!(page);context["assetPage"]=json!({"total":count,"offset":offset,"returned":next-offset,"nextOffset":if next<count{Some(next)}else{None},"complete":offset==0&&next==count,"guidance":"Assets omitted or paged only for this compact response. Request an explicit assetLimit up to 8."});
 }
 bounded(context)
}
pub(super)fn capabilities(native:&Value,name:Option<&str>)->crate::Result<Value>{
 let all=native["capabilities"].as_array().ok_or_else(||err("Native capability discovery unavailable."))?;
 if let Some(name)=name{
  let entry=all.iter().find(|v|v["id"]==name).ok_or_else(||err("Capability not authorized in this session."))?;
  if name=="creative.edit"{return Err(err("Use creative.operations with selected operation kinds for the exact edit schema."))}
  return bounded(json!({"capabilities":[entry],"compact":true}));
 }
 bounded(json!({"capabilities":all.iter().map(|v|json!({"id":v["id"],"readOnly":v["sideEffects"].as_array().is_some_and(Vec::is_empty)})).collect::<Vec<_>>(),"compact":true,"guidance":"Use name to request an exact native contract. Select operation kinds via creative.operations for creative.edit."}))
}
#[derive(Default)]pub(super)struct Select{actions:Vec<String>,nodes:Vec<String>}
impl Select{
 pub(super)fn take(args:&mut Value)->crate::Result<Self>{
  let obj=args.as_object_mut().ok_or_else(||err("Expected native operation discovery arguments."))?;
  let mut parse=|key:&str|->crate::Result<Vec<String>>{let Some(value)=obj.remove(key)else{return Ok(vec![])};let names:Vec<String>=serde_json::from_value(value).map_err(|_|err("Select exact catalog names."))?;if names.len()>4||names.iter().any(|n|n.is_empty()||n.len()>128){return Err(err("Choose up to four exact catalog names."))}Ok(names)};
  Ok(Self{actions:parse("workflowActions")?,nodes:parse("workflowNodeKinds")?})
 }
}
fn workflow_action_rows(schema:&Value)->Option<&Vec<Value>>{schema["properties"]["edit"]["properties"]["actions"]["items"]["oneOf"].as_array()}
fn project_workflow(schema:&mut Value,selected:&Select,action_names:&mut Vec<Value>)->crate::Result<()>{
 if schema["properties"]["kind"]["const"]=="workflowEdit"{
  let rows=workflow_action_rows(schema).ok_or_else(||err("Native workflow schema unavailable."))?;
  if action_names.is_empty(){*action_names=rows.iter().map(|v|v["properties"]["action"]["const"].clone()).collect();}
  let chosen=rows.iter().filter(|v|selected.actions.iter().any(|s|v["properties"]["action"]["const"]==s.as_str())).cloned().collect::<Vec<_>>();
  if selected.actions.iter().any(|s|!chosen.iter().any(|v|v["properties"]["action"]["const"]==s.as_str())){return Err(err("Unknown workflow action; use the exact action catalog."))}
  // Partial discovery is explicit. Never present an empty union as a legal
  // schema or suggest the selected action list is a runtime restriction.
  let items=&mut schema["properties"]["edit"]["properties"]["actions"]["items"];
  if chosen.is_empty(){*items=json!({"description":"Action schemas intentionally omitted; select workflowActions from workflowActionKinds."});}else{*items=json!({"oneOf":chosen});}
 }else if schema["properties"]["kind"]["const"]=="batch"{if let Some(rows)=schema["properties"]["operations"]["items"]["oneOf"].as_array_mut(){for row in rows{project_workflow(row,selected,action_names)?}}}
 Ok(())
}
pub(super)fn operations(mut value:Value,selection:Select)->crate::Result<Value>{
 let has_workflow=value["selectedKinds"].as_array().is_some_and(|v|v.iter().any(|k|k=="workflowEdit"));
 if !has_workflow&&(!selection.actions.is_empty()||!selection.nodes.is_empty()){return Err(err("Select workflowEdit with workflow action/node selectors."))}
 let kinds=value["available"].as_array().into_iter().flatten().map(|r|r["kind"].clone()).collect::<Vec<_>>();
 let mut out=json!({"format":value["format"],"selectedKinds":value["selectedKinds"],"availableKinds":kinds,"compact":true,"guidance":"Select exact native kinds. Workflow action schemas are shown only when requested; node details are shown only for selected node kinds. Native grant and validation remain authoritative."});
 if let Some(s)=value.get_mut("operationSchema"){
  let mut action_names=Vec::new();if let Some(rows)=s["oneOf"].as_array_mut(){for row in rows{project_workflow(row,&selection,&mut action_names)?}}
  out["operationSchema"]=s.clone();if !action_names.is_empty(){out["workflowActionKinds"]=json!(action_names);out["workflowActionsSelected"]=json!(selection.actions);}
 }
 if let Some(catalog)=value["workflowNodeCatalog"].as_array(){
  out["workflowNodeKinds"]=json!(catalog.iter().map(|r|r["kind"].clone()).collect::<Vec<_>>());
  let selected=catalog.iter().filter(|r|selection.nodes.iter().any(|s|r["kind"]==s.as_str())).cloned().collect::<Vec<_>>();
  if selection.nodes.iter().any(|s|!selected.iter().any(|r|r["kind"]==s.as_str())){return Err(err("Unknown workflow node; use the exact node catalog."))}
  if !selected.is_empty(){out["workflowNodeCatalog"]=json!(selected);}
 }
 if let Some(v)=value.get("selectionGuidance"){out["selectionGuidance"]=v.clone();}
 if let Some(v)=value.get("native2DPropertyValueSchemas"){out["native2DPropertyValueSchemas"]=v.clone();}
 bounded(out)
}
