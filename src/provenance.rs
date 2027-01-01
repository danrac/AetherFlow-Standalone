//! Render-to-project links. Metadata is a locator, never executable content.
use crate::{document::Document, error, Result};
use serde::{Deserialize, Serialize};
use std::{io::Read, path::{Path, PathBuf}};
pub const EXT: &str = "org.aetherflow.render-origin";
pub const PNG_KEY: &str = "AetherFlow.Project";
pub const PNG_XMP_KEY: &str = "XML:com.adobe.xmp";
pub const EXR_XMP_KEY: &str = "AetherFlow.Project.XML";
pub const SEQUENCE_XMP: &str = "RenderOrigin.xmp";
pub const XMP_NAMESPACE: &str = "urn:aetherflow:render-origin:2";
const RDF_NAMESPACE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const LEGACY_LIMIT: usize = 8192;
const XML_LIMIT: usize = 32768;
const FORMAT: &str = "aetherflow.render-origin";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Details {
    pub document_id: String,
    pub composition_name: String,
    pub saved_sha256: String,
    pub generated_unix_ms: u64,
    pub app_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_frame: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_frame: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub format: String,
    // Preserve exact v1 JSON for previous readers; identity-rich detail is in
    // the v2 XML packet and the private immutable export snapshot.
    pub version: u32,
    pub project_path: String,
    pub composition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Details>,
}
fn fail(message: impl AsRef<str>) -> crate::Error {
    error("RENDER_METADATA", "project link", message.as_ref())
}
fn id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 &&
        value.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn visible_text(value: &str, bound: usize) -> bool {
    value.len() <= bound && !value.chars().any(char::is_control)
}
fn unique_document_id(value: &str) -> bool {
    value.strip_prefix("project-").is_some_and(|v| uuid::Uuid::parse_str(v).is_ok())
}
fn escape(value:&str)->String {
    let mut result=String::new();
    for c in value.chars() {
        match c {
            '&'=>result.push_str("&amp;"),'<'=>result.push_str("&lt;"),'>'=>result.push_str("&gt;"),
            '"'=>result.push_str("&quot;"),'\''=>result.push_str("&apos;"),
            c if !c.is_ascii()=>result.push_str(&format!("&#x{:X};",c as u32)),
            c=>result.push(c),
        }
    }
    result
}
fn ascii_json(serialized:String)->String {
    let mut output=String::new();
    for c in serialized.chars() {
        if c.is_ascii(){output.push(c);}
        else {
            let mut units=[0u16;2];
            for u in c.encode_utf16(&mut units){output.push_str(&format!("\\u{u:04x}"));}
        }
    }
    output
}

