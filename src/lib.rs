//! AFS-001: bounded CPU correctness slice, not a production editor.
pub mod document;
pub mod evaluate;
pub mod render;
pub mod session;
pub mod storage;
use serde::Serialize;
#[derive(Debug, Clone, Serialize)]
pub struct Error {
    pub code: String,
    pub path: String,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, Error>;
pub fn error(code: &str, path: &str, message: &str) -> Error {
    Error {
        code: code.into(),
        path: path.into(),
        message: message.into(),
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at {}: {}", self.code, self.path, self.message)
    }
}
impl std::error::Error for Error {}

pub mod gpu;

pub mod editor;

pub mod export;

pub mod movie;

pub mod media;

pub mod scene3d;

pub mod parenting;

pub mod text;

pub mod vector_coverage;

pub mod bezier;

pub mod effects;
