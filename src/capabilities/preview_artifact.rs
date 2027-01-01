//! Bounded, exact PNG chunks returned over the existing authenticated loopback
//! transport. No host filesystem write or wider permission is implied.
use crate::{error,Result};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool,Ordering};
pub const MAX_ARTIFACT_BYTES:usize=16*1024*1024;
// Existing strict base64 decoder accepts at most 700,000 encoded bytes.
pub const CHUNK_BYTES:usize=512*1024;
#[derive(Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Chunk{index:usize,byte_length:usize,sha256:String,data:String}
#[derive(Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Artifact{format:String,byte_length:usize,sha256:String,chunks:Vec<Chunk>}
fn invalid(message:&str)->crate::Error{error("INVALID_ARTIFACT","renderArtifact",message)}
fn cancelled(cancel:&AtomicBool)->Result<()>{
 if cancel.load(Ordering::Acquire){Err(error("CANCELLED","renderArtifact","Preview artifact cancelled"))}else{Ok(())}
}
pub fn encode(bytes:&[u8],cancel:&AtomicBool)->Result<Value>{
 cancelled(cancel)?;
 if bytes.len()>MAX_ARTIFACT_BYTES{return Err(error("LIMIT_EXCEEDED","renderArtifact","Exact native PNG exceeds 16 MiB artifact allowance; choose a smaller explicit divisor"));}
 if !bytes.starts_with(b"\x89PNG\r\n\x1a\n"){return Err(invalid("Native PNG required"));}
 let mut chunks=Vec::with_capacity(bytes.len().div_ceil(CHUNK_BYTES));
 for(index,part)in bytes.chunks(CHUNK_BYTES).enumerate(){cancelled(cancel)?;chunks.push(Chunk{index,byte_length:part.len(),sha256:crate::creative_knowledge::content_sha256(part),data:crate::media::encode_pdf_base64(part)});}
 cancelled(cancel)?;
 serde_json::to_value(Artifact{format:"image/png".into(),byte_length:bytes.len(),sha256:crate::creative_knowledge::content_sha256(bytes),chunks}).map_err(|_|invalid("Cannot encode native artifact receipt"))
}
/// The local CLI verifies every chunk and the complete SHA before any binary
/// stdout. The authenticated host returns only this bounded native byte stream.
pub fn decode(value:Value,cancel:&AtomicBool)->Result<Vec<u8>>{
 cancelled(cancel)?;
 let a:Artifact=serde_json::from_value(value).map_err(|_|invalid("Malformed native artifact receipt"))?;
 if a.format!="image/png"||a.byte_length<8||a.byte_length>MAX_ARTIFACT_BYTES||a.chunks.len()!=a.byte_length.div_ceil(CHUNK_BYTES){return Err(invalid("Invalid artifact size or chunk count"));}
 let mut bytes=Vec::with_capacity(a.byte_length);
 for(index,c)in a.chunks.into_iter().enumerate(){
  cancelled(cancel)?;
  let expected=(a.byte_length-bytes.len()).min(CHUNK_BYTES);
  if index!=c.index||expected!=c.byte_length||c.data.len()>CHUNK_BYTES.div_ceil(3)*4{return Err(invalid("Invalid artifact chunk order or size"));}
  let part=crate::media::decode_pdf_base64(&c.data,expected).map_err(|_|invalid("Invalid artifact chunk encoding"))?;
  if part.len()!=expected||crate::creative_knowledge::content_sha256(&part)!=c.sha256{return Err(invalid("Artifact chunk digest mismatch"));}
  bytes.extend(part);
 }
 cancelled(cancel)?;
 if !bytes.starts_with(b"\x89PNG\r\n\x1a\n")||bytes.len()!=a.byte_length||crate::creative_knowledge::content_sha256(&bytes)!=a.sha256{return Err(invalid("Artifact complete PNG digest mismatch"));}
 Ok(bytes)
}