impl Origin {
    pub fn validate(&self) -> Result<()> {
        if self.format != FORMAT || self.version != 1
            || !visible_text(&self.project_path,4096)
            || !Path::new(&self.project_path).is_absolute()
            || !id(&self.composition)
        {
            return Err(fail("Unsupported or invalid project locator"));
        }
        if let Some(d) = &self.details {
            let range = match (d.first_frame,d.last_frame) {
                (None,None)=>true,
                (Some(first),Some(last))=>first>=0 && last>=first,
                _=>false,
            };
            if !id(&d.document_id) || !visible_text(&d.composition_name,1024)
                || d.saved_sha256.len()!=64 || !d.saved_sha256.bytes().all(|b| b.is_ascii_hexdigit())
                || !visible_text(&d.app_version,128) || !range {
                return Err(fail("Invalid versioned render identity"));
            }
        }
        Ok(())
    }
    pub fn legacy_json(&self) -> Result<String> {
        self.validate()?;
        let text=serde_json::to_string(&serde_json::json!({
            "format":self.format,"version":self.version,
            "project_path":self.project_path,"composition":self.composition,
        })).map(ascii_json).map_err(|e| fail(e.to_string()))?;
        if text.len()>LEGACY_LIMIT {return Err(fail("Legacy project locator exceeds metadata limit"));}
        Ok(text)
    }
    pub fn xml(&self) -> Result<Option<String>> {
        self.validate()?;
        let Some(d)=&self.details else {return Ok(None)};
        let mut payload=String::new();
        for (key,value) in [
            ("Version","2".to_string()),("ProjectPath",self.project_path.clone()),
            ("DocumentId",d.document_id.clone()),("CompositionId",self.composition.clone()),
            ("CompositionName",d.composition_name.clone()),("SavedSHA256",d.saved_sha256.clone()),
            ("GeneratedUnixMilliseconds",d.generated_unix_ms.to_string()),("AppVersion",d.app_version.clone()),
        ] {
            payload.push_str(&format!("<af:{key}>{}</af:{key}>",escape(&value)));
        }
        if let (Some(a),Some(b))=(d.first_frame,d.last_frame) {
            payload.push_str(&format!("<af:FirstFrame>{a}</af:FirstFrame><af:LastFrame>{b}</af:LastFrame>"));
        }
        let xml=format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="{RDF_NAMESPACE}"><rdf:Description rdf:about="" xmlns:af="{XMP_NAMESPACE}">{payload}</rdf:Description></rdf:RDF></x:xmpmeta>"#);
        if xml.len()>XML_LIMIT {return Err(fail("Project XML exceeds metadata limit"));}
        Ok(Some(xml))
    }
    pub fn from_xml(text: &str) -> Result<Self> {
        if text.len()>XML_LIMIT || text.contains("<!DOCTYPE") || text.contains("<!ENTITY") {
            return Err(fail("Invalid or oversized project XML"));
        }
        let tree=roxmltree::Document::parse(text).map_err(|e|fail(e.to_string()))?;
        let descriptions:Vec<_>=tree.descendants().filter(|n|n.has_tag_name((RDF_NAMESPACE,"Description"))
            && n.children().any(|c|c.is_element()&&c.tag_name().namespace()==Some(XMP_NAMESPACE))).collect();
        if descriptions.len()!=1 {return Err(fail("Expected one AetherFlow XML locator"));}
        let description=descriptions[0];
        let get=|name:&str|->Result<Option<String>>{
            let mut entries=description.children().filter(|n|n.has_tag_name((XMP_NAMESPACE,name)));
            let Some(entry)=entries.next() else{return Ok(None)};
            if entries.next().is_some() || entry.children().any(|n|n.is_element()) || entry.attributes().len()>0 {
                return Err(fail("Duplicate or nested render metadata field"));
            }
            Ok(Some(entry.text().unwrap_or("").into()))
        };
        let required=|name:&str|->Result<String>{get(name)?.ok_or_else(||fail(format!("Missing render metadata field {name}")))};
        if required("Version")?!="2" {return Err(fail("Unsupported render XML version"));}
        let parse_frame=|name:&str|->Result<Option<i64>>{get(name)?.map(|v| v.parse::<i64>().map_err(|_|fail("Invalid frame"))).transpose()};
        let origin=Origin {
            format:FORMAT.into(),version:1,project_path:required("ProjectPath")?,composition:required("CompositionId")?,
            details:Some(Details{
                document_id:required("DocumentId")?,composition_name:required("CompositionName")?,
                saved_sha256:required("SavedSHA256")?,
                generated_unix_ms:required("GeneratedUnixMilliseconds")?.parse().map_err(|_|fail("Invalid render timestamp"))?,
                app_version:required("AppVersion")?,first_frame:parse_frame("FirstFrame")?,last_frame:parse_frame("LastFrame")?,
            }),
        };
        origin.validate()?;
        Ok(origin)
    }

