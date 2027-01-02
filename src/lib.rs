//! AFS-001: bounded CPU correctness slice, not a production editor.
pub mod app_profile;
pub mod document;
pub mod footage_time;
pub mod evaluate;
pub mod guide_layer;
pub mod model_library;
pub mod render;
pub mod region_render;
pub mod rain_glass;
mod rain_flow;
pub mod runtime_locations;
pub mod session;
pub mod storage;
use serde::Serialize;
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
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
mod gpu_sample_accum;
pub mod gpu_context;
pub mod profile_capture;
pub mod gpu_display;
pub mod gpu_effects;
pub mod gpu_environment;
pub(crate) mod gpu_ffprobe_metadata_cache;
pub mod gpu_frame;
mod gpu_preview_depth;
pub(crate) mod gpu_frame_cse;
pub mod gpu_graph_ops;
pub mod gpu_histogram;
pub mod gpu_scopes;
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
pub mod particles3d;
pub mod volume;
pub mod water_surface;
pub mod volume_to_mesh;
mod volume_meshing;
mod fog_density_cpu;
mod volume_mesh_cache;
pub mod volume_graph;
mod volume_shadow_bvh;
pub mod volume_instance;
pub mod atmos_cache;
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
pub mod starter;
pub mod project_folders;
pub mod editorial_media;

pub mod export;

pub mod movie;

pub mod mask_animation;
pub mod media;
pub mod media_relink;
pub mod glb_import;
pub mod media_scratch;

pub mod scene3d;
mod scene_stage_cache;

pub mod parenting;
pub mod parenting3d;
pub mod rigging;
pub mod ik;

pub mod text;
pub mod text_animation;

pub mod vector_coverage;

pub mod bezier;
pub mod path_geometry;
pub mod shape_contents;

pub mod effects;
pub mod particle_bake;
pub mod particle_core;
pub mod particle_curve;
pub mod particle_emitter;
pub mod plugin_api;

pub mod channels;
pub mod spatial_path;
pub mod animation_nodes;
pub mod motion_math;
pub mod motion_blur;

pub mod node_graph;

pub mod workflows;

pub mod markers;

pub mod camera_broker;
pub mod camera_solve;
pub mod tracking;
pub mod stabilization;
pub mod mask_tracking;
pub mod tracking_match;

pub mod chroma;

pub mod gpu_chroma;
pub mod gpu_chroma_diagnostic;

pub mod provenance;

pub mod roto;
pub mod roto_broker;
pub mod roto_runtime;

pub mod precision;
pub mod source_color;
pub mod color_finishing;
pub mod project_color;
pub mod assumed_input;
pub mod video_input_color;
mod gpu_project_color;

pub mod artwork_import;

pub mod lighting;
mod closed_displacement;
mod normal_fans;
#[cfg(any(test,afs_stone_cap_qualification))]
pub use closed_displacement::actual_chip_stone_cap_native_topology_cpu;
pub mod mesh_texture;
pub mod uv_placement;
pub mod object_field;
pub mod triplanar;
pub mod normal_map;
pub mod surface_bump;

pub mod capabilities;

pub mod crash_report;
pub mod recovery;
pub mod scripting;

pub mod expressions;

pub mod editor_camera;
pub mod primitives;
pub mod primitive_workflow;
pub mod curve_profile_workflow;
pub mod geometry;
pub mod mesh_modifiers;
pub mod geometry_uv;
pub mod fractal_deform;
pub mod texture_displace;
mod fractal_deform_kernel;
pub mod profile_collection;
pub mod geometry_material;
pub mod face_materials;
pub mod boolean_geometry;
pub mod remesh_geometry;
pub mod cell_terraces;
pub mod deformation;
pub mod stone_modifiers;
pub mod quad_model;
pub mod modeling_nodes;
pub mod procedural_geometry;
pub mod profile_solid;

pub mod gpu_scene;
pub mod native_render_admission;
pub mod caustic_scope;
mod caustic_plan;
pub mod caustic_water;
mod receiver_chart_atlas;
mod caustic_shader;
mod gpu_caustic_forward;
mod gpu_atlas_address;
pub mod gpu_depth_dof;
mod gpu_layout_contact;
mod gpu_scene_batch;
mod gpu_scene_wavefront_batch;
mod gpu_scene_wavefront_ring;
mod gpu_scene_wavefront;
mod gpu_local_raster;
#[cfg(test)]
mod gpu_indexed_projection;

pub mod text3d;

pub mod light_linking;
pub mod scene_lights;
pub mod collection_transform;
pub mod light_graph;

pub mod environment;

pub mod luma;

pub mod captions;

pub mod caption_runtime;
pub mod language;
pub mod narration_runtime;

pub mod caption_graph;

pub mod modifiers;
pub mod mograph;
pub mod mograph_workflow;
pub mod render_3d_image;
pub mod mograph_instance_source;
pub mod mograph_geometry;
pub mod live_geometry_output;
pub mod curve3d;
pub mod mograph3d;
pub mod mograph_collections;
pub mod mograph_collection_geometry;
pub mod mograph_collection_transform;
pub mod mograph_spatial_publication;
pub mod mograph_instance_2d;
mod mograph_collection_choice;
pub mod mograph_density;
pub mod mograph_graph_density;
mod mesh_lod;

pub mod pbr;

pub mod texture_maps;

pub mod generation;
#[cfg(test)]
#[path = "wide_turbulence.rs"]
mod wide_turbulence;

#[cfg(test)]
#[path = "roto_hd_uhd_acceptance.rs"]
mod roto_hd_uhd_acceptance;

pub mod scene_render_settings;
mod ray_scene;
mod instance_ray_bvh;
pub mod agents;

pub mod production;

pub mod vision_review;
pub mod reference_analysis;
pub mod generated_background;
mod provisional_text_review;

pub mod mcp;

pub mod creative;
mod creative_preview;

pub mod creative_knowledge;

pub mod assistant_chat;

pub mod cloud_provider;

pub mod material_instance_variation;

pub mod missing_effects;

pub mod timeline_groups;
