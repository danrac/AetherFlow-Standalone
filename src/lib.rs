//! AFS-001: bounded CPU correctness slice, not a production editor.
pub mod app_profile;
pub mod document;
pub mod evaluate;
pub mod flux_windows;
pub mod model_library;
pub mod render;
pub(crate) mod runtime_download;
pub mod runtime_locations;
pub mod session;
pub mod software_update;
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

pub(crate) mod fullwide_gpu_runtime;
pub(crate) mod fullwide_turbulence;
pub mod gpu;
pub mod gpu_analysis;
pub(crate) mod gpu_axis_rect;
pub mod gpu_backend;
pub mod gpu_compositor;
pub mod gpu_context;
pub mod gpu_display;
pub mod gpu_effects;
pub mod gpu_environment;
pub(crate) mod gpu_ffprobe_metadata_cache;
pub mod gpu_frame;
pub(crate) mod gpu_frame_cse;
pub mod gpu_graph_ops;
pub mod gpu_histogram;
pub mod gpu_mask_pages;
pub(crate) mod gpu_mask_stack;
pub mod gpu_material_maps;
pub mod gpu_media;
pub mod gpu_mesh_textures;
pub mod gpu_output;
pub(crate) mod gpu_particle_cdf;
pub(crate) mod gpu_particle_cdf_prefix;
pub(crate) mod gpu_particle_pixels;
pub mod gpu_particles;
mod gpu_resample;
pub mod gpu_roto_absence;
pub mod gpu_roto_matte;
pub mod gpu_roto_refine;
pub mod gpu_shot_analysis;
pub(crate) mod gpu_shot_scaler;
pub(crate) mod gpu_shot_thumbnail;
pub mod gpu_sift;
pub(crate) mod gpu_svg;
pub mod gpu_texture_map;
pub mod gpu_tracking;
pub mod gpu_vector;
pub(crate) mod gpu_vector_rows;
pub(crate) mod gpu_video_color_lut;
pub mod gpu_vl_sift;
pub mod gpu_vl_sift_cascade;
pub mod gpu_vl_sift_features;
pub(crate) mod q53_horizontal_cache;
pub(crate) mod q53_hybrid_runtime;

pub mod editor;

pub mod export;

pub mod movie;

pub mod mask_animation;
pub mod media;

pub mod scene3d;

pub mod parenting;
pub mod parenting3d;

pub mod text;

pub mod vector_coverage;

pub mod bezier;
pub mod path_geometry;

pub mod effects;
pub mod particle_bake;
pub mod particle_core;
pub mod particle_curve;
pub mod particle_emitter;
pub mod plugin_api;

pub mod channels;
pub mod motion_blur;

pub mod node_graph;

pub mod workflows;

pub mod markers;

pub mod camera_broker;
pub mod camera_solve;
pub mod tracking;
pub mod tracking_match;

pub mod chroma;

pub mod gpu_chroma;
pub mod gpu_chroma_diagnostic;

pub mod provenance;

pub mod roto;
pub mod roto_broker;
pub mod roto_runtime;

pub mod precision;

pub mod artwork_import;

pub mod lighting;
pub mod mesh_texture;
pub mod normal_map;

pub mod capabilities;

pub mod crash_report;
pub mod recovery;
pub mod scripting;

pub mod expressions;

pub mod editor_camera;
pub mod primitives;

pub mod gpu_scene;

pub mod text3d;

pub mod scene_lights;

pub mod environment;

pub mod luma;

pub mod captions;

pub mod caption_runtime;
pub mod language;

pub mod caption_graph;

pub mod modifiers;

pub mod pbr;

pub mod texture_maps;

pub mod generation;
#[cfg(test)]
#[path = "wide_turbulence.rs"]
mod wide_turbulence;

#[cfg(test)]
#[path = "roto_hd_uhd_acceptance.rs"]
mod roto_hd_uhd_acceptance;
