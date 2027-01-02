use crate::{error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// Bounded native project payload; full-clip camera solves contain thousands
/// of authored transform keys plus durable solve diagnostics.
pub const MAX_JSON_BYTES: usize = 16 * 1_048_576;
pub const MAX_PIXELS: usize = 2_073_600;
/// Maximum authored canvas for the opt-in resident-GPU canvas feature. The
/// renderer still applies device and aggregate working-set admission.
pub const MAX_GPU_CANVAS_PIXELS: u64 = 16_777_216;
pub const MAX_GPU_CANVAS_DIMENSION: u32 = 8_192;
/// Authored native mesh rows are independently bounded from evaluated
/// placement, non-mesh expansion, and exact render packet/resource budgets.
pub const MAX_LAYERS: usize = 4096;
pub const MAX_PROJECT_ITEMS: usize = 4096;
pub const MAX_NON_MESH_ITEMS: usize = 256;
pub const MAX_KEYS: usize = 16_384;
pub const MAX_INTEGER: i64 = 9_007_199_254_740_991;
pub const BLEND_MODES: [&str; 14] = [
    "normal",
    "multiply",
    "screen",
    "overlay",
    "add",
    "subtract",
    "difference",
    "darken",
    "lighten",
    "soft-light",
    "hard-light",
    "color-dodge",
    "color-burn",
    "exclusion",
];
pub const EXPANDED_BLEND_FEATURE: &str = "expanded-blend-modes.v1";
pub fn expanded_blend_mode(mode: &str) -> bool {
    matches!(mode, "soft-light" | "hard-light" | "color-dodge" | "color-burn" | "exclusion")
}
pub const MATTE_MODES: [&str; 4] = ["alpha", "alpha-inverted", "luma", "luma-inverted"];
pub const FEATURES: [&str; 299] = [
    crate::scene_render_settings::CAMERA_RESIZE_FEATURE,
    crate::caustic_scope::FEATURE,
    crate::material_instance_variation::FEATURE,
    crate::node_graph::EXPANDED_GRAPH_FEATURE,
    crate::mesh_modifiers::CUT_LIP_POST_FEATURE,
    crate::surface_bump::FEATURE,
    crate::surface_bump::RESIDUAL_FEATURE,
    crate::surface_bump::TRIPLANAR_FEATURE,
    crate::water_surface::FEATURE,
    crate::volume_to_mesh::FEATURE,
    crate::guide_layer::FEATURE,
    crate::volume_graph::FEATURE,
    "cube-face-materials.v1",
    crate::uv_placement::FEATURE,
    crate::face_materials::PROFILE_FEATURE,
    "geometry-set-material.v1",
    crate::geometry_material::SHARED_INSTANCE_FEATURE,
    crate::geometry_material::FLOW_FEATURE,
    crate::geometry_material::INSTANCE_TRIPLANAR_FEATURE,
    crate::geometry_material::INSTANCE_RELIEF_FEATURE,
    crate::mesh_modifiers::FEATURE,
    crate::geometry_uv::FEATURE,
    crate::fractal_deform::FEATURE,
    crate::fractal_deform::HIGH_DETAIL_FEATURE,
    crate::texture_displace::FEATURE,
    crate::mesh_modifiers::BEVEL_FEATURE,
    crate::mesh_modifiers::BEVEL_CUSTOM_FEATURE,
    crate::scene_render_settings::CAMERA_DOF_FEATURE,
    crate::scene_render_settings::HARDWARE_DOF_FEATURE,
    crate::scene_render_settings::ENGINE_FEATURE,
    crate::project_color::FEATURE,
    crate::assumed_input::FEATURE,
    crate::video_input_color::FEATURE,
    crate::curve3d::FEATURE,
    crate::stone_modifiers::CURVED_PROFILE_FEATURE,
    crate::boolean_geometry::FEATURE,
    crate::boolean_geometry::RECTILINEAR_FEATURE,
    crate::boolean_geometry::MANIFOLD_FEATURE,
    crate::curve3d::PROFILE_FEATURE,
    crate::profile_solid::FILL_FEATURE,
    crate::mograph3d::FEATURE,
    "color-finishing.v1",
    "sdr-tone-mapping.v1",
    "hdr-movie-delivery.v1",
    "sdr-gamut-compression.v1",
    "source-color.v1",
    "camera-solving.v1",
    "generation-nodes.v1",
    "agent-nodes.v1",
    "material-data-maps.v1",
    "local-cavity-visibility.v1",
    crate::lighting::TRIPLANAR_CAVITY_FEATURE,
    "text-region-maps.v1",
    "normal-maps.v1",
    "material-node.v1",
    "shader-image-references.v2",
    "material-channel-graph.v1",
    "triplanar-graph.v1",
    "texture-maps.v1",
    crate::texture_maps::RELIEF_FEATURE,
    crate::workflows::FRACTAL_MATERIAL_FEATURE,
    crate::effects::GRID_MATERIAL_FEATURE,
    crate::timeline_groups::FEATURE,
    "roto-brush.v1",
    "roto-effect.v1",
    "working-precision.v1",
    "surface-lighting.v1",
    "fill-light.v1",
    "light-controller.v1",
    "scene-lights.v1",
    "spotlight.v1",
    crate::light_linking::FEATURE,
    crate::scene_lights::BARN_DOORS_FEATURE,
    "area-light.v1",
    crate::scene_lights::AREA_SHAPES_FEATURE,
    "subsurface.v1",
    "mapped-subsurface.v1",
    "subsurface-image-maps.v1",
    "material-emission-mask.v1",
    "closed-native-subsurface.v1",
    "rough-entry.v1",
    "ambient-light.v1",
    "environment-lighting.v1",
    "environment-reflections.v1",
    "scalar-expressions.v1",
    "animation-nodes.v1",
    crate::motion_math::FEATURE,
    "layer-solo.v1",
    "scale-link.v1",
    "effect-expressions.v1",
    "layer-modifiers.v1",
    crate::mograph::FEATURE,
    crate::mograph::SOURCE_ANIMATION_FEATURE,
    crate::mograph::INSTANCE_CHAIN_FEATURE,
    crate::mograph::UNIFIED_INSTANCE_FEATURE,
    crate::mograph_collections::FEATURE,
    crate::mograph_collections::MAPPED_FEATURE,
    crate::mograph_collection_geometry::FEATURE,
    crate::mograph_collections::EXPANDED_FEATURE,
    crate::workflows::MATERIAL_TEXTURE_EXTENT_FEATURE,
    crate::mograph_collections::EMISSION_COLLECTION_FEATURE,
    crate::mograph_collection_transform::FEATURE,
    crate::mograph_spatial_publication::FEATURE,
    crate::mograph_instance_2d::FEATURE,
    crate::mograph::MATRIX_3D_FEATURE,
    crate::mograph::FIELD_LAYER_FEATURE,
    crate::mograph_density::FEATURE,
    crate::mograph_graph_density::FEATURE,
    crate::mograph::SURFACE_PLACEMENT_FEATURE,
    crate::mograph::RADIAL_INSTANCE_FEATURE,
    crate::modifiers::INSTANCE_TRANSFORM_FEATURE,
    crate::mograph_workflow::FEATURE,
    crate::render_3d_image::FEATURE,
    crate::mograph_geometry::FEATURE,
    crate::mograph_instance_source::FEATURE,
    crate::mograph_instance_source::TARGET_FEATURE,
    crate::mograph_instance_source::PRIMITIVE_TARGET_FEATURE,
    crate::modeling_nodes::LIVE_CUBE_BEVEL_FEATURE,
    crate::quad_model::ORDERED_BEVEL_FEATURE,
    crate::quad_model::STACKED_SEGMENTED_BEVEL_FEATURE,
    crate::quad_model::CONVEX_SEGMENTED_BEVEL_FEATURE,
    crate::quad_model::LOCAL_CONCAVE_CHAMFER_FEATURE,
    crate::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE,
    crate::quad_model::INTERACTIVE_EXTRUDE_FEATURE,
    crate::quad_model::CAP_FLARE_FEATURE,
    crate::quad_model::INTERACTIVE_INSET_FEATURE,
    crate::live_geometry_output::FEATURE,
    crate::modeling_nodes::LIVE_CUBE_TERMINAL_DEFORM_FEATURE,
    crate::modeling_nodes::LIVE_CUBE_FACE_EDITS_FEATURE,
    crate::modeling_nodes::FACE_OVERRIDE_FEATURE,
    "layer-modifiers-3d.v1",
    "native-primitives.v1",
    crate::primitives::PLANAR_DECAL_FEATURE,
    crate::geometry::FEATURE,
    crate::remesh_geometry::FEATURE,
    crate::deformation::FEATURE,
    "primitive-source-properties.v1",
    crate::primitive_workflow::FEATURE,
    crate::curve_profile_workflow::FEATURE,
    "null-items.v1",
    "particle-bake.v1",
    "particle-sprites.v1",
    "particle-curve-emitter.v1",
    "particle-image-emitter.v1",
    "particle-precomp-emitter.v1",
    "particle-appearance.v1",
    "particle-pixel-emitter.v1",
    "node-graph.v1",
    "workflow-node-mute.v1",
    "difference-matte-node.v1",
    "gradient-wipe-node.v1",
    "displacement-map-node.v1",
    "posterize-time-node.v1",
    "time-difference-node.v1",
    "echo-node.v1",
    "temporal-blend-node.v1",
    "timewarp-node.v1",
    "blend-image-node.v1",
    "compound-arithmetic-node.v1",
    "calculations-node.v1",
    "stereo-views-node.v1",
    "compound-blur-node.v1",
    "vector-blur-node.v1",
    "texturize-node.v1",
    "environment-map-node.v1",
    "color-link-node.v1",
    "composition-stack.v1",
    "composition-stack-inputs.v1",
    "effect-identities.v1",
    "workflows.v1",
    "point-tracking.v1",
    crate::stabilization::FEATURE,
    crate::mask_tracking::FEATURE,
    "spatial-coordinates.v1",
    "separate-dimensions.v1",
    "motion-blur.v1",
    "adjustment-layers.v1",
    "masked-adjustment-layers.v1",
    "camera-layers.v1",
    "multiple-cameras.v1",
    "text-extrusion.v1",
    "text-bevel.v1",
    "text-bevel-smooth.v1",
    "text-bevel-adaptive.v1",
    crate::text3d::TRANSITION_FEATURE,
    "planar-normal-displacement.v1",
    "object-field-material.v1",
    "triplanar-material.v1",
    crate::lighting::SCALAR_TRIPLANAR_HEIGHT_FEATURE,
    "triplanar-height.v1",
    "triplanar-normal.v1",
    crate::closed_displacement::FEATURE,
    crate::closed_displacement::BEVEL_FEATURE,
    crate::closed_displacement::STONE_CAP_FEATURE,
    crate::profile_solid::METRIC_UV_FEATURE,
    crate::profile_solid::FINE_RELIEF_FEATURE,
    crate::profile_solid::ROUNDED_BEVEL_FEATURE,
    crate::profile_solid::ROUNDED_CAP_FEATURE,
    crate::profile_solid::EDGE_RELIEF_FEATURE,
    crate::stone_modifiers::FEATURE,
    crate::stone_modifiers::SEGMENTED_BEVEL_FEATURE,
    crate::stone_modifiers::CUSTOM_BEVEL_PROFILE_FEATURE,
    crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE,
    crate::profile_collection::FEATURE,
    crate::stone_modifiers::FISSURE_FEATURE,
    crate::stone_modifiers::PLANAR_FISSURE_FEATURE,
    crate::stone_modifiers::FACET_FEATURE,
    crate::stone_modifiers::SHOULDER_FEATURE,
    crate::stone_modifiers::MULTI_SHOULDER_FEATURE,
    crate::cell_terraces::FEATURE,
    crate::modeling_nodes::SOURCE_GRAPH_FEATURE,
    crate::modeling_nodes::OBJECT_LAYER_GEOMETRY_FEATURE,
    "text-materials.v1",
    "project-materials.v1",
    crate::text3d::materials::MAPPED_DIFFUSE_FEATURE,
    "imported-mesh-defaults.v1",
    crate::glb_import::ASSEMBLY_FEATURE,
    "soft-shadows.v1",
    "pbr-materials.v1",
    "emission-color.v1",
    "transmission-material.v1",
    "screen-refraction.v1",
    "transparent-shadows.v1",
    "colored-transparent-shadows.v1",
    "scene-quality.v1",
    "render-engine-properties.v1",
    "mapped-secondary-materials.v1",
    "directional-diffuse-transport.v1",
    "diffuse-gi-denoise.v1",
    "diffuse-path-samples.v1",
    "scene-antialias.v1",
    "bounded-scene-dispatch.v1",
    "wavefront-diffuse-gi.v1",
    "wavefront-banded-residency.v1",
    "local-opaque-shadow-acceleration.v1",
    "smooth-primitives.v1",
    "mesh-normals.v1",
    "mesh-textures.v1",
    "primitive-textures.v1",
    "texture-mapping.v1",
    "texture-uv-rotation.v1",
    "texture-axis-address.v1",
    "texture-mips.v1",
    "image-effects.v1",
    "weighted-tangents.v1",
    "per-key-interpolation.v1",
    crate::spatial_path::FEATURE,
    "value-overshoot.v1",
    "bezier-paths.v1",
    "live-text.v1",
    crate::text::GAP_FEATURE,
    crate::text::BASELINE_FEATURE,
    crate::text::SYNTHESIS_FEATURE,
    "layer-parenting.v1",
    "project-folders.v2",
    "blend-mattes.v1",
    EXPANDED_BLEND_FEATURE,
    "composition.v1",
    "solid.v1",
    "linear-tracks.v1",
    "eased-tracks.v1",
    "normal-over.v1",
    "project-items.v1",
    "composition-instances.v1",
    "transform-2d.v1",
    "color-effects.v1",
    "media-sources.v1",
    "layer-timing.v1",
    "gpu-large-canvas.v1",
    "object-transform-3d.v1",
    "animated-3d.v1",
    "shape-masks.v1",
    crate::mask_animation::FEATURE_FEATHER_AXES,
    "shape-edge-feather.v1",
    "project-shapes.v1",
    "path-strokes.v1",
    crate::shape_contents::FEATURE,
    crate::shape_contents::ANIMATION_FEATURE,
    crate::shape_contents::INSTANCE_FEATURE,
    "scene-3d.v1",
    "shadow-catchers.v1",
    "geometry-holdout.v1",
    "scene-3d-translation-parenting.v1",
    "scene-3d-affine-parenting.v1",
    crate::parenting3d::NULL_PARENTING_FEATURE,
    crate::rigging::FEATURE,
    crate::ik::FEATURE,
    "particle-over-life.v1",
    "workflow-timeline.v1",
    "workflow-native-primitive-timeline.v1",
    "workflow-light-collection.v1",
    "mask-identities.v1",
    "animated-masks.v1",
    crate::mask_animation::FEATURE_OCCLUSION,
    crate::footage_time::FEATURE,
    crate::footage_time::FRAME_MIX_FEATURE,
    crate::text_animation::FEATURE,
    crate::text_animation::MASK_FEATURE,
    crate::text_animation::EXPRESSION_FEATURE,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Time {
    pub num: i64,
    pub den: i64,
}
impl Time {
    pub fn new(num: i64, den: i64) -> Result<Self> {
        Self::wide(num as i128, den as i128)
    }
    pub fn wide(num: i128, den: i128) -> Result<Self> {
        if den <= 0 {
            return Err(error(
                "INVALID_TIME",
                "time.den",
                "denominator must be positive",
            ));
        }
        let (mut a, mut b) = (num.unsigned_abs(), den as u128);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let divisor = a as i128;
        let (n, d) = (num / divisor, den / divisor);
        if n.unsigned_abs() > MAX_INTEGER as u128 || d > MAX_INTEGER as i128 {
            return Err(error(
                "TIME_OVERFLOW",
                "time",
                "normalized rational exceeds JSON exact integer range",
            ));
        }
        Ok(Self {
            num: n as i64,
            den: d as i64,
        })
    }
    pub fn validated(self) -> Result<Self> {
        if self.num.unsigned_abs() > MAX_INTEGER as u64 || self.den > MAX_INTEGER {
            return Err(error(
                "TIME_OVERFLOW",
                "time",
                "serialized integer exceeds exact range",
            ));
        }
        Self::new(self.num, self.den)
    }
    pub fn compare(self, rhs: Self) -> std::cmp::Ordering {
        // Products fit i128 for every admitted i64 component.
        ((self.num as i128) * rhs.den as i128).cmp(&((rhs.num as i128) * self.den as i128))
    }
    pub fn seconds(self) -> f64 {
        self.num as f64 / self.den as f64
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Document {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_composition: Option<String>,
    pub format: String,
    pub schema_version: u32,
    pub required_features: Vec<String>,
    pub document_id: String,
    pub assets: Vec<ProjectItem>,
    pub compositions: Vec<Composition>,
    #[serde(default)]
    pub extensions: BTreeMap<String, Value>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MotionBlur {
    pub enabled: bool,
    pub samples: u32,
    pub shutter_angle: f64,
}
impl Default for MotionBlur {
    fn default() -> Self {
        Self {
            enabled: false,
            samples: 8,
            shutter_angle: 180.,
        }
    }
}

fn one_scene_sample() -> u32 {
    1
}
fn is_one_scene_sample(v: &u32) -> bool {
    *v == 1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Composition {
    /// Original implicit-camera world canvas; the output focal still follows the current raster.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_camera_reference: Option<[u32; 2]>,
    #[serde(
        default = "one_scene_sample",
        skip_serializing_if = "is_one_scene_sample"
    )]
    pub scene_samples: u32,
    #[serde(default, skip_serializing_if = "crate::scene_render_settings::Settings::is_default")]
    pub render_engine: crate::scene_render_settings::Settings,
    #[serde(default)]
    pub motion_blur: MotionBlur,
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: Time,
    pub duration: Time,
    pub working_space: String,
    pub coverage: String,
    pub layer_order: Vec<String>,
    pub layers: Vec<Layer>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_geometry: Option<PathGeometryV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primitive: Option<crate::primitives::Primitive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub size: [f64; 2],
    pub color_linear: [f64; 4],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Transform {
    pub rotation: f64,
    pub scale: [f64; 2],
    pub anchor: [f64; 2],
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            rotation: 0.,
            scale: [1., 1.],
            anchor: [0., 0.],
        }
    }
}
impl Transform {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub animation: BTreeMap<String, Track>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub expressions: BTreeMap<String, crate::expressions::Expression>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulation_bake: Option<crate::particle_bake::ParticleBakeRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite_source: Option<ParticleSpriteSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emitter_source: Option<ParticleEmitterSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve_emitter: Option<ParticleCurveEmitter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particle_appearance: Option<ParticleAppearanceV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particle_over_life: Option<ParticleOverLifeV1>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[serde(rename="rainInputs")] pub rain_inputs: BTreeMap<String,String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, f64>,
    pub kind: String,
    pub enabled: bool,
    pub amount: f64,
}

/// Optional normalized-age particle multipliers. Missing channels are the
/// identity curve; points use normalized age and a bounded multiplier/value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ParticleOverLifeV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub red: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub green: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blue: Option<Vec<[f64; 2]>>,
}

impl ParticleOverLifeV1 {
    pub fn validate(&self) -> bool {
        fn valid(points: &Option<Vec<[f64; 2]>>, max_y: f64) -> bool {
            let Some(points) = points else { return true };
            (2..=10).contains(&points.len())
                && points.iter().flatten().all(|value| value.is_finite())
                && points.first().is_some_and(|point| point[0] == 0.0)
                && points.last().is_some_and(|point| point[0] == 1.0)
                && points.iter().all(|point| {
                    (0.0..=1.0).contains(&point[0]) && (0.0..=max_y).contains(&point[1])
                })
                && points.windows(2).all(|pair| pair[0][0] < pair[1][0])
        }
        valid(&self.size, 4.0)
            && valid(&self.opacity, 1.0)
            && valid(&self.red, 4.0)
            && valid(&self.green, 4.0)
            && valid(&self.blue, 4.0)
    }

    pub fn evaluate(&self, age: f64) -> ParticleOverLifeSample {
        let channel = |points: &Option<Vec<[f64; 2]>>| {
            points.as_deref().map_or(1.0, |points| {
                crate::effects::evaluate_normalized_curve(points, age)
            })
        };
        ParticleOverLifeSample {
            size_multiplier: channel(&self.size),
            opacity: channel(&self.opacity),
            color_multiplier: [
                channel(&self.red),
                channel(&self.green),
                channel(&self.blue),
            ],
        }
    }

    pub fn resolve(
        &self,
        base: ParticleAppearanceSample,
        age: f64,
    ) -> ParticleResolvedAppearanceSample {
        let life = self.evaluate(age);
        ParticleResolvedAppearanceSample {
            size_multiplier: base.size_multiplier * life.size_multiplier,
            rotation_degrees: base.rotation_degrees,
            color_multiplier: std::array::from_fn(|index| {
                base.color_multiplier[index] * life.color_multiplier[index]
            }),
            opacity: life.opacity,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleOverLifeSample {
    pub size_multiplier: f64,
    pub opacity: f64,
    pub color_multiplier: [f64; 3],
}

/// Six-float worker/render value for explicit over-life mode. Static-only
/// appearance continues to use its original five-float protocol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleResolvedAppearanceSample {
    pub size_multiplier: f64,
    pub rotation_degrees: f64,
    pub color_multiplier: [f64; 3],
    pub opacity: f64,
}

impl ParticleResolvedAppearanceSample {
    pub fn quantized_for_worker(self) -> Self {
        Self {
            size_multiplier: self.size_multiplier as f32 as f64,
            rotation_degrees: self.rotation_degrees as f32 as f64,
            color_multiplier: self.color_multiplier.map(|value| value as f32 as f64),
            opacity: self.opacity as f32 as f64,
        }
    }
}

/// Static per-birth appearance variation. The absent value preserves the
/// historical particle pixels exactly; each range is sampled from a stable
/// property channel keyed by the particle's full birth identity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ParticleAppearanceV1 {
    pub size_multiplier: [f64; 2],
    pub rotation_degrees: [f64; 2],
    pub color_multiplier_min: [f64; 3],
    pub color_multiplier_max: [f64; 3],
}

impl ParticleAppearanceV1 {
    pub fn validate(&self) -> bool {
        let range_is_valid = |range: [f64; 2], minimum: f64, maximum: f64| {
            range.iter().all(|value| value.is_finite())
                && range[0] >= minimum
                && range[1] <= maximum
                && range[0] <= range[1]
        };
        range_is_valid(self.size_multiplier, 0.0, 4.0)
            && range_is_valid(self.rotation_degrees, -360.0, 360.0)
            && self
                .color_multiplier_min
                .iter()
                .chain(self.color_multiplier_max.iter())
                .all(|value| value.is_finite() && (0.0..=4.0).contains(value))
            && (0..3).all(|channel| {
                self.color_multiplier_min[channel] <= self.color_multiplier_max[channel]
            })
    }

    pub fn identity() -> Self {
        Self {
            size_multiplier: [1.0, 1.0],
            rotation_degrees: [0.0, 0.0],
            color_multiplier_min: [1.0; 3],
            color_multiplier_max: [1.0; 3],
        }
    }

    pub fn sample(&self, id: crate::particle_core::ParticleId) -> ParticleAppearanceSample {
        use crate::particle_core::property_unit;
        const SIZE_CHANNEL: u64 = 0x4150_5045_4152_5349;
        const ROTATION_CHANNEL: u64 = 0x4150_5045_4152_524f;
        const COLOR_CHANNELS: [u64; 3] = [
            0x4150_5045_434f_4c52,
            0x4150_5045_434f_4c47,
            0x4150_5045_434f_4c42,
        ];
        let interpolate = |range: [f64; 2], channel| {
            range[0] + (range[1] - range[0]) * property_unit(id, channel)
        };
        ParticleAppearanceSample {
            size_multiplier: interpolate(self.size_multiplier, SIZE_CHANNEL),
            rotation_degrees: interpolate(self.rotation_degrees, ROTATION_CHANNEL),
            color_multiplier: std::array::from_fn(|channel| {
                interpolate(
                    [
                        self.color_multiplier_min[channel],
                        self.color_multiplier_max[channel],
                    ],
                    COLOR_CHANNELS[channel],
                )
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleAppearanceSample {
    pub size_multiplier: f64,
    pub rotation_degrees: f64,
    pub color_multiplier: [f64; 3],
}

impl ParticleAppearanceSample {
    /// The worker wire format stores five little-endian f32 values. Quantize
    /// before host rasterization too, so native and external workers agree at
    /// pixel and raster-budget boundaries.
    pub fn quantized_for_worker(self) -> Self {
        Self {
            size_multiplier: self.size_multiplier as f32 as f64,
            rotation_degrees: self.rotation_degrees as f32 as f64,
            color_multiplier: self.color_multiplier.map(|value| value as f32 as f64),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ParticleCurveEmitter {
    /// Same-composition layer whose source is a PathGeometryV1 project item.
    pub source_layer_id: String,
    pub distribution: ParticleCurveDistribution,
    pub start_percent: f64,
    pub end_percent: f64,
    /// Tangent-aligned initial velocity added to the authored XY velocity.
    pub tangent_speed: f64,
}

/// Source binding for image-driven particle birth placement. This is separate
/// from `sprite_source`, which controls particle appearance after birth.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ParticleEmitterSource {
    /// Same-composition layer whose source resolves to an image asset.
    pub source_layer_id: String,
    pub sampling: ParticleEmitterSampling,
    /// Required only when the selected source layer references a composition.
    /// Absence preserves the original file-backed image emitter contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precomp_frame: Option<ParticleEmitterFramePolicy>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "mode",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ParticleEmitterFramePolicy {
    Fixed { frame: i64 },
    SourceTimeAtBirth,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ParticleEmitterSampling {
    AlphaWeighted,
    OnePerEligiblePixel { alpha_threshold: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum ParticleCurveDistribution {
    Even,
    SeededRandom,
}

/// Host-resolved appearance input for the particle renderer. Project paths never
/// cross the worker boundary; the host resolves this stable asset identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ParticleSpriteSource {
    Image {
        asset_id: String,
    },
    Precomp {
        composition_id: String,
        frame_mode: ParticlePrecompFrameMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_frame: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_frame_exclusive: Option<i64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "mode",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ParticlePrecompFrameMode {
    Fixed { frame: i64 },
    RandomPerParticle,
    SequentialPerBirth,
    AgeRelativeLoop,
    AgeRelativeHold,
}
pub const OBJECT_PROPERTIES: [&str; 9] = [
    "objectPositionX",
    "objectPositionY",
    "objectPositionZ",
    "objectRotationX",
    "objectRotationY",
    "objectRotationZ",
    "objectScaleX",
    "objectScaleY",
    "objectScaleZ",
];
pub fn object_property(property: &str) -> Option<(usize, usize)> {
    OBJECT_PROPERTIES
        .iter()
        .position(|p| *p == property)
        .map(|i| (i / 3, i % 3))
}
pub const PROPERTIES: [&str; 5] = ["position", "anchor", "scale", "rotation", "opacity"];
pub fn path_track_bounds(property: &str) -> Option<(f64, f64)> {
    match property {
        "pathTrimStart"
        | "pathTrimEnd"
        | "pathTaperStartLength"
        | "pathTaperEndLength"
        | "pathStartTipWidth"
        | "pathEndTipWidth" => Some((0., 100.)),
        "pathTrimOffset" => Some((-1.0e9, 1.0e9)),
        _ => None,
    }
}
pub fn property_value(property: &str, value: &Value) -> Result<()> {
    if property==crate::text_animation::PROPERTY{return crate::text_animation::valid_string(value);}
    if property==crate::footage_time::PROPERTY{return crate::footage_time::valid_value(value);}
    if let Some((_, leaf)) = crate::mask_animation::address(property) {
        if leaf == "path" {
            let values = value.as_array().ok_or_else(|| {
                error(
                    "INVALID_VALUE",
                    property,
                    "expected flattened path coordinates",
                )
            })?;
            require(
                (12..=1536).contains(&values.len())
                    && values.len().is_multiple_of(2)
                    && values
                        .iter()
                        .all(|v| v.as_f64().is_some_and(|n| n.is_finite() && n.abs() <= 1e6)),
                "INVALID_VALUE",
                property,
                "path keys need 6..768 finite coordinate pairs",
            )?;
        } else {
            let v = value.as_f64().unwrap_or(f64::NAN);
            let bounds = match leaf {
                "opacity" => (0.0, 1.0),
                "feather" | "featherY" => (0.0, 500.0),
                "expansion" => (-500.0, 500.0),
                _ => unreachable!(),
            };
            require(
                v.is_finite() && (bounds.0..=bounds.1).contains(&v),
                "INVALID_VALUE",
                property,
                "mask value is outside its property bounds",
            )?;
        }
        return Ok(());
    }
    if let Some(bounds)=crate::scene_render_settings::camera_dof_bounds(property){
        return require(value.as_f64().is_some_and(|v|bounds.contains(&v)),"INVALID_VALUE",property,"Camera optics outside supported native range");
    }
    if let Some(i) = crate::scene_lights::property(property) {
        let v = value.as_f64().unwrap_or(f64::NAN);
        return require(
            v.is_finite() && crate::scene_lights::bounds(i).contains(&v),
            "INVALID_VALUE",
            property,
            "Invalid light parameter",
        );
    }
    if let Some((base, _)) = crate::channels::axis(property) {
        let v = value.as_f64().unwrap_or(f64::NAN);
        return require(
            v.is_finite()
                && if base == "scale" {
                    (0.000001..=1000.).contains(&v)
                } else {
                    v.abs() <= 1e9
                },
            "INVALID_VALUE",
            property,
            "invalid separated dimension",
        );
    }
    if let Some((group, _)) = object_property(property) {
        let v = value.as_f64().unwrap_or(f64::NAN);
        return require(
            v.is_finite()
                && if group == 2 {
                    (0.000001..=1000.).contains(&v)
                } else {
                    v.abs() <= 1e6
                },
            "INVALID_VALUE",
            property,
            "invalid 3D property",
        );
    }
    if let Some((minimum, maximum)) = path_track_bounds(property) {
        let v = value.as_f64().unwrap_or(f64::NAN);
        return require(
            v.is_finite() && (minimum..=maximum).contains(&v),
            "INVALID_VALUE",
            property,
            "invalid path appearance property",
        );
    }
    match property {
        "position" | "anchor" => {
            position(value)?;
        }
        "scale" => {
            let v = position(value)?;
            require(
                v.iter().all(|v| *v >= 0.000001 && *v <= 1000.),
                "INVALID_VALUE",
                property,
                "scale magnitude must be 0.000001..1000",
            )?;
        }
        "rotation" => {
            let v = value.as_f64().unwrap_or(f64::NAN);
            require(
                v.is_finite() && v.abs() <= 1e9,
                "INVALID_VALUE",
                property,
                "rotation must be finite with magnitude <= 1e9",
            )?;
        }
        "opacity" => {
            opacity(value)?;
        }
        "edgeFeather" => {
            let v = value.as_f64().unwrap_or(f64::NAN);
            require(
                v.is_finite() && (0.0..=SHAPE_EDGE_FEATHER_MAX).contains(&v),
                "INVALID_VALUE",
                property,
                "shape edge feather must be 0..500 composition pixels",
            )?;
        }
        _ => return Err(error("UNSUPPORTED_PROPERTY", property, "unknown property")),
    }
    Ok(())
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub zoom: f64,
    #[serde(default,skip_serializing_if="Option::is_none",rename="depthOfField")]
    pub depth_of_field:Option<crate::scene_render_settings::CameraDepthOfField>,
    /// Calibrated off-axis principal-point shift, in composition pixels.
    /// Zero retains the centered projection used by older project files.
    #[serde(default, skip_serializing_if = "camera_offset_is_zero")]
    pub projection_offset: [f64; 2],
}
fn camera_offset_is_zero(v: &[f64; 2]) -> bool {
    *v == [0.; 2]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Layer {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guide_layer: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solo: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scale_unlinked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<crate::modifiers::Modifier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<crate::scene_lights::Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion: Option<crate::text3d::Extrusion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub expressions: std::collections::BTreeMap<String, crate::expressions::Expression>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub animation_nodes: Vec<crate::animation_nodes::Motion>,
    #[serde(skip)]
    pub render_time: Option<Time>,
    #[serde(default)]
    pub spatial_coordinates: bool,
    #[serde(default)]
    pub spatial_anchor: [f64; 2],
    #[serde(default)]
    pub motion_blur: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte: Option<TrackMatte>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    #[serde(default, skip_serializing_if = "zero_edge_feather")]
    pub edge_feather: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_style: Option<PathStyleV1>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Mask>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scene_3d: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<LayerTiming>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_transform: Option<ObjectTransform>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Transform::is_default")]
    pub transform: Transform,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub size: [f64; 2],
    pub color_linear: [f64; 4],
    pub position: [f64; 2],
    pub opacity: f64,
    pub visible: bool,
    pub blend: String,
    pub tracks: Vec<Track>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub kind: String,
    pub points: Vec<[f64; 2]>,
}
/// Canonical source geometry for an explicitly versioned vector path item.
/// Version 1 admits one cubic Bezier contour; later versions may add contours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PathGeometryV1 {
    pub version: u32,
    pub closed: bool,
    /// Cubic anchors are stored as triples of anchor, incoming handle,
    /// outgoing handle. Open contours omit the final-to-first segment.
    pub points: Vec<[f64; 2]>,
    /// Shared ordered geometry operators of a dedicated Shape project item.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub geometry_modifiers: Vec<crate::shape_contents::Modifier>,
}
impl PathGeometryV1 {
    /// Convert the authored anchor/incoming/outgoing triples into cubic segments.
    pub fn as_path(
        &self,
    ) -> std::result::Result<crate::path_geometry::Path, crate::path_geometry::GeometryError> {
        if self.version != 1 || self.points.len() < 6 || !self.points.len().is_multiple_of(3) {
            return Err(crate::path_geometry::GeometryError::InvalidInput);
        }
        let vertices: Vec<_> = self.points.chunks_exact(3).collect();
        let segment_count = if self.closed {
            vertices.len()
        } else {
            vertices.len().saturating_sub(1)
        };
        let cubics = (0..segment_count)
            .map(|i| {
                let a = vertices[i];
                let b = vertices[(i + 1) % vertices.len()];
                crate::path_geometry::Cubic {
                    p0: a[0],
                    p1: a[2],
                    p2: b[1],
                    p3: b[0],
                }
            })
            .collect();
        Ok(crate::path_geometry::Path {
            cubics,
            closed: self.closed,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PathStrokeV1 {
    pub enabled: bool,
    pub width: f64,
    /// Unassociated linear RGBA. `None` uses the source's linear color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_linear: Option<[f64; 4]>,
    pub cap: String,
    pub join: String,
    pub miter_limit: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PathStyleV1 {
    pub version: u32,
    /// Layer-owned geometry override; None inherits the shared source stack.
    /// Some(empty) explicitly bypasses source geometry operators, not source points.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub instance_geometry_modifiers: Option<Vec<crate::shape_contents::Modifier>>,
    pub fill_enabled: bool,
    pub stroke: PathStrokeV1,
    pub trim_start: f64,
    pub trim_end: f64,
    pub trim_offset: f64,
    pub taper_start_length: f64,
    pub taper_end_length: f64,
    pub start_tip_width: f64,
    pub end_tip_width: f64,
}
impl PathStyleV1 {
    pub fn new_path_default(closed: bool) -> Self {
        Self {
            version: 1,
            instance_geometry_modifiers: None,
            fill_enabled: closed,
            stroke: PathStrokeV1 {
                enabled: !closed,
                width: if closed { 0. } else { 2. },
                color_linear: None,
                cap: "round".into(),
                join: "round".into(),
                miter_limit: 4.,
            },
            trim_start: 0.,
            trim_end: 100.,
            trim_offset: 0.,
            taper_start_length: 0.,
            taper_end_length: 0.,
            start_tip_width: 0.,
            end_tip_width: 0.,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mask {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub shape: Shape,
    pub inverted: bool,
    pub enabled: bool,
    #[serde(default = "mask_default_mode")]
    pub mode: String,
    #[serde(default = "mask_default_opacity")]
    pub opacity: f64,
    #[serde(default)]
    pub feather: f64,
    /// Absent means linked X/Y, preserving the legacy scalar property.
    #[serde(default, rename = "featherY", skip_serializing_if = "Option::is_none")]
    pub feather_y: Option<f64>,
    #[serde(default)]
    pub expansion: f64,
}
impl Mask {
    /// Stored in the version-gated mask-mode string so the previous ordinary
    /// mode survives a reversible role toggle and old masks remain byte-identical.
    pub fn is_occlusion(&self)->bool {self.mode.starts_with("occlusion:")}
    pub fn ordinary_mode(&self)->&str {self.mode.strip_prefix("occlusion:").unwrap_or(&self.mode)}
    pub fn set_occlusion(&mut self,on:bool){
        if on&&!self.is_occlusion(){self.mode=format!("occlusion:{}",self.mode);}
        else if !on&&self.is_occlusion(){self.mode=self.ordinary_mode().to_owned();}
    }
    pub fn render_mode(&self)->&str {if self.is_occlusion(){"occlusion"}else{self.ordinary_mode()}}
    pub fn feather_axes(&self)->[f64;2] {
        [self.feather,self.feather_y.unwrap_or(self.feather)]
    }
}
fn mask_default_mode() -> String {
    "intersect".into()
}
fn mask_default_opacity() -> f64 {
    1.
}
fn zero_edge_feather(value: &f64) -> bool {
    *value == 0.0
}

pub const SHAPE_EDGE_FEATHER_MAX: f64 = 500.0;

pub fn can_feather_shape_edge(document: &Document, layer: &Layer) -> bool {
    layer.kind == "solid"
        && layer.shape.is_some()
        && !layer.scene_3d
        && layer.camera.is_none()
        && layer.light.is_none()
        && layer.source.as_ref().is_none_or(|source| {
            document.assets.iter().any(|asset| {
                asset.id == *source
                    && asset.kind == "solid"
                    && asset.primitive.is_none()
                    && asset.path_geometry.is_none()
                    && asset.path.is_none()
            })
        })
}

fn validate_shape(shape: &Shape) -> Result<()> {
    require(
        ["rectangle", "ellipse", "polygon", "bezier"].contains(&shape.kind.as_str())
            && (if shape.kind == "bezier" {
                shape.points.len() >= 6 && shape.points.len().is_multiple_of(3)
            } else if shape.kind == "polygon" {
                shape.points.len() >= 3
            } else {
                shape.points.len() == 2
            })
            && shape.points.len() <= if shape.kind == "bezier" { 768 } else { 256 }
            && shape
                .points
                .iter()
                .flatten()
                .all(|v| v.is_finite() && v.abs() <= 1e6),
        "INVALID_VALUE",
        "shape",
        "invalid shape geometry",
    )
}
fn validate_path_geometry(path: &PathGeometryV1) -> Result<()> {
    let shape = Shape {
        kind: "bezier".into(),
        points: path.points.clone(),
    };
    require(
        path.version == 1,
        "UNSUPPORTED_FEATURE",
        "pathGeometry.version",
        "only path geometry version 1 is supported",
    )?;
    validate_shape(&shape)?;
    crate::shape_contents::validate_geometry(path)
}
fn validate_path_style(style: &PathStyleV1) -> Result<()> {
    let stroke = &style.stroke;
    require(
        style.version == 1
            && (0.0..=100.0).contains(&style.trim_start)
            && (0.0..=100.0).contains(&style.trim_end)
            && style.trim_offset.is_finite()
            && style.trim_offset.abs() <= 1.0e9
            && (0.0..=100.0).contains(&style.taper_start_length)
            && (0.0..=100.0).contains(&style.taper_end_length)
            && (0.0..=100.0).contains(&style.start_tip_width)
            && (0.0..=100.0).contains(&style.end_tip_width)
            && stroke.width.is_finite()
            && (0.0..=10_000.0).contains(&stroke.width)
            && stroke.color_linear.is_none_or(|color| {
                color
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            })
            && ["butt", "round", "square"].contains(&stroke.cap.as_str())
            && ["miter", "round", "bevel"].contains(&stroke.join.as_str())
            && stroke.miter_limit.is_finite()
            && (1.0..=4.0).contains(&stroke.miter_limit),
        "INVALID_VALUE",
        "pathStyle",
        "invalid path style or stroke settings",
    )
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LayerTiming {
    pub start: Time,
    pub in_point: Time,
    pub out_point: Time,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackMatte {
    pub layer: String,
    pub mode: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ObjectTransform {
    pub position: [f64; 3],
    pub rotation: [f64; 3],
    pub scale: [f64; 3],
    #[serde(default)]
    pub anchor: [f64; 3],
}
impl Default for ObjectTransform {
    fn default() -> Self {
        Self {
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            anchor: [0.; 3],
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub property: String,
    pub interpolation: String,
    pub keys: Vec<Key>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tangents: Option<TemporalTangents>,
    pub time: Time,
    pub value: Value,
}

/// Normalized time/value distances from a key toward its neighbor.
/// Both axes stay in [0,1], keeping interpolation inside endpoint bounds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemporalTangents {
    pub incoming: [f64; 2],
    pub outgoing: [f64; 2],
    /// An absent side inherits the legacy track interpolation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incoming_mode: Option<TemporalMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outgoing_mode: Option<TemporalMode>,
    /// Optional independent geometric Position handle offsets in layer/parent
    /// coordinates, never normalized temporal time/value weights.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial: Option<SpatialTangents>,
}
#[derive(Debug,Clone,Copy,Default,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpatialTangents {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub incoming: Option<[f64;2]>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub outgoing: Option<[f64;2]>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporalMode { Linear, Bezier, Hold }
impl TemporalTangents {
    pub fn has_side_modes(self) -> bool {
        self.incoming_mode.is_some() || self.outgoing_mode.is_some()
    }
}
impl Track {
    pub fn has_side_modes(&self) -> bool {
        self.keys.iter().any(|k| k.tangents.is_some_and(TemporalTangents::has_side_modes))
    }
}

impl Default for TemporalTangents {
    fn default() -> Self {
        Self {
            incoming: [1. / 3., 0.],
            outgoing: [1. / 3., 0.],
            incoming_mode: None,
            outgoing_mode: None,
            spatial: None,
        }
    }
}


/// Only scalar translation and rotation curves permit signed value influence.
pub const VALUE_OVERSHOOT_FEATURE: &str = "value-overshoot.v1";
pub fn permits_value_overshoot(property: &str) -> bool {
    matches!(property, "positionX" | "positionY" | "rotation" |
        "objectPositionX" | "objectPositionY" | "objectPositionZ" |
        "objectRotationX" | "objectRotationY" | "objectRotationZ")
}
impl Track {
    pub fn has_value_overshoot(&self) -> bool {
        self.keys.iter().any(|k| k.tangents.is_some_and(|h|
            !(0.0..=1.0).contains(&h.incoming[1]) || !(0.0..=1.0).contains(&h.outgoing[1])))
    }
}
fn validate_value_tangents(track: &Track, features: &[String]) -> Result<()> {
    let overshoot = track.has_value_overshoot();
    let enabled = overshoot && permits_value_overshoot(&track.property)
        && features.iter().any(|f| f == VALUE_OVERSHOOT_FEATURE);
    require(!overshoot || enabled, "INVALID_TANGENT", &track.property,
        "signed value weights require a supported scalar transform and value-overshoot.v1")?;
    let value_bounds = if enabled { -2.0..=3.0 } else { 0.0..=1.0 };
    for k in &track.keys {
        if let Some(h) = k.tangents {
            require([h.incoming[0], h.outgoing[0]].into_iter().all(|v| v.is_finite() && (0.0..=1.0).contains(&v))
                && [h.incoming[1], h.outgoing[1]].into_iter().all(|v| v.is_finite() && value_bounds.contains(&v)),
                "INVALID_TANGENT", &track.property, "time weights must be [0,1]; value weights must be within the property range")?;
        }
    }
    // Convex hull of Bezier controls must remain inside valid property bounds.
    // This validates authored handles too, not just those currently active.
    if enabled {
        for pair in track.keys.windows(2) {
            let a = pair[0].value.as_f64().ok_or_else(|| error("INVALID_VALUE",&track.property,"expected scalar transform"))?;
            let b = pair[1].value.as_f64().ok_or_else(|| error("INVALID_VALUE",&track.property,"expected scalar transform"))?;
            for control in [a+(b-a)*pair[0].tangents.unwrap_or_default().outgoing[1],
                b+(a-b)*pair[1].tangents.unwrap_or_default().incoming[1]] {
                property_value(&track.property, &Value::from(control))?;
            }
        }
    }
    Ok(())
}

pub fn validate_key_side_modes(track: &Track, features: &[String]) -> Result<()> {
    require(
        !track.has_side_modes() || features.iter().any(|f| f == "per-key-interpolation.v1"),
        "MISSING_FEATURE", &track.property, "per-key modes require per-key-interpolation.v1",
    )?;
    require(
        track.keys.iter().all(|k| k.tangents.is_none_or(|h| h.incoming_mode != Some(TemporalMode::Hold))),
        "INVALID_TANGENT", &track.property, "Hold applies to the outgoing side only",
    )
}
fn require(ok: bool, code: &str, path: &str, message: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(error(code, path, message))
    }
}
fn id(ids: &mut HashSet<String>, value: &str, path: &str) -> Result<()> {
    require(
        !value.is_empty()
            && value.len() <= 128
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
        "INVALID_ID",
        path,
        "expected 1..128 ASCII identifier characters",
    )?;
    require(
        ids.insert(value.into()),
        "DUPLICATE_ID",
        path,
        "ID is already in use",
    )
}
pub fn position(value: &Value) -> Result<[f64; 2]> {
    let v: [f64; 2] = serde_json::from_value(value.clone())
        .map_err(|_| error("INVALID_VALUE", "position", "expected two finite numbers"))?;
    require(
        v.iter().all(|x| x.is_finite() && x.abs() <= 1e9),
        "INVALID_VALUE",
        "position",
        "position magnitude limit is 1e9",
    )?;
    Ok(v)
}
pub fn opacity(value: &Value) -> Result<f64> {
    let x = value
        .as_f64()
        .ok_or_else(|| error("INVALID_VALUE", "opacity", "expected number"))?;
    require(
        x.is_finite() && (0.0..=1.0).contains(&x),
        "INVALID_VALUE",
        "opacity",
        "expected value in [0,1]",
    )?;
    Ok(x)
}
impl Document {
    pub fn composition(&self) -> &Composition {
        self.compositions
            .iter()
            .find(|c| self.active_composition.as_ref() == Some(&c.id))
            .unwrap_or(&self.compositions[0])
    }
    pub fn composition_mut(&mut self) -> &mut Composition {
        let index = self
            .compositions
            .iter()
            .position(|c| self.active_composition.as_ref() == Some(&c.id))
            .unwrap_or(0);
        &mut self.compositions[index]
    }
    fn validate_composition_graph(&self) -> Result<()> {
        fn visit(
            doc: &Document,
            id: &str,
            stack: &mut Vec<String>,
            count: &mut usize,
        ) -> Result<()> {
            require(
                stack.len() < 8 && !stack.iter().any(|s| s == id),
                "COMPOSITION_CYCLE",
                id,
                "composition nesting must be acyclic and at most 8 levels",
            )?;
            stack.push(id.into());
            let c = doc.compositions.iter().find(|c| c.id == id).unwrap();
            *count += c.layers.len();
            require(
                *count <= 4096,
                "LIMIT_EXCEEDED",
                id,
                "expanded composition exceeds 4096 layers",
            )?;
            for layer in &c.layers {
                if let Some(source) = &layer.source {
                    if doc.compositions.iter().any(|c| &c.id == source) {
                        require(
                            doc.required_features
                                .iter()
                                .any(|f| f == "composition-instances.v1"),
                            "MISSING_FEATURE",
                            source,
                            "composition sources require composition-instances.v1",
                        )?;
                        visit(doc, source, stack, count)?;
                    }
                }
                for effect in &layer.effects {
                    if let Some(ParticleSpriteSource::Precomp { composition_id, .. }) =
                        &effect.sprite_source
                    {
                        if doc
                            .compositions
                            .iter()
                            .any(|item| &item.id == composition_id)
                        {
                            require(
                                doc.required_features
                                    .iter()
                                    .any(|feature| feature == "particle-sprites.v1"),
                                "MISSING_FEATURE",
                                composition_id,
                                "precomposition particle sprites require particle-sprites.v1",
                            )?;
                            visit(doc, composition_id, stack, count)?;
                        }
                    }
                }
            }
            stack.pop();
            Ok(())
        }
        for c in &self.compositions {
            require(
                (2..=32).contains(&c.motion_blur.samples)
                    && c.motion_blur.shutter_angle.is_finite()
                    && (0.0..=720.).contains(&c.motion_blur.shutter_angle),
                "INVALID_VALUE",
                &c.id,
                "motion blur requires 2–32 samples and a 0–720 degree shutter",
            )?;
            require(
                (!c.motion_blur.enabled && c.layers.iter().all(|l| !l.motion_blur))
                    || self.required_features.iter().any(|f| f == "motion-blur.v1"),
                "MISSING_FEATURE",
                &c.id,
                "motion blur requires motion-blur.v1",
            )?;

            visit(self, &c.id, &mut vec![], &mut 0)?;
        }
        Ok(())
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        require(
            bytes.len() <= MAX_JSON_BYTES,
            "LIMIT_EXCEEDED",
            "document",
            "JSON input exceeds 16 MiB",
        )?;
        let mut d: Self = serde_json::from_slice(bytes)
            .map_err(|e| error("INVALID_DOCUMENT", "document", &e.to_string()))?;
        d.validate()?;
        for c in &mut d.compositions {
            c.fps = c.fps.validated()?;
            c.duration = c.duration.validated()?;
            for l in &mut c.layers {
                if let Some(timing) = &mut l.timing {
                    timing.start = timing.start.validated()?;
                    timing.in_point = timing.in_point.validated()?;
                    timing.out_point = timing.out_point.validated()?;
                }
                for t in l
                    .tracks
                    .iter_mut()
                    .chain(l.modifiers.iter_mut().flat_map(|m| &mut m.tracks))
                {
                    for k in &mut t.keys {
                        k.time = k.time.validated()?;
                    }
                }
            }
        }
        Ok(d)
    }
    pub fn validate(&self) -> Result<()> {
        crate::guide_layer::validate(self)?;
        crate::curve3d::validate(self)?;
        crate::modifiers::validate(self)?;
        for layer in self.compositions.iter().flat_map(|c| &c.layers) {
            crate::expressions::validate(layer)?;
            crate::animation_nodes::validate(layer)?;
            require(layer.animation_nodes.is_empty()||self.required_features.iter().any(|f|f=="animation-nodes.v1"),"MISSING_FEATURE",&layer.id,"Animation nodes require animation-nodes.v1")?;
            require(!layer.animation_nodes.iter().any(|m|m.kind.math())||self.required_features.iter().any(|f|f==crate::motion_math::FEATURE),"MISSING_FEATURE",&layer.id,"Motion Math requires motion-math.v1")?;
            require(
                !layer.solo || self.required_features.iter().any(|f| f == "layer-solo.v1"),
                "MISSING_FEATURE",
                &layer.id,
                "Solo layers require layer-solo.v1",
            )?;
            require(
                !layer.scale_unlinked
                    || self.required_features.iter().any(|f| f == "scale-link.v1"),
                "UNSUPPORTED_FEATURE",
                &layer.id,
                "An unlinked scale switch requires scale-link.v1",
            )?;
            require(
                layer.expressions.is_empty()
                    || self
                        .required_features
                        .iter()
                        .any(|f| f == "scalar-expressions.v1"),
                "MISSING_FEATURE",
                "expressions",
                "Expressions require scalar-expressions.v1",
            )?;
        }
        crate::precision::validate(self)?;
        crate::source_color::validate(self)?;
        crate::color_finishing::validate(self)?;
        crate::project_color::validate(self)?;
        crate::assumed_input::validate(self)?;
        crate::video_input_color::validate(self)?;
        crate::material_instance_variation::validate(self)?;
        crate::lighting::validate(self)?;
        crate::text3d::materials::validate(self)?;
        crate::face_materials::validate(self)?;
        crate::uv_placement::validate(self)?;
        crate::glb_import::validate(self)?;
        crate::parenting::validate(self)?;
        crate::parenting3d::validate(self)?;
        crate::rigging::validate(self)?;
        crate::ik::validate(self)?;
        crate::node_graph::validate(self)?;
        crate::timeline_groups::validate(self)?;
        crate::workflows::validate(self)?;
        crate::markers::validate(self)?;
        crate::tracking::validate(self)?;
        crate::stabilization::validate(self)?;
        crate::mask_tracking::validate(self)?;
        crate::camera_solve::validate(self)?;
        crate::camera_solve::validate_shadow_catchers(self)?;
        crate::roto::validate(self)?;
        let curved = self
            .assets
            .iter()
            .filter_map(|a| a.shape.as_ref())
            .chain(self.compositions.iter().flat_map(|c| {
                c.layers
                    .iter()
                    .flat_map(|l| l.shape.iter().chain(l.masks.iter().map(|m| &m.shape)))
            }))
            .any(|s| s.kind == "bezier");
        require(
            !curved
                || self
                    .required_features
                    .iter()
                    .any(|f| f == "bezier-paths.v1"),
            "UNSUPPORTED_FEATURE",
            "shape",
            "Bezier paths require bezier-paths.v1",
        )?;
        for item in &self.assets {
            if item.kind == "text" {
                let text = crate::text::source(self, &item.id).ok_or_else(|| {
                    error("INVALID_TEXT", &item.id, "Editable text metadata missing")
                })?;
                require(
                    self.required_features.iter().any(|f| f == "live-text.v1")
                        && text.size.is_finite()
                        && text.size > 0.
                        && text.size <= 512.
                        && text.spacing.is_finite()
                        && text.spacing.abs() <= 100.
                        && text.valid_leading()
                            && text.valid_gaps()
                            && text.valid_baselines()
                            && (text.baseline_offsets.is_empty() || self.required_features.iter().any(|f| f == crate::text::BASELINE_FEATURE))
                            && (text.gap_adjustments.is_empty() || self.required_features.iter().any(|f| f == crate::text::GAP_FEATURE))
                            && (text.synthesis.is_default() || self.required_features.iter().any(|f| f == crate::text::SYNTHESIS_FEATURE))
                        && text.stroke_width.is_finite()
                        && (0.0..=100.).contains(&text.stroke_width)
                        && text.content.len() <= 16384
                        && (1..=1000).contains(&text.weight)
                        && ["normal", "italic", "oblique"].contains(&text.font_style.as_str())
                        && ["start", "middle", "end"].contains(&text.alignment.as_str()),
                    "INVALID_TEXT",
                    &item.id,
                    "Invalid text properties or missing live-text.v1 feature",
                )?;
            }
        }
        require(
            self.format == "aetherflow.project" && self.schema_version == 1,
            "UNSUPPORTED_FORMAT",
            "schemaVersion",
            "only aetherflow.project schema 1 is supported",
        )?;
        require(
            self.required_features
                .iter()
                .all(|f| FEATURES.contains(&f.as_str())),
            "UNSUPPORTED_FEATURE",
            "requiredFeatures",
            "unknown required feature",
        )?;
        require(
            self.assets.len() <= MAX_PROJECT_ITEMS
                && self.assets.iter().filter(|a|a.kind!="mesh").count() <= MAX_NON_MESH_ITEMS
                && !self.compositions.is_empty()
                && self.compositions.len() <= 32,
            "UNSUPPORTED_FEATURE",
            "compositions/assets",
            "1..32 compositions, up to 4096 project items including at most 256 non-mesh items (256 project items for non-mesh artwork)",
        )?;
        require(
            self.extensions
                .keys()
                .all(|s| s.contains('.') && s.len() <= 256),
            "INVALID_EXTENSION",
            "extensions",
            "extension keys must be namespaced",
        )?;
        crate::caustic_scope::validate_authored(self)?;
        let mut ids = HashSet::new();
        id(&mut ids, &self.document_id, "documentId")?;
        if !self.assets.is_empty() {
            require(
                self.required_features
                    .iter()
                    .any(|f| f == "project-items.v1"),
                "MISSING_FEATURE",
                "assets",
                "project items require project-items.v1",
            )?;
        }
        for item in &self.assets {
            if let Some(path) = &item.path_geometry {
                require(
                    matches!(item.kind.as_str(), "solid" | "shape")
                        && item.shape.is_none()
                        && self
                            .required_features
                            .iter()
                            .any(|f| f == "path-strokes.v1"),
                    "MISSING_FEATURE",
                    &item.id,
                    "path geometry requires a native solid/Shape item, no legacy shape, and path-strokes.v1",
                )?;
                require(
                    path.geometry_modifiers.is_empty() || item.kind == "shape",
                    "INVALID_VALUE",
                    &item.id,
                    "geometry modifiers require a dedicated Shape item",
                )?;
                require(path.geometry_modifiers.iter().all(|m|m.tracks.is_empty())||self.required_features.iter().any(|f|f==crate::shape_contents::ANIMATION_FEATURE),
                    "MISSING_FEATURE",&item.id,"Geometry animation requires shape-contents-animation.v1")?;
                validate_path_geometry(path)?;
            }
            if item.kind == "shape" {
                require(
                    item.path_geometry.is_some()
                        && item.shape.is_none()
                        && item.path.is_none()
                        && item.primitive.is_none()
                        && item.duration.is_none()
                        && self.required_features.iter().any(|f| f == crate::shape_contents::FEATURE),
                    "INVALID_GEOMETRY",
                    &item.id,
                    "Shape item requires shape-contents.v1 and native cubic geometry",
                )?;
            }
            if let Some(shape) = &item.shape {
                require(
                    item.kind == "solid"
                        && self
                            .required_features
                            .iter()
                            .any(|f| f == "project-shapes.v1"),
                    "MISSING_FEATURE",
                    &item.id,
                    "shape sources require project-shapes.v1 and solid material",
                )?;
                validate_shape(shape)?;
            }
            id(&mut ids, &item.id, "item.id")?;
            require(
                [
                    "solid", "null", "image", "video", "audio", "vector", "mesh", "text", "shape",
                ]
                .contains(&item.kind.as_str()),
                "UNSUPPORTED_FEATURE",
                &item.id,
                "unsupported project item type",
            )?;
            if item.kind == "null" {
                require(
                    self.required_features.iter().any(|f| f == "null-items.v1")
                        && item.path.is_none(),
                    "MISSING_FEATURE",
                    &item.id,
                    "Null sources require null-items.v1 and no media path",
                )?;
            }
            if let Some(p) = &item.primitive {
                p.validate()?;
                if let Some(g)=&p.geometry{
                    require(self.required_features.iter().any(|f|f==crate::geometry::FEATURE),"MISSING_FEATURE",&item.id,"Live Geometry requires procedural-geometry.v1")?;
                    require(!matches!(g,crate::geometry::Geometry::VolumeToMesh(_))||self.required_features.iter().any(|f|f==crate::volume_to_mesh::FEATURE),"MISSING_FEATURE",&item.id,"Volume to Mesh requires native-volume-to-mesh.v1")?;
                    require(!matches!(g,crate::geometry::Geometry::WaterSurface(_))||self.required_features.iter().any(|f|f==crate::water_surface::FEATURE),"MISSING_FEATURE",&item.id,"Native open Water Surface requires native-water-surface.v1")?;
                    require(!matches!(g,crate::geometry::Geometry::ProfileCollection(_))||self.required_features.iter().any(|f|f==crate::profile_collection::FEATURE),"MISSING_FEATURE",&item.id,"Profile collection requires profile-collection.v1")?;
                    require(!crate::geometry::uses_curved_stone(self,g)||self.required_features.iter().any(|f|f==crate::stone_modifiers::CURVED_PROFILE_FEATURE),"MISSING_FEATURE",&item.id,"Curved Stone Profile requires stone-curved-profile.v1; reapply its native geometry source")?;
                    require(!crate::geometry::uses_boolean(g)||self.required_features.iter().any(|f|f==crate::boolean_geometry::FEATURE),"MISSING_FEATURE",&item.id,"Boolean requires native-convex-boolean.v1")?;
                    require(!crate::mesh_modifiers::uses_cut_lip_post(g)||self.required_features.iter().any(|f|f==crate::mesh_modifiers::CUT_LIP_POST_FEATURE),"MISSING_FEATURE",&item.id,"Protected cut-lip post-stack feature required")?;
                    require(!crate::geometry::uses_rectilinear_boolean(g)||self.required_features.iter().any(|f|f==crate::boolean_geometry::RECTILINEAR_FEATURE),"MISSING_FEATURE",&item.id,"Rectilinear Boolean requires native-rectilinear-boolean.v1")?;
                    require(!crate::geometry::uses_manifold_boolean(g)||self.required_features.iter().any(|f|f==crate::boolean_geometry::MANIFOLD_FEATURE),"MISSING_FEATURE",&item.id,"Manifold Boolean requires native-manifold-boolean.v1")?;
                    require(!crate::mesh_modifiers::uses_mesh_custom_bevel(g)||self.required_features.iter().any(|f|f==crate::mesh_modifiers::BEVEL_CUSTOM_FEATURE),"MISSING_FEATURE",&item.id,"Mesh local custom Profile bevel requires mesh-local-edge-bevel-profile.v1")?;
                    require(!crate::mesh_modifiers::uses_fractal(g)||self.required_features.iter().any(|f|f==crate::fractal_deform::FEATURE),"MISSING_FEATURE",&item.id,"Fractal Deform requires native-fractal-deform.v1")?;
                    require(!crate::mesh_modifiers::uses_fractal_high_detail(g)||self.required_features.iter().any(|f|f==crate::fractal_deform::HIGH_DETAIL_FEATURE),"MISSING_FEATURE",&item.id,"High Detail Fractal Deform requires native-fractal-deform-high-detail.v1")?;
                    require(!crate::mesh_modifiers::uses_texture_displace(g)||self.required_features.iter().any(|f|f==crate::texture_displace::FEATURE),"MISSING_FEATURE",&item.id,"Texture Displace requires native-still-texture-displace.v1")?;
                    require(!crate::mesh_modifiers::uses_mesh_bevel(g)||self.required_features.iter().any(|f|f==crate::mesh_modifiers::BEVEL_FEATURE),"MISSING_FEATURE",&item.id,"Mesh local bevel requires mesh-local-edge-bevel.v1")?;
                    require(!crate::mesh_modifiers::uses_uv_placement(g)||self.required_features.iter().any(|f|f==crate::geometry_uv::FEATURE),"MISSING_FEATURE",&item.id,"Geometry UV Placement requires geometry-uv-placement-node.v1")?;
                    require(!crate::geometry::uses_mesh_modifiers(g)||self.required_features.iter().any(|f|f==crate::mesh_modifiers::FEATURE),"MISSING_FEATURE",&item.id,"Ordered mesh Chip requires mesh-fracture-stack.v1")?;
                    require(!matches!(g,crate::geometry::Geometry::Remesh(_))||self.required_features.iter().any(|f|f==crate::remesh_geometry::FEATURE),"MISSING_FEATURE",&item.id,"Remesh requires geometry-remesh.v1")?;
                    let mut inner=g;while let Some(next)=match inner{crate::geometry::Geometry::Remesh(r)=>Some(r.source.as_ref()),crate::geometry::Geometry::MeshModifiers(r)=>Some(r.source.as_ref()),_=>None}{inner=next;}
                    require(!crate::geometry::uses_curve_profile(self,inner)||self.required_features.iter().any(|f|f==crate::curve3d::PROFILE_FEATURE),"MISSING_FEATURE",&item.id,"Live Curve3D profile requires curve3d-live-profile.v1")?;
                    require(!crate::geometry::uses_fill_profile(inner)||self.required_features.iter().any(|f|f==crate::profile_solid::FILL_FEATURE),"MISSING_FEATURE",&item.id,"Fill Profile requires native-profile-fill.v1")?;
                    require(!matches!(inner,crate::geometry::Geometry::CellTerraces(_))||self.required_features.iter().any(|f|f==crate::cell_terraces::FEATURE),"MISSING_FEATURE",&item.id,"Cell terraces require cell-terrace-geometry.v1")?;
                    require(!matches!(inner,crate::geometry::Geometry::Deform(_))||self.required_features.iter().any(|f|f==crate::deformation::FEATURE),"MISSING_FEATURE",&item.id,"Twist/Bend requires geometry-twist-bend.v1")?;
                    require(!crate::modeling_nodes::uses_cap_transforms(inner)||self.required_features.iter().any(|f|f==crate::quad_model::INTERACTIVE_EXTRUDE_FEATURE),"MISSING_FEATURE",&item.id,"Independent cap transforms require native-cube-cap-transforms.v1")?;
                    require(!crate::modeling_nodes::uses_cap_flare(inner)||self.required_features.iter().any(|f|f==crate::quad_model::CAP_FLARE_FEATURE),"MISSING_FEATURE",&item.id,"Expanded native caps require native-cube-cap-flare.v1")?;
                    require(!crate::modeling_nodes::uses_cap_insets(inner)||self.required_features.iter().any(|f|f==crate::quad_model::INTERACTIVE_INSET_FEATURE),"MISSING_FEATURE",&item.id,"Independent cap insets require native-cube-cap-insets.v1")?;
                    require(!crate::modeling_nodes::uses_ordered_bevel(inner)||self.required_features.iter().any(|f|f==crate::quad_model::ORDERED_BEVEL_FEATURE),"MISSING_FEATURE",&item.id,"Ordered cube bevel requires ordered-cube-bevel.v1")?;
                    require(!crate::modeling_nodes::uses_local_dihedral_bevel(self,g)||self.required_features.iter().any(|f|f==crate::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE),"MISSING_FEATURE",&item.id,"Local signed-dihedral bevel requires ordered-local-dihedral-bevel.v1")?;
                    require(!crate::modeling_nodes::uses_local_concave_chamfer(g)||self.required_features.iter().any(|f|f==crate::quad_model::LOCAL_CONCAVE_CHAMFER_FEATURE),"MISSING_FEATURE",&item.id,"Local concave chamfer requires ordered-local-concave-chamfer.v1")?;
                    require(!crate::modeling_nodes::uses_convex_segmented_bevel(g)||self.required_features.iter().any(|f|f==crate::quad_model::CONVEX_SEGMENTED_BEVEL_FEATURE),"MISSING_FEATURE",&item.id,"Convex transformed segmented bevel requires ordered-convex-segmented-bevel.v1")?;
                    require(!crate::modeling_nodes::uses_stacked_segmented_bevel(g)||self.required_features.iter().any(|f|f==crate::quad_model::STACKED_SEGMENTED_BEVEL_FEATURE),"MISSING_FEATURE",&item.id,"Ordered segmented bevel requires ordered-segmented-cube-bevel.v1")?;
                    require(self.required_features.iter().any(|f|f==crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE)||!crate::geometry::uses_decorative_bevel_profile(self,g),"MISSING_FEATURE",&item.id,"Decorative monotone bevel requires decorative-monotone-bevel-profile.v1")?;
                    require(!crate::geometry::uses_custom_bevel_profile(g)||self.required_features.iter().any(|f|f==crate::stone_modifiers::CUSTOM_BEVEL_PROFILE_FEATURE),"MISSING_FEATURE",&item.id,"Custom Edge Bevel Profile requires cube-edge-bevel-profile.v1")?;
                    require(!matches!(inner,crate::geometry::Geometry::StoneModifiers(s) if s.has_segmented_bevel())||self.required_features.iter().any(|f|f==crate::stone_modifiers::SEGMENTED_BEVEL_FEATURE),"MISSING_FEATURE",&item.id,"Segmented Edge Bevel requires segmented-cube-edge-bevel.v1")?;
                    require(!(matches!(inner,crate::geometry::Geometry::StoneModifiers(_))||matches!(inner,crate::geometry::Geometry::ProfileCollection(c) if matches!(c.operation,crate::profile_collection::Operation::Stone{..})))||self.required_features.iter().any(|f|f==crate::stone_modifiers::FEATURE),"MISSING_FEATURE",&item.id,"Stone modifiers require stone-geometry-modifiers.v1")?;
                    require(!matches!(inner,crate::geometry::Geometry::StoneModifiers(s) if s.has_facet())||self.required_features.iter().any(|f|f==crate::stone_modifiers::FACET_FEATURE),"MISSING_FEATURE",&item.id,"Directional Facet requires stone-directional-facet.v1")?;
                    require(!matches!(inner,crate::geometry::Geometry::StoneModifiers(s) if s.has_shoulder())||self.required_features.iter().any(|f|f==crate::stone_modifiers::SHOULDER_FEATURE),"MISSING_FEATURE",&item.id,"Fracture Shoulder requires stone-fracture-shoulder.v1")?;
                    require(!matches!(inner,crate::geometry::Geometry::StoneModifiers(s) if s.has_multiple_shoulders())||self.required_features.iter().any(|f|f==crate::stone_modifiers::MULTI_SHOULDER_FEATURE),"MISSING_FEATURE",&item.id,"Multiple Fracture Shoulders require stone-multi-fracture-shoulder.v1")?;
                    require(!matches!(inner,crate::geometry::Geometry::StoneModifiers(s) if s.has_planar_fissure())||self.required_features.iter().any(|f|f==crate::stone_modifiers::PLANAR_FISSURE_FEATURE),"MISSING_FEATURE",&item.id,"Planar Fissure requires stone-planar-fissure.v1")?;
                    require(!matches!(inner,crate::geometry::Geometry::StoneModifiers(s) if s.has_fissure())||self.required_features.iter().any(|f|f==crate::stone_modifiers::FISSURE_FEATURE),"MISSING_FEATURE",&item.id,"Fissure requires stone-fissure-groove.v1")?;
                    if let crate::geometry::Geometry::Solid(s)=inner{
                        require(!s.metric_uvs||self.required_features.iter().any(|f|f==crate::profile_solid::METRIC_UV_FEATURE),"MISSING_FEATURE",&item.id,"Metric Bevel UV requires feature marker")?;
                        let fine_marker=if matches!(s.form,crate::profile_solid::Form::RoundedBevel{..}){crate::profile_solid::ROUNDED_CAP_FEATURE}else{crate::profile_solid::FINE_RELIEF_FEATURE};
                        require(!s.edge_relief||self.required_features.iter().any(|f|f==crate::profile_solid::EDGE_RELIEF_FEATURE),"MISSING_FEATURE",&item.id,"Edge-local cap relief requires feature marker")?;
                        require(!s.fine_relief||self.required_features.iter().any(|f|f==fine_marker),"MISSING_FEATURE",&item.id,"Fine Bevel relief requires feature marker")?;
                        require(!matches!(s.form,crate::profile_solid::Form::RoundedBevel{..})||self.required_features.iter().any(|f|f==crate::profile_solid::ROUNDED_BEVEL_FEATURE),"MISSING_FEATURE",&item.id,"Rounded Bevel requires feature marker")?;
                    }
                    crate::geometry::evaluate(self,g,Time::new(0,1)?)?;
                }
                require(!crate::primitives::is_plane(item)||self.required_features.iter().any(|f|f==crate::primitives::PLANAR_DECAL_FEATURE),"MISSING_FEATURE",&item.id,"Open native Plane requires planar-decal-mesh.v1")?;
                require(
                    p.source.is_none()
                        || self
                            .required_features
                            .iter()
                            .any(|f| f == "primitive-source-properties.v1"),
                    "MISSING_FEATURE",
                    &item.id,
                    "Source settings require primitive-source-properties.v1",
                )?;
                require(
                    item.kind == "mesh"
                        && item.path.is_none()
                        && self
                            .required_features
                            .iter()
                            .any(|f| f == "native-primitives.v1"),
                    "INVALID_GEOMETRY",
                    &item.id,
                    "Native mesh requires native-primitives.v1 and no file path",
                )?;
            }
            if !matches!(item.kind.as_str(), "solid" | "null" | "shape") && item.primitive.is_none() {
                require(
                    self.required_features
                        .iter()
                        .any(|f| f == "media-sources.v1")
                        && item
                            .path
                            .as_ref()
                            .is_some_and(|p| !p.is_empty() && p.len() <= 4096 && !p.contains('\0')),
                    "INVALID_SOURCE",
                    &item.id,
                    "media requires a file path and media-sources.v1",
                )?;
            }
            require(
                item.duration
                    .is_none_or(|d| d.is_finite() && d > 0. && d <= 86400.),
                "INVALID_VALUE",
                &item.id,
                "source duration must be within one day",
            )?;
            require(
                item.size
                    .iter()
                    .all(|x| x.is_finite() && *x > 0. && *x <= 1e9)
                    && item
                        .color_linear
                        .iter()
                        .all(|x| x.is_finite() && (0.0..=1.).contains(x)),
                "INVALID_VALUE",
                &item.id,
                "invalid source dimensions or color",
            )?;
        }
        for c in &self.compositions {
            id(&mut ids, &c.id, "composition.id")?;
        }
        require(
            self.active_composition
                .as_ref()
                .is_none_or(|id| self.compositions.iter().any(|c| &c.id == id)),
            "INVALID_REFERENCE",
            "activeComposition",
            "composition missing",
        )?;
        require(
            self.compositions.len() == 1
                || self
                    .required_features
                    .iter()
                    .any(|f| f == "composition-instances.v1"),
            "MISSING_FEATURE",
            "compositions",
            "multiple compositions require composition-instances.v1",
        )?;
        let mut key_count = 0;
        for c in &self.compositions {
            if let Some([w,h])=c.default_camera_reference {
                require(w>0&&h>0&&w<=MAX_GPU_CANVAS_DIMENSION&&h<=MAX_GPU_CANVAS_DIMENSION&&u64::from(w)*u64::from(h)<=MAX_GPU_CANVAS_PIXELS&&self.required_features.iter().any(|f|f==crate::scene_render_settings::CAMERA_RESIZE_FEATURE),"INVALID_VALUE",&c.id,"Implicit camera reference requires a bounded original canvas and camera-resolution-framing.v1")?;
            }
            let pixels = (c.width as u64).saturating_mul(c.height as u64);
            let large_canvas = self
                .required_features
                .iter()
                .any(|feature| feature == "gpu-large-canvas.v1");
            let max_pixels = if large_canvas {
                MAX_GPU_CANVAS_PIXELS
            } else {
                MAX_PIXELS as u64
            };
            require(
                c.width > 0
                    && c.height > 0
                    && (!large_canvas
                        || (c.width <= MAX_GPU_CANVAS_DIMENSION
                            && c.height <= MAX_GPU_CANVAS_DIMENSION))
                    && pixels <= max_pixels,
                "LIMIT_EXCEEDED",
                "dimensions",
                if large_canvas {
                    "GPU large-canvas dimensions exceed the 8192-pixel side or 16777216-pixel project limit"
                } else {
                    "dimensions must be positive and total pixels <= 2073600 unless gpu-large-canvas.v1 is required"
                },
            )?;
            require(c.render_engine.engine.is_default() || self.required_features.iter().any(|f|f==crate::scene_render_settings::ENGINE_FEATURE),
                "MISSING_FEATURE","renderEngine.engine","Fast Raster requires composition-render-engine.v1")?;
            require(!c.render_engine.preview.bounded_scene_dispatch&&!c.render_engine.final_render.bounded_scene_dispatch || self.required_features.iter().any(|f|f==crate::scene_render_settings::BOUNDED_SCENE_DISPATCH_FEATURE),
                "MISSING_FEATURE","renderEngine.boundedSceneDispatch","Bounded scene dispatch requires bounded-scene-dispatch.v1")?;
            require(!c.render_engine.preview.wavefront_diffuse_gi&&!c.render_engine.final_render.wavefront_diffuse_gi || self.required_features.iter().any(|f|f==crate::scene_render_settings::WAVEFRONT_DIFFUSE_GI_FEATURE),
                "MISSING_FEATURE","renderEngine.wavefrontDiffuseGi","Wavefront diffuse GI requires wavefront-diffuse-gi.v1")?;
            require(!c.render_engine.preview.wavefront_banded_residency&&!c.render_engine.final_render.wavefront_banded_residency || self.required_features.iter().any(|f|f==crate::scene_render_settings::WAVEFRONT_BANDED_RESIDENCY_FEATURE),
                "MISSING_FEATURE","renderEngine.wavefrontBandedResidency","Banded wavefront residency requires wavefront-banded-residency.v1")?;
            require(!c.render_engine.preview.local_opaque_shadow_acceleration&&!c.render_engine.final_render.local_opaque_shadow_acceleration || self.required_features.iter().any(|f|f==crate::scene_render_settings::LOCAL_OPAQUE_SHADOW_FEATURE),
                "MISSING_FEATURE","renderEngine.localOpaqueShadowAcceleration","Local opaque shadow acceleration requires local-opaque-shadow-acceleration.v1")?;
            require(c.render_engine.preview.diffuse_path_samples==0&&c.render_engine.final_render.diffuse_path_samples==0 || self.required_features.iter().any(|f|f==crate::scene_render_settings::DIFFUSE_PATH_SAMPLES_FEATURE),
                "MISSING_FEATURE","renderEngine.diffusePathSamples","Independent diffuse path samples require diffuse-path-samples.v1")?;
            require(!c.render_engine.preview.diffuse_gi_denoise&&!c.render_engine.final_render.diffuse_gi_denoise || self.required_features.iter().any(|f|f==crate::scene_render_settings::DIFFUSE_GI_DENOISE_FEATURE),
                "MISSING_FEATURE","renderEngine.diffuseGiDenoise","Diffuse GI denoise requires diffuse-gi-denoise.v1")?;
            require([c.render_engine.preview,c.render_engine.final_render].iter().all(|p|!(p.diffuse_gi_denoise&&p.diffuse_bounce&&p.reflection_denoise&&p.scene_reflections)),
                "INVALID_VALUE","renderEngine.diffuseGiDenoise","Experimental GI and reflection denoisers cannot share one active rendering pass")?;
            require(!c.render_engine.preview.directional_diffuse_transport&&!c.render_engine.final_render.directional_diffuse_transport || self.required_features.iter().any(|f|f==crate::scene_render_settings::DIRECTIONAL_DIFFUSE_FEATURE),
                "MISSING_FEATURE","renderEngine.directionalDiffuseTransport","Directional diffuse transport requires directional-diffuse-transport.v1")?;
            require(!c.render_engine.preview.mapped_secondary&&!c.render_engine.final_render.mapped_secondary || self.required_features.iter().any(|f|f==crate::scene_render_settings::MAPPED_SECONDARY_FEATURE),
                "MISSING_FEATURE","renderEngine.mappedSecondary","Explicit mapped secondary requires mapped-secondary-materials.v1")?;
            require(c.render_engine.valid(), "INVALID_VALUE","renderEngine","Render pass ranges or SDR exposure ±10 EV invalid")?;
            require(c.render_engine.tone_mapping.is_default() || self.required_features.iter().any(|f|f==crate::color_finishing::TONE_FEATURE),
                "MISSING_FEATURE","renderEngine.toneMapping","Explicit SDR tone mapping requires sdr-tone-mapping.v1")?;
            require(!c.render_engine.tone_mapping.gamut_compression||self.required_features.iter().any(|f|f==crate::color_finishing::GAMUT_FEATURE),"MISSING_FEATURE","renderEngine.toneMapping","Explicit SDR gamut compression requires sdr-gamut-compression.v1")?;
            require(c.render_engine.is_default() || self.required_features.iter().any(|f| f == "render-engine-properties.v1"),
                "INVALID_VALUE", "renderEngine", "Non-default render passes require render-engine-properties.v1")?;
            require(
                [1, 4, 16, 64].contains(&c.scene_samples)
                    && (c.scene_samples < 16
                        || self
                            .required_features
                            .iter()
                            .any(|f| f == "scene-quality.v1"))
                    && (c.scene_samples == 1
                        || self
                            .required_features
                            .iter()
                            .any(|f| f == "scene-antialias.v1")),
                "INVALID_VALUE",
                "sceneSamples",
                "1/4/16/64 samples; antialias feature for 4+, scene-quality.v1 for 16+",
            )?;
            require(
                c.fps.validated()?.num > 0 && c.duration.validated()?.num > 0,
                "INVALID_TIME",
                "fps/duration",
                "rate and duration must be positive",
            )?;
            require(
                c.working_space == "linear-srgb" && c.coverage == "pixel-center-point-v1",
                "UNSUPPORTED_FEATURE",
                "color/coverage",
                "only linear-sRGB point coverage supported",
            )?;
            require(
                c.layers.len() <= MAX_LAYERS,
                "LIMIT_EXCEEDED",
                "layers",
                "expected 0..4096 authored layers; native geometry and other artwork have separate evaluated budgets",
            )?;
            require(
                c.layer_order.len() == c.layers.len(),
                "INVALID_REFERENCE",
                "layerOrder",
                "every layer must be listed exactly once",
            )?;
            let order: HashSet<_> = c.layer_order.iter().collect();
            require(
                order.len() == c.layers.len(),
                "INVALID_REFERENCE",
                "layerOrder",
                "duplicate layer order ID",
            )?;

            for l in &c.layers {
                require(
                    !l.spatial_coordinates
                        || self
                            .required_features
                            .iter()
                            .any(|f| f == "spatial-coordinates.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "spatial coordinates require spatial-coordinates.v1",
                )?;
                if expanded_blend_mode(&l.blend) {
                    require(!l.scene_3d, "UNSUPPORTED_FEATURE", &l.id, "Expanded blend modes apply to 2D visual layers")?;
                    require(self.required_features.iter().any(|f| f == EXPANDED_BLEND_FEATURE),
                        "MISSING_FEATURE", &l.id, "Expanded blend modes require expanded-blend-modes.v1")?;
                }
                if l.blend != "normal" || l.matte.is_some() {
                    require(
                        self.required_features
                            .iter()
                            .any(|f| f == "blend-mattes.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "blend modes and mattes require blend-mattes.v1",
                    )?;
                }
                require(
                    l.spatial_anchor
                        .iter()
                        .all(|v| v.is_finite() && v.abs() <= 1e9),
                    "INVALID_TRANSFORM",
                    &l.id,
                    "invalid 3D anchor",
                )?;
                let mut seen = HashSet::new();
                seen.insert(l.id.as_str());
                let mut current = l;
                while let Some(matte) = &current.matte {
                    require(
                        MATTE_MODES.contains(&matte.mode.as_str()),
                        "INVALID_VALUE",
                        &current.id,
                        "unknown matte mode",
                    )?;
                    require(
                        seen.insert(&matte.layer),
                        "INVALID_REFERENCE",
                        &l.id,
                        "matte connections cannot form a cycle",
                    )?;
                    require(
                        seen.len() <= 8,
                        "LIMIT_EXCEEDED",
                        &l.id,
                        "matte chain exceeds eight layers",
                    )?;
                    current = c
                        .layers
                        .iter()
                        .find(|source| source.id == matte.layer)
                        .ok_or_else(|| {
                            error(
                                "INVALID_REFERENCE",
                                &l.id,
                                "matte source must belong to this composition",
                            )
                        })?;
                }
                id(&mut ids, &l.id, "layer.id")?;
                require(
                    order.contains(&l.id),
                    "INVALID_REFERENCE",
                    "layerOrder",
                    "layer missing from order",
                )?;
                require(
                    ["solid", "null", "camera", "light", "adjustment"].contains(&l.kind.as_str())
                        && BLEND_MODES.contains(&l.blend.as_str()),
                    "UNSUPPORTED_FEATURE",
                    &l.id,
                    "unsupported layer type or blend mode",
                )?;
                if l.kind == "adjustment" {
                    require(
                        self.required_features
                            .iter()
                            .any(|feature| feature == "adjustment-layers.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "Adjustment layers require adjustment-layers.v1",
                    )?;
                    require(l.source.is_none() && l.shape.is_none() && !l.scene_3d
                        && l.matte.is_none() && l.blend == "normal",
                        "UNSUPPORTED_FEATURE", &l.id,
                        "Adjustment layers require Normal, 2D, no source, shape or track matte")?;
                    require(
                        l.masks.is_empty() || self.required_features.iter().any(|f| f == "masked-adjustment-layers.v1"),
                        "MISSING_FEATURE", &l.id,
                        "Adjustment masks require masked-adjustment-layers.v1",
                    )?;
                }
                if l.kind == "null" {
                    require(
                        self.required_features.iter().any(|f| f == "null-items.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "Null layers require null-items.v1",
                    )?;
                }
                require(
                    l.size.iter().all(|x| x.is_finite() && *x > 0. && *x <= 1e9),
                    "INVALID_VALUE",
                    &l.id,
                    "solid size must be positive and <= 1e9",
                )?;
                require(
                    l.position.iter().all(|x| x.is_finite() && x.abs() <= 1e9),
                    "INVALID_VALUE",
                    &l.id,
                    "position out of range",
                )?;
                require(
                    l.color_linear
                        .iter()
                        .all(|x| x.is_finite() && (0.0..=1.0).contains(x))
                        && l.opacity.is_finite()
                        && (0.0..=1.0).contains(&l.opacity),
                    "INVALID_VALUE",
                    &l.id,
                    "SDR colors/alpha/opacity must be in [0,1]",
                )?;
                if let Some(source) = &l.source {
                    require(
                        self.assets.iter().any(|a| &a.id == source)
                            || self.compositions.iter().any(|c| &c.id == source),
                        "INVALID_REFERENCE",
                        &l.id,
                        "missing project item",
                    )?;
                }
                if let Some(timing) = &l.timing {
                    let start = timing.start.validated()?;
                    let begin = timing.in_point.validated()?;
                    let end = timing.out_point.validated()?;
                    require(
                        start.seconds().abs() <= 86400.
                            && begin.num >= 0
                            && begin.compare(end).is_lt()
                            && !end.compare(c.duration).is_gt(),
                        "INVALID_TIME",
                        &l.id,
                        "layer timing needs 0 <= in < out <= duration and a bounded source start",
                    )?;
                    require(
                        self.required_features
                            .iter()
                            .any(|f| f == "layer-timing.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "timing requires layer-timing.v1",
                    )?;
                }
                if let Some(shape) = &l.shape {
                    validate_shape(shape)?;
                }
                property_value("edgeFeather", &serde_json::json!(l.edge_feather))?;
                if l.edge_feather > 0.0 {
                    require(
                        can_feather_shape_edge(self, l),
                        "INVALID_VALUE",
                        &l.id,
                        "edge feather requires native 2D solid-backed shape geometry",
                    )?;
                    require(
                        self.required_features.iter().any(|f| f == "shape-edge-feather.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "edge feather requires shape-edge-feather.v1",
                    )?;
                }
                let path_source = l.source.as_ref().and_then(|source| {
                    self.assets
                        .iter()
                        .find(|item| &item.id == source && item.path_geometry.is_some())
                });
                require(
                    path_source.is_some() == l.path_style.is_some(),
                    "INVALID_VALUE",
                    &l.id,
                    "path geometry sources require pathStyle, and pathStyle requires a path geometry source",
                )?;
                if path_source.is_some_and(|item| item.kind == "shape") {
                    require(
                        !l.scene_3d && l.shape.is_none() && l.kind == "solid",
                        "UNSUPPORTED_FEATURE",
                        &l.id,
                        "Dedicated Shape items currently support 2D native vector layers",
                    )?;
                }
                if path_source.is_some() {
                    require(
                        self.required_features
                            .iter()
                            .any(|f| f == "path-strokes.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "path sources require path-strokes.v1",
                    )?;
                }
                if let Some(style) = &l.path_style {
                    validate_path_style(style)?;
                    if let Some(stack)=&style.instance_geometry_modifiers {
                        let Some(geometry)=path_source.filter(|i|i.kind=="shape").and_then(|i|i.path_geometry.as_ref()) else{
                            return Err(error("INVALID_GEOMETRY",&l.id,"Instance geometry modifiers require a dedicated Shape source"));
                        };
                        require(self.required_features.iter().any(|f|f==crate::shape_contents::INSTANCE_FEATURE),
                            "MISSING_FEATURE",&l.id,"Instance Shape modifiers require shape-instance-modifiers.v1")?;
                        require(stack.iter().all(|m|m.tracks.is_empty())||self.required_features.iter().any(|f|f==crate::shape_contents::ANIMATION_FEATURE),
                            "MISSING_FEATURE",&l.id,"Geometry animation requires shape-contents-animation.v1")?;
                        crate::shape_contents::validate_instance_stack(geometry,stack)?;
                    }
                }
                require(
                    l.masks.len() <= 32,
                    "LIMIT_EXCEEDED",
                    &l.id,
                    "mask limit is 32",
                )?;
                let mut mask_ids = HashSet::new();
                for mask in &l.masks {
                    if mask.is_occlusion(){
                        require(!l.scene_3d&&l.kind=="solid","UNSUPPORTED_FEATURE",&l.id,"Occlusion masks are scoped to a 2D visual layer")?;
                        require(self.required_features.iter().any(|f|f==crate::mask_animation::FEATURE_OCCLUSION),
                            "MISSING_FEATURE",&l.id,"Occlusion masks require occlusion-masks.v1")?;
                    }
                    require(mask.feather_y.is_none() || self.required_features.iter().any(|f|f==crate::mask_animation::FEATURE_FEATHER_AXES), "MISSING_FEATURE", &l.id, "Independent feather axes require mask-feather-axes.v1")?;
                    validate_shape(&mask.shape)?;
                    require(
                        [
                            "add",
                            "subtract",
                            "intersect",
                            "difference",
                            "lighten",
                            "darken",
                        ]
                        .contains(&mask.ordinary_mode())
                            && mask.opacity.is_finite()
                            && (0.0..=1.0).contains(&mask.opacity)
                            && mask.feather.is_finite()
                            && (0.0..=500.0).contains(&mask.feather)
                            && mask.feather_y.is_none_or(|v|v.is_finite()&&(0.0..=500.0).contains(&v))
                            && mask.expansion.is_finite()
                            && (-500.0..=500.0).contains(&mask.expansion),
                        "INVALID_VALUE",
                        &l.id,
                        "mask mode or parameter is invalid",
                    )?;
                    require(
                        mask.id.as_ref().is_none_or(|id| {
                            !id.is_empty()
                                && id.len() <= 128
                                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                                && mask_ids.insert(id.as_str())
                        }),
                        "INVALID_ID",
                        &l.id,
                        "mask IDs must be unique within a layer and use 1..128 ASCII identifier characters",
                    )?;
                    require(
                        mask.name.is_none() || mask.id.is_some(),
                        "INVALID_VALUE",
                        &l.id,
                        "named masks require a stable ID",
                    )?;
                    require(
                        mask.name.as_ref().is_none_or(|name| {
                            name.len() <= 128 && !name.chars().any(char::is_control)
                        }),
                        "INVALID_VALUE",
                        &l.id,
                        "mask names must be at most 128 UTF-8 bytes and contain no control characters",
                    )?;
                    require(
                        (mask.id.is_none() && mask.name.is_none())
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == crate::mask_animation::FEATURE_IDENTITIES),
                        "MISSING_FEATURE",
                        &l.id,
                        "mask IDs and names require mask-identities.v1",
                    )?;
                }
                require(
                    (l.shape.is_none() && l.masks.is_empty())
                        || self.required_features.iter().any(|f| f == "shape-masks.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "shapes and masks require shape-masks.v1",
                )?;
                require(
                    !l.scene_3d
                        || (l.object_transform.is_some()
                            && self.required_features.iter().any(|f| f == "scene-3d.v1")),
                    "MISSING_FEATURE",
                    &l.id,
                    "3D scene layer requires object transform and scene-3d.v1",
                )?;
                require(
                    (l.kind == "camera") == l.camera.is_some(),
                    "INVALID_VALUE",
                    &l.id,
                    "camera layer requires camera settings",
                )?;
                crate::text3d::validate_layer(self, l)?;
                crate::scene_lights::validate(self, l)?;
                require(
                    c.layers.iter().filter(|l| l.light.is_some()).count() <= 8,
                    "LIMIT_EXCEEDED",
                    &c.id,
                    "At most eight lights per composition",
                )?;
                if let Some(camera) = &l.camera {
                    require(camera.depth_of_field.is_none_or(|v|v.method.is_default()||self.required_features.iter().any(|f|f==crate::scene_render_settings::HARDWARE_DOF_FEATURE)),
                        "MISSING_FEATURE",&l.id,"Hardware Depth Blur requires hardware-depth-dof.v1")?;
                    require(camera.depth_of_field.is_none_or(|v|v.valid()&&self.required_features.iter().any(|f|f==crate::scene_render_settings::CAMERA_DOF_FEATURE)),
                        "INVALID_VALUE",&l.id,"Camera depth of field requires camera-depth-of-field.v1 and bounded aperture/focus distance")?;
                    require(
                        l.scene_3d
                            && l.source.is_none()
                            && camera.zoom.is_finite()
                            && (1.0..=100000.).contains(&camera.zoom)
                            && camera
                                .projection_offset
                                .iter()
                                .all(|v| v.is_finite() && v.abs() <= 32768.)
                            && self
                                .required_features
                                .iter()
                                .any(|f| f == "camera-layers.v1"),
                        "INVALID_VALUE",
                        &l.id,
                        "camera requires 3D space, bounded zoom and camera-layers.v1",
                    )?;
                    require(
                        c.layers.iter().filter(|l| l.camera.is_some()).count()
                            <= if self
                                .required_features
                                .iter()
                                .any(|f| f == "multiple-cameras.v1")
                            {
                                32
                            } else {
                                1
                            },
                        "LIMIT_EXCEEDED",
                        &l.id,
                        "Multiple cameras require multiple-cameras.v1; maximum 32 per composition",
                    )?;
                }
                if let Some(object) = &l.object_transform {
                    require(
                        object
                            .anchor
                            .iter()
                            .all(|v| v.is_finite() && v.abs() <= 1e9),
                        "INVALID_TRANSFORM",
                        &l.id,
                        "invalid 3D anchor point",
                    )?;
                    require(
                        self.required_features
                            .iter()
                            .any(|f| f == "object-transform-3d.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "3D transforms require object-transform-3d.v1",
                    )?;
                    require(
                        self.required_features.iter().any(|f| f == "scene-3d.v1")
                            || l.source.as_ref().is_some_and(|id| {
                                self.assets.iter().any(|a| &a.id == id && a.kind == "mesh")
                            }),
                        "INVALID_VALUE",
                        &l.id,
                        "3D controls require a scene layer or mesh source",
                    )?;
                    require(
                        object
                            .position
                            .iter()
                            .chain(&object.rotation)
                            .all(|v| v.is_finite() && v.abs() <= 1e6)
                            && object
                                .scale
                                .iter()
                                .all(|v| v.is_finite() && *v >= 0.000001 && *v <= 1000.),
                        "INVALID_VALUE",
                        &l.id,
                        "invalid 3D transform",
                    )?;
                }
                let transformed = !l.transform.is_default()
                    || l.tracks
                        .iter()
                        .any(|t| ["anchor", "scale", "rotation"].contains(&t.property.as_str()));
                require(
                    !transformed
                        || self
                            .required_features
                            .iter()
                            .any(|f| f == "transform-2d.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "transform requires transform-2d.v1",
                )?;
                property_value("rotation", &serde_json::json!(l.transform.rotation))?;
                property_value("scale", &serde_json::json!(l.transform.scale))?;
                property_value("anchor", &serde_json::json!(l.transform.anchor))?;
                require(
                    l.effects.len()
                        <= 16 + l.effects.iter().filter(|e| e.kind == "roto_brush").count(),
                    "LIMIT_EXCEEDED",
                    &l.id,
                    "at most 16 effects plus one Roto Brush per layer",
                )?;
                require(
                    l.effects.is_empty()
                        || self
                            .required_features
                            .iter()
                            .any(|f| f == "color-effects.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "effects require color-effects.v1",
                )?;
                require(
                    l.effects.iter().filter(|e| e.kind == "roto_brush").count() <= 1,
                    "INVALID_VALUE",
                    &l.id,
                    "one Roto Brush effect per layer",
                )?;
                require(
                    !l.effects.iter().any(|e| e.kind == "roto_brush")
                        || self.required_features.iter().any(|f| f == "roto-effect.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "Roto Brush effects require roto-effect.v1",
                )?;
                let has_effect_identity = l.effects.iter().any(|effect| effect.id.is_some());
                require(
                    !has_effect_identity
                        || self
                            .required_features
                            .iter()
                            .any(|feature| feature == "effect-identities.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "effect IDs require effect-identities.v1",
                )?;
                let mut effect_ids = HashSet::new();
                for effect in &l.effects {
                    for track in effect.animation.values() {
                        validate_key_side_modes(track, &self.required_features)?;
                        require(!crate::spatial_path::has_spatial(track),"INVALID_TANGENT",&track.property,"Spatial handles are not effect parameter tangents")?;
                    }
                    crate::rain_glass::validate_inputs(&c.layers,&l.id,effect)?;
                    require(
                        effect.expressions.is_empty()
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == "effect-expressions.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "Effect formulas require effect-expressions.v1",
                    )?;
                    if effect.particle_over_life.is_some() {
                        require(
                            self.required_features
                                .iter()
                                .any(|feature| feature == "particle-over-life.v1"),
                            "MISSING_FEATURE",
                            &l.id,
                            "particle over-life curves require particle-over-life.v1",
                        )?;
                        require(
                            crate::effects::validate_particle_over_life(effect).is_ok(),
                            "INVALID_VALUE",
                            &l.id,
                            "particle over-life curves require a particle system and bounded curves",
                        )?;
                    }
                    if effect.particle_appearance.is_some() {
                        require(
                            self.required_features
                                .iter()
                                .any(|feature| feature == "particle-appearance.v1"),
                            "MISSING_FEATURE",
                            &l.id,
                            "particle appearance variation requires particle-appearance.v1",
                        )?;
                        require(
                            crate::effects::validate_particle_appearance(effect).is_ok(),
                            "INVALID_VALUE",
                            &l.id,
                            "particle appearance requires a particle system and finite bounded ranges",
                        )?;
                    }
                    if let Some(effect_id) = &effect.id {
                        id(&mut effect_ids, effect_id, "effect.id")?;
                    }
                    let curve_shape = effect.kind == "particles"
                        && crate::effects::parameter(effect, "emitter_shape") == 2.0;
                    let image_shape = effect.kind == "particles"
                        && crate::effects::parameter(effect, "emitter_shape") == 3.0;
                    require(
                        effect.curve_emitter.is_none() || curve_shape,
                        "INVALID_VALUE",
                        &l.id,
                        "Curve emitter settings require the Curve emitter shape",
                    )?;
                    require(
                        !curve_shape || effect.curve_emitter.is_some(),
                        "INVALID_VALUE",
                        &l.id,
                        "Curve emitter shape requires a source binding",
                    )?;
                    require(
                        effect.emitter_source.is_none() || image_shape,
                        "INVALID_VALUE",
                        &l.id,
                        "Image emitter settings require the Image emitter shape",
                    )?;
                    require(
                        !image_shape || effect.emitter_source.is_some(),
                        "INVALID_VALUE",
                        &l.id,
                        "Image emitter shape requires a source binding",
                    )?;
                    require(
                        effect.curve_emitter.is_none() || effect.emitter_source.is_none(),
                        "INVALID_VALUE",
                        &l.id,
                        "A particle effect can have only one emitter source",
                    )?;
                    if let Some(curve) = &effect.curve_emitter {
                        require(
                            self.required_features
                                .iter()
                                .any(|feature| feature == "particle-curve-emitter.v1"),
                            "MISSING_FEATURE",
                            &l.id,
                            "Curve emitters require particle-curve-emitter.v1",
                        )?;
                        require(
                            effect.enabled
                                && crate::effects::particle_system_enabled(effect)
                                && !effect.animation.contains_key("emitter_shape")
                                && !curve.source_layer_id.is_empty()
                                && curve.source_layer_id != l.id
                                && curve.start_percent.is_finite()
                                && curve.end_percent.is_finite()
                                && (0.0..100.0).contains(&curve.start_percent)
                                && (0.0..=100.0).contains(&curve.end_percent)
                                && curve.start_percent < curve.end_percent
                                && curve.tangent_speed.is_finite()
                                && curve.tangent_speed.abs() <= 10_000.0,
                            "INVALID_VALUE",
                            &l.id,
                            "Curve emitter settings are invalid",
                        )?;
                        let source_layer = c
                            .layers
                            .iter()
                            .find(|candidate| candidate.id == curve.source_layer_id);
                        require(
                            source_layer.is_some_and(|source| {
                                source.source.as_ref().is_some_and(|source_id| {
                                    self.assets.iter().any(|asset| {
                                        asset.id == *source_id && asset.path_geometry.is_some()
                                    })
                                })
                            }),
                            "INVALID_REFERENCE",
                            &curve.source_layer_id,
                            "Curve emitter must reference a same-composition path layer",
                        )?;
                    }
                    if let Some(emitter) = &effect.emitter_source {
                        require(
                            self.required_features
                                .iter()
                                .any(|feature| feature == "particle-image-emitter.v1"),
                            "MISSING_FEATURE",
                            &l.id,
                            "Image emitters require particle-image-emitter.v1",
                        )?;
                        require(
                            effect.enabled
                                && crate::effects::particle_system_enabled(effect)
                                && !effect.animation.contains_key("emitter_shape")
                                && !emitter.source_layer_id.is_empty()
                                && emitter.source_layer_id != l.id,
                            "INVALID_VALUE",
                            &l.id,
                            "Image emitter settings are invalid",
                        )?;
                        if let ParticleEmitterSampling::OnePerEligiblePixel { alpha_threshold } =
                            emitter.sampling
                        {
                            require(
                                self.required_features
                                    .iter()
                                    .any(|feature| feature == "particle-pixel-emitter.v1"),
                                "MISSING_FEATURE",
                                &l.id,
                                "Per-pixel emitters require particle-pixel-emitter.v1",
                            )?;
                            require(
                                alpha_threshold.is_finite()
                                    && (0.0..=1.0).contains(&alpha_threshold)
                                    && emitter.precomp_frame.is_none()
                                    && crate::effects::parameter(effect, "emission_mode") == 1.0,
                                "INVALID_VALUE",
                                &l.id,
                                "One-per-pixel emission requires an image source, burst mode, and an alpha threshold in [0, 1)",
                            )?;
                        }
                        let source_layer = c
                            .layers
                            .iter()
                            .find(|candidate| candidate.id == emitter.source_layer_id);
                        let source_id = source_layer.and_then(|source| source.source.as_deref());
                        let image_source = source_id
                            .and_then(|source_id| {
                                self.assets.iter().find(|asset| asset.id == source_id)
                            })
                            .is_some_and(|asset| asset.kind == "image" && asset.path.is_some());
                        let precomp_source = source_id.is_some_and(|source_id| {
                            self.compositions
                                .iter()
                                .any(|composition| composition.id == source_id)
                        });
                        match (&emitter.precomp_frame, image_source, precomp_source) {
                            (None, true, false) => {}
                            (Some(policy), false, true) => {
                                require(
                                    self.required_features
                                        .iter()
                                        .any(|feature| feature == "particle-precomp-emitter.v1"),
                                    "MISSING_FEATURE",
                                    &emitter.source_layer_id,
                                    "Precomposition emitters require particle-precomp-emitter.v1",
                                )?;
                                let source_id = source_id.unwrap();
                                let source = self
                                    .compositions
                                    .iter()
                                    .find(|composition| composition.id == source_id)
                                    .unwrap();
                                if let ParticleEmitterFramePolicy::Fixed { frame } = policy {
                                    let duration_frames = Time::wide(
                                        source.duration.num as i128 * source.fps.num as i128,
                                        source.duration.den as i128 * source.fps.den as i128,
                                    )
                                    .map_err(|_| {
                                        error(
                                            "INVALID_VALUE",
                                            &emitter.source_layer_id,
                                            "precomposition emitter frame range is invalid",
                                        )
                                    })?;
                                    let frame_count = duration_frames
                                        .num
                                        .checked_add(duration_frames.den - 1)
                                        .map(|value| value.div_euclid(duration_frames.den))
                                        .unwrap_or(0);
                                    require(
                                        *frame >= 0 && *frame < frame_count,
                                        "INVALID_VALUE",
                                        &emitter.source_layer_id,
                                        "fixed precomposition emitter frame is outside the source range",
                                    )?;
                                }
                            }
                            _ => {
                                require(
                                    false,
                                    "INVALID_REFERENCE",
                                    &emitter.source_layer_id,
                                    "Emitter source must be an image layer without a frame policy or a precomposition layer with a frame policy",
                                )?;
                            }
                        }
                    }
                    if let Some(source) = &effect.sprite_source {
                        require(
                            self.required_features
                                .iter()
                                .any(|feature| feature == "particle-sprites.v1"),
                            "MISSING_FEATURE",
                            &l.id,
                            "particle sprite sources require particle-sprites.v1",
                        )?;
                        require(
                            effect.kind == "particles"
                                && crate::effects::particle_system_enabled(effect),
                            "INVALID_REFERENCE",
                            &l.id,
                            "particle sprite source requires an enabled particle system",
                        )?;
                        match source {
                            ParticleSpriteSource::Image { asset_id } => require(
                                self.assets
                                    .iter()
                                    .any(|asset| asset.id == *asset_id && asset.kind == "image"),
                                "INVALID_REFERENCE",
                                &l.id,
                                "particle sprite must reference an image asset",
                            )?,
                            ParticleSpriteSource::Precomp {
                                composition_id,
                                frame_mode,
                                start_frame,
                                end_frame_exclusive,
                            } => {
                                let source = self
                                    .compositions
                                    .iter()
                                    .find(|composition| composition.id == *composition_id)
                                    .ok_or_else(|| {
                                        error(
                                            "INVALID_REFERENCE",
                                            &l.id,
                                            "particle sprite precomposition is missing",
                                        )
                                    })?;
                                let total_frames = Time::wide(
                                    source.duration.num as i128 * source.fps.num as i128,
                                    source.duration.den as i128 * source.fps.den as i128,
                                )
                                .map_err(|_| {
                                    error(
                                        "INVALID_VALUE",
                                        &l.id,
                                        "precomposition frame range is invalid",
                                    )
                                })?;
                                let available_frames = total_frames
                                    .num
                                    .checked_add(total_frames.den - 1)
                                    .map(|value| value.div_euclid(total_frames.den))
                                    .unwrap_or(0);
                                let end = end_frame_exclusive.unwrap_or(available_frames);
                                let start = start_frame.unwrap_or(0);
                                require(
                                    start >= 0
                                        && end > start
                                        && end <= available_frames
                                        && match frame_mode {
                                            ParticlePrecompFrameMode::Fixed { frame } => {
                                                *frame >= start && *frame < end
                                            }
                                            _ => true,
                                        },
                                    "INVALID_VALUE",
                                    &l.id,
                                    "particle sprite precomposition range must contain 1–64 valid frames",
                                )?;
                            }
                        }
                    }
                    require(
                        effect.kind != "roto_brush" || !effect.enabled || !l.scene_3d,
                        "INVALID_VALUE",
                        &l.id,
                        "Disable Roto Brush before converting this layer to 3D",
                    )?;
                    require(
                        !crate::effects::extended(effect)
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == "image-effects.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "image effects require image-effects.v1",
                    )?;
                    require(!crate::volume::uses_new_controls(effect)||self.required_features.iter().any(|f|f==crate::volume_graph::FEATURE),"MISSING_FEATURE",&l.id,"Procedural fog or native volume depth requires workflow-volume-field.v1")?;
                    require(!crate::effects::grid_uses_new_controls(effect)||self.required_features.iter().any(|f|f==crate::effects::GRID_MATERIAL_FEATURE),"MISSING_FEATURE",&l.id,"Extended Grid controls require grid-material-mask.v1")?;
                    require(
                        crate::effects::valid(effect),
                        "INVALID_VALUE",
                        &l.id,
                        "invalid effect type or amount",
                    )?;
                }
                if crate::text_animation::dynamic(l)&&!l.masks.is_empty(){
                    require(self.required_features.iter().any(|f|f==crate::text_animation::MASK_FEATURE),"MISSING_FEATURE",&l.id,"Animated text masks require animated-text-masks.v1")?;
                }
                if l.expressions.contains_key(crate::text_animation::PROPERTY) {
                    require(crate::text_animation::eligible(self,l), "UNSUPPORTED_FEATURE", &l.id,
                        "Source Text expressions require native editable 2D text")?;
                    require(self.required_features.iter().any(|f|f==crate::text_animation::EXPRESSION_FEATURE),
                        "MISSING_FEATURE",&l.id,"Source Text expressions require source-text-expressions.v1")?;
                }
                let mut properties = HashSet::new();
                for t in &l.tracks {
                    require(
                        crate::channels::axis(&t.property).is_none()
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == "separate-dimensions.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "separated dimensions require separate-dimensions.v1",
                    )?;
                    require(
                        object_property(&t.property).is_none()
                            || self.required_features.iter().any(|f| f == "animated-3d.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "3D tracks require animated-3d.v1",
                    )?;
                    validate_key_side_modes(t, &self.required_features)?;
                    crate::spatial_path::validate(t,&self.required_features)?;
                    if crate::spatial_path::has_spatial(t) {
                        require(!l.scene_3d&&l.object_transform.is_none()&&l.camera.is_none()&&l.light.is_none()&&
                            !l.tracks.iter().any(|tr|matches!(tr.property.as_str(),"positionX"|"positionY")),
                            "INVALID_TRACK",&l.id,"Spatial Position paths require combined 2D Position dimensions")?;
                    }
                    let mask_track = crate::mask_animation::address(&t.property).is_some();
                    let text_track=t.property==crate::text_animation::PROPERTY;
                    let time_track=t.property==crate::footage_time::PROPERTY;
                    if time_track{crate::footage_time::validate_track(self,l,t)?;}
                    if text_track {
                        require(crate::text_animation::eligible(self,l),"UNSUPPORTED_FEATURE",&l.id,
                            "Source Text keys require native editable 2D text")?;
                        require(self.required_features.iter().any(|f|f==crate::text_animation::FEATURE),
                            "MISSING_FEATURE",&l.id,"Source Text keys require source-text-keys.v1")?;
                        require(t.interpolation=="hold" && t.keys.iter().all(|k|k.tangents.is_none()),
                            "INVALID_TRACK",&l.id,"Source Text is a discrete Hold track; strings cannot have temporal tangents")?;
                    }

                    if matches!(crate::mask_animation::address(&t.property),Some((_, "featherY"))) {
                        require(self.required_features.iter().any(|f|f==crate::mask_animation::FEATURE_FEATHER_AXES), "MISSING_FEATURE", &l.id, "Animated Y feather requires mask-feather-axes.v1")?;
                    }
                    require(
                        (PROPERTIES.contains(&t.property.as_str())
                            || (crate::scene_lights::property(&t.property).is_some()
                                && l.light.is_some())
                            || (crate::scene_render_settings::camera_dof_bounds(&t.property).is_some()
                                && l.camera.as_ref().is_some_and(|c|c.depth_of_field.is_some()))
                            || crate::channels::axis(&t.property).is_some()
                            || (object_property(&t.property).is_some()
                                && l.object_transform.is_some())
                            || (path_track_bounds(&t.property).is_some()
                                && l.path_style.is_some())
                            || mask_track || text_track || time_track)
                            && ["linear", "smooth", "hold", "weighted"]
                                .contains(&t.interpolation.as_str()),
                        "UNSUPPORTED_FEATURE",
                        &l.id,
                        "only linear, smooth, hold or weighted transform/opacity tracks",
                    )?;
                    require(
                        !mask_track
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == crate::mask_animation::FEATURE_ANIMATED),
                        "MISSING_FEATURE",
                        &l.id,
                        "mask animation requires animated-masks.v1",
                    )?;
                    if mask_track {
                        crate::mask_animation::validate_track(l, t)?;
                    }
                    require(
                        t.interpolation == "linear"
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == "eased-tracks.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "nonlinear tracks require eased-tracks.v1",
                    )?;
                    require(
                        properties.insert(&t.property) && !t.keys.is_empty(),
                        "INVALID_TRACK",
                        &l.id,
                        "one nonempty track per property",
                    )?;
                    key_count += t.keys.len();
                    require(
                        key_count <= MAX_KEYS,
                        "LIMIT_EXCEEDED",
                        "keys",
                        "total keys exceed 16384",
                    )?;
                    require(
                        (t.interpolation != "weighted"
                            && t.keys.iter().all(|k| k.tangents.is_none()))
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == "weighted-tangents.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "weighted tangents require weighted-tangents.v1",
                    )?;
                    validate_value_tangents(t, &self.required_features)?;
                    let mut previous: Option<Time> = None;
                    for k in &t.keys {
                        let time = k.time.validated()?;
                        require(
                            if l.timing.is_some() {
                                time.seconds().abs() <= 86400.
                            } else {
                                time.num >= 0 && !time.compare(c.duration).is_gt()
                            },
                            "INVALID_TIME",
                            &l.id,
                            "key must be in [0,duration]",
                        )?;
                        if let Some(p) = previous {
                            require(
                                time.compare(p).is_gt(),
                                "INVALID_TRACK",
                                &l.id,
                                "key times must strictly increase",
                            )?;
                        }
                        previous = Some(time);
                        require(t.property != "edgeFeather", "UNSUPPORTED_PROPERTY",
                            &t.property, "shape edge feather is a static layer property")?;
                        property_value(&t.property, &k.value)?;
                    }
                }
            }
        }
        crate::footage_time::validate_frame_mix(self)?;
        crate::particle_bake::validate_document(self)?;
        self.validate_composition_graph()?;
        let bytes = serde_json::to_vec(self)
            .map_err(|e| error("INVALID_DOCUMENT", "document", &e.to_string()))?;
        require(
            bytes.len() <= MAX_JSON_BYTES,
            "LIMIT_EXCEEDED",
            "document",
            "serialized document exceeds 16 MiB",
        )
    }
    pub fn serialize(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)
            .map_err(|e| error("INVALID_DOCUMENT", "document", &e.to_string()))?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod value_graph_scalar_tests {
    use super::*;
    fn fixture()->Document {
        let mut d=crate::editor::blank();
        let c=d.composition_mut(); c.width=256; c.height=128;
        let l=&mut c.layers[0];l.size=[12.,12.];l.position=[10.,20.];
        l.opacity=1.;l.color_linear=[1.,0.,0.,1.];
        l.tracks=vec![Track{property:"position".into(),interpolation:"weighted".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:serde_json::json!([10.,20.]),tangents:None},
            Key{time:Time::new(1,1).unwrap(),value:serde_json::json!([50.,40.]),tangents:None},
        ]}];
        crate::editor::feature(&mut d,"weighted-tangents.v1");
        crate::editor::feature(&mut d,"eased-tracks.v1");
        d.validate().unwrap();d
    }
    fn split_fixture()->Document{
        let mut d=fixture();crate::channels::split(&mut d.composition_mut().layers[0],"position").unwrap();
        crate::editor::feature(&mut d,"separate-dimensions.v1");
        crate::editor::feature(&mut d,"transform-2d.v1");
        d.validate().unwrap();d
    }
    #[test]
    fn value_graph_split_preserves_legacy_and_signed_curve_is_independent(){
        let base=fixture();let mut d=split_fixture();
        let samples=|d:&Document| (0..=20).map(|n|crate::evaluate::layer_values(&d.composition().layers[0],Time::new(n,20).unwrap()).unwrap()).collect::<Vec<_>>();
        assert_eq!(samples(&base),samples(&d));
        let prior=samples(&d);
        // At u=.5, controls 2 and 1 (normalized progress) yield 1.25.
        let x=d.composition_mut().layers[0].tracks.iter_mut().find(|t|t.property=="positionX").unwrap();
        x.keys[0].tangents=Some(TemporalTangents{outgoing:[1./3.,2.],..Default::default()});
        assert!(d.validate().is_err(),"requires explicit feature");
        crate::editor::feature(&mut d,VALUE_OVERSHOOT_FEATURE);
        d.validate().unwrap();
        let next=samples(&d);
        assert!((next[10].0[0]-60.).abs()<1e-10);
        assert!(prior.iter().zip(&next).all(|(a,b)|a.0[1]==b.0[1]));
        assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
        let mut bad=d.clone();
        let x=bad.composition_mut().layers[0].tracks.iter_mut().find(|t|t.property=="positionX").unwrap();
        x.property="opacity".into();x.keys[0].value=serde_json::json!(0.1);x.keys[1].value=serde_json::json!(0.9);
        assert!(bad.validate().is_err(),"opacity cannot overshoot");
        let mut bad=d.clone();
        let x=bad.composition_mut().layers[0].tracks.iter_mut().find(|t|t.property=="positionX").unwrap();
        x.keys[1].value=serde_json::json!(9e8);
        assert!(bad.validate().is_err(),"out-of-range control hull refused");
    }
    #[test]
    #[ignore="native GPU Value Graph overshoot fixture"]
    fn native_value_graph_overshoot_moves_visible_geometry_with_exact_split_parity(){
        let base=fixture();let mut d=split_fixture();
        let t=Time::new(1,2).unwrap();
        let gpu=|d:&Document|crate::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
        assert_eq!(gpu(&base).pixels,gpu(&d).pixels);
        let x=d.composition_mut().layers[0].tracks.iter_mut().find(|t|t.property=="positionX").unwrap();
        x.keys[0].tangents=Some(TemporalTangents{outgoing:[1./3.,2.],..Default::default()});
        crate::editor::feature(&mut d,VALUE_OVERSHOOT_FEATURE);
        d.validate().unwrap();
        let centroid=|im:&crate::render::Image|{
            let points:Vec<_>=im.pixels.iter().enumerate().filter(|(_,p)|p[3]>0.5&&p[0]>0.5&&p[1]<0.1).map(|(i,_)|((i as u32%im.width) as f64,(i as u32/im.width) as f64)).collect();
            assert!(!points.is_empty());
            let n=points.len() as f64;
            (points.iter().map(|p|p.0).sum::<f64>()/n,points.iter().map(|p|p.1).sum::<f64>()/n)
        };
        let before=centroid(&gpu(&base));let after=centroid(&gpu(&d));
        assert!((after.0-before.0-30.).abs()<=1.);assert_eq!(after.1,before.1);
        assert_eq!(gpu(&d).pixels,gpu(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels);
    }
}