    pub fn same_legacy(&self, other:&Self)->bool {
        self.format==other.format && self.version==other.version &&
            self.project_path==other.project_path && self.composition==other.composition
    }
}
/// Attach only a real saved source, not an unsaved suggestion or an unrelated
/// file left at the editor's default path. The hash is of the saved bytes, not
/// of the in-memory drawing; it is never a claim that unsaved edits were saved.
pub fn attach(doc: &mut Document, path: &Path, enabled: bool) {
    doc.extensions.remove(EXT);
    if !enabled || !path.is_file() {return;}
    let result=(||->Result<Origin>{
        let canonical=path.canonicalize().map_err(|e|fail(e.to_string()))?;
        let bytes=crate::storage::read_bounded(&canonical)?;
        let saved=crate::storage::parse_project(&bytes)?;
        let comp=doc.composition();
        if saved.document_id!=doc.document_id || !saved.compositions.iter().any(|c|c.id==comp.id){
            return Err(fail("The rendered composition has no matching saved source"));
        }
        let path=canonical.to_str().ok_or_else(||fail("Non-Unicode saved path"))?;
        let origin=Origin {
            format:FORMAT.into(),version:1,project_path:path.into(),composition:comp.id.clone(),
            details:Some(Details{
                document_id:doc.document_id.clone(),
                composition_name:comp.name.clone(),
                saved_sha256:crate::creative_knowledge::content_sha256(&bytes),
                generated_unix_ms:std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default().as_millis().min(u64::MAX as u128) as u64,
                app_version:include_str!("../APP_VERSION").trim().into(),
                first_frame:None,last_frame:None,
            }),
        };
        origin.validate()?;
        origin.xml()?;
        origin.legacy_json()?;
        Ok(origin)
    })();
    if let Ok(origin)=result { doc.extensions.insert(EXT.into(),serde_json::to_value(origin).unwrap()); }
}
pub fn get(doc: &Document) -> Option<Origin> {
    let origin: Origin = serde_json::from_value(doc.extensions.get(EXT)?.clone()).ok()?;
    origin.validate().ok()?;
    Some(origin)
}
pub fn update_range(doc:&mut Document,first:i64,last:i64) {
    if let Some(mut origin)=get(doc) {
        if let Some(details)=&mut origin.details {
            details.first_frame=Some(first);
            details.last_frame=Some(last);
            details.generated_unix_ms=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default().as_millis().min(u64::MAX as u128) as u64;
        }
        if origin.validate().is_ok(){
            doc.extensions.insert(EXT.into(),serde_json::to_value(origin).unwrap());
        }
    }
}
pub fn supported_render(path:&Path)->bool {
    path.extension().and_then(|e|e.to_str()).is_some_and(|e|
        ["png","tif","tiff","exr","mov","mp4","m4v"].iter().any(|v|e.eq_ignore_ascii_case(v)))
}
pub fn sidecar_path(movie:&Path)->PathBuf{
    let mut name=movie.as_os_str().to_os_string();
    name.push(".aetherflow-origin.xmp");
    PathBuf::from(name)
}
pub fn read_xml_file(path:&Path)->Result<String>{
    if !std::fs::symlink_metadata(path).map_err(|e|fail(e.to_string()))?.is_file(){
        return Err(fail("XML sidecar is not a regular file"));
    }
    let file=std::fs::File::open(path).map_err(|e|fail(e.to_string()))?;
    let mut bytes=Vec::new();
    file.take((XML_LIMIT+1) as u64).read_to_end(&mut bytes).map_err(|e|fail(e.to_string()))?;
    if bytes.len()>XML_LIMIT{return Err(fail("Project XML exceeds metadata limit"));}
    String::from_utf8(bytes).map_err(|e|fail(e.to_string()))
}
fn parse_legacy(text:&str)->Result<Origin> {
    if text.len()>LEGACY_LIMIT{return Err(fail("Project link exceeds metadata limit"));}
    let origin:Origin=serde_json::from_str(text).map_err(|e|fail(e.to_string()))?;
    origin.validate()?;
    Ok(origin)
}
fn reconcile(xml:Option<String>, legacy:Option<String>)->Result<Origin>{
    if let Some(xml)=xml {
        let origin=Origin::from_xml(&xml)?;
        if let Some(legacy)=legacy {
            if !origin.same_legacy(&parse_legacy(&legacy)?) {return Err(fail("Conflicting render locators"));}
        }
        Ok(origin)
    } else {parse_legacy(&legacy.ok_or_else(||fail("No AetherFlow project link in this render"))?)}
}
pub fn from_render(path: &Path) -> Result<Origin> {
    if !supported_render(path){return Err(fail("Unsupported render metadata format"));}
    let extension=path.extension().and_then(|s|s.to_str()).unwrap_or("").to_lowercase();
    if extension=="png" {
        let file=std::fs::File::open(path).map_err(|e|fail(e.to_string()))?;
        let mut decoder=png::Decoder::new(std::io::BufReader::new(file));
        decoder.set_limits(png::Limits{bytes:8*1024*1024});
        let reader=decoder.read_info().map_err(|e|fail(e.to_string()))?;
        let find=|key:&str|->Result<Option<String>>{
            let mut found=reader.info().utf8_text.iter().filter(|c|c.keyword==key);
            let Some(chunk)=found.next() else{return Ok(None)};
            if found.next().is_some(){return Err(fail("Duplicate render metadata chunk"));}
            let mut chunk=chunk.clone();
            chunk.decompress_text_with_limit(XML_LIMIT).map_err(|e|fail(e.to_string()))?;
            let text=chunk.get_text().map_err(|e|fail(e.to_string()))?;
            if text.len()>XML_LIMIT{return Err(fail("Render metadata exceeds limit"));}
            Ok(Some(text))
        };
        reconcile(find(PNG_XMP_KEY)?,find(PNG_KEY)?)
    } else if matches!(extension.as_str(),"tif"|"tiff") {
        use tiff::{decoder::{Decoder,Limits},tags::Tag};
        let file=std::fs::File::open(path).map_err(|e|fail(e.to_string()))?;
        let mut limits=Limits::default();limits.ifd_value_size=XML_LIMIT;limits.decoding_buffer_size=XML_LIMIT;
        let mut decoder=Decoder::new(std::io::BufReader::new(file)).map_err(|e|fail(e.to_string()))?.with_limits(limits);
        if decoder.more_images(){return Err(fail("Multiple TIFF directories are not supported for project locators"));}
        let xml=decoder.find_tag(Tag::Unknown(700)).map_err(|e|fail(e.to_string()))?.map(|v|{
            let bytes=v.into_u8_vec().map_err(|e|fail(e.to_string()))?;
            if bytes.len()>XML_LIMIT{return Err(fail("TIFF XML exceeds limit"));}
            String::from_utf8(bytes).map_err(|e|fail(e.to_string()))
        }).transpose()?;
        let legacy=decoder.find_tag(Tag::ImageDescription).map_err(|e|fail(e.to_string()))?
            .map(|v|v.into_string().map_err(|e|fail(e.to_string()))).transpose()?
            .and_then(|s|s.strip_prefix("AetherFlow.Project:").map(str::to_owned));
        reconcile(xml,legacy)
    } else if extension=="exr" {
        // Read only the initial bounded header; never decode pixel data to
        // answer a source-link command.
        let file=std::fs::File::open(path).map_err(|e|fail(e.to_string()))?;
        let meta=exr::meta::MetaData::read_from_unbuffered(file.take(8*1024*1024),false).map_err(|e|fail(e.to_string()))?;
        let find=|key:&str|->Result<Option<String>>{
            let mut found=meta.headers.iter().filter_map(|h|h.own_attributes.other.get(&exr::prelude::Text::from(key)));
            let Some(value)=found.next() else{return Ok(None)};
            if found.next().is_some(){return Err(fail("Multiple EXR render locators"));}
            match value {
                exr::meta::attribute::AttributeValue::Text(t)=>Ok(Some(t.to_string())),
                _=>Err(fail("Invalid EXR render locator")),
            }
        };
        reconcile(find(EXR_XMP_KEY)?,find(PNG_KEY)?)
    } else {
        let sidecar=sidecar_path(path);
        let output=crate::media::run_helper(&["project-origin".into(),path.display().to_string()]);
        let text=match output {
            Ok(bytes)=>String::from_utf8(bytes).map_err(|e|fail(e.to_string()))?,
            Err(_) if sidecar.is_file()=>return Origin::from_xml(&read_xml_file(&sidecar)?),
            Err(e)=>return Err(e),
        };
        if text.trim_start().starts_with('<') {
            let embedded=Origin::from_xml(&text)?;
            if sidecar.is_file() && Origin::from_xml(&read_xml_file(&sidecar)?)?!=embedded {
                return Err(fail("Movie XML and fallback sidecar disagree"));
            }
            return Ok(embedded);
        }
        let legacy=parse_legacy(&text)?;
        if sidecar.is_file() {
            // If a container retained the legacy locator, the fallback must
            // agree with it. Source project identity is checked on Open.
            let xml=Origin::from_xml(&read_xml_file(&sidecar)?)?;
            if !xml.same_legacy(&legacy){return Err(fail("Movie and XML sidecar disagree"));}
            Ok(xml)
        } else {Ok(legacy)}
    }
}
/// Source metadata is untrusted, and only an explicit Open/Relink command
/// reaches this function. Revalidate against the exact saved bytes opened;
/// no network fetch, shell, or automatic project launch.
pub fn open_verified_project(origin:&Origin,path:&Path,legacy_selected:bool)->Result<(Document,crate::storage::SaveTarget)>{
    origin.validate()?;
    let extension=path.extension().and_then(|e|e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !["afp","aetherflow","json"].contains(&extension.as_str()) || !path.is_file(){
        return Err(fail("Choose a regular AetherFlow project file"));
    }
    let selected=path.to_path_buf();
    let path=path.canonicalize().map_err(|e|fail(e.to_string()))?;
    let bytes=crate::storage::read_bounded(&path)?;
    let digest=crate::creative_knowledge::content_sha256(&bytes);
    let base=path.parent().ok_or_else(||fail("Missing project directory"))?;
    let doc=crate::storage::open_with_base_bytes(&bytes,base)?;
    if !doc.compositions.iter().any(|c|c.id==origin.composition){
        return Err(fail("The source composition was not found in this project"));
    }
    if let Some(details)=&origin.details {
        if doc.document_id!=details.document_id {
            return Err(fail("This file belongs to a different AetherFlow project"));
        }
        if !digest.eq_ignore_ascii_case(&details.saved_sha256) && !unique_document_id(&details.document_id) {
            return Err(fail("The older project changed since render and lacks a unique identity. Open it manually to verify."));
        }
    } else if !legacy_selected {
        return Err(fail("Legacy render link has no project identity. Select its original project explicitly."));
    }
    Ok((doc,crate::storage::SaveTarget::from_opened_bytes(selected,bytes)))
}
