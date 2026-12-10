//! Preparation-only primitives for a bounded, render-job-local GPU frame CSE.
//!
//! This module is intentionally not wired into rendering yet. Callers must
//! finish validating every effect in the complete chain and resolve all
//! animated values before constructing a key or consulting the cache.

use std::{collections::VecDeque, sync::Arc};

pub(crate) const JOB_FRAME_CSE_ENTRY_LIMIT: usize = 8;
pub(crate) const JOB_FRAME_CSE_BYTE_LIMIT: u64 = 128 * 1024 * 1024;

const PURE_LEVELS_ID: &str = "studio.aetherflow.levels";
const PURE_HUE_SATURATION_ID: &str = "studio.aetherflow.hue-saturation";
const PURE_CHROMA_KEY_ID: &str = "com.aetherflow.builtin.chroma-key";
const MAX_PARAMETERS: usize = 256;

fn shipped_pure_shader(package_id: &str) -> Option<&'static str> {
    match package_id {
        PURE_LEVELS_ID => Some(include_str!(
            "../examples/plugins/external-levels/levels.wgsl"
        )),
        PURE_HUE_SATURATION_ID => Some(include_str!(
            "../examples/plugins/external-hue-saturation/hue_saturation.wgsl"
        )),
        PURE_CHROMA_KEY_ID => Some(include_str!(
            "../examples/plugins/external-builtin-chroma-key/chroma_key.wgsl"
        )),
        // Particle, matte, roto, noise, third-party, and every other package
        // stay outside this first conservative CSE set.
        _ => None,
    }
}

/// Exact package admission for the first pure-chain CSE scope. Runtime shader
/// admission still happens in `gpu_effects`; this is an additional cache
/// eligibility check, never a substitute for package validation.
pub(crate) fn is_exact_shipped_pure_compute(
    plugin: &crate::plugin_api::RegisteredPlugin,
    shader_text: &str,
) -> bool {
    let id = plugin.manifest.id.as_str();
    let Some(expected_shader) = shipped_pure_shader(id) else {
        return false;
    };
    let Some(expected_manifest) = crate::plugin_api::shipped_gpu_effect_manifest(id) else {
        return false;
    };
    let Some(descriptor) = plugin.manifest.gpu.as_ref() else {
        return false;
    };
    plugin.manifest == *expected_manifest
        && shader_text == expected_shader
        && plugin.manifest.implementation.kind == crate::plugin_api::GPU_EFFECT_KIND
        && plugin.manifest.side_effects.is_empty()
        && descriptor.abi == crate::plugin_api::GPU_EFFECT_ABI
        && descriptor.workgroup_size == Some([8, 8, 1])
        && !descriptor.pass_entry_points().is_empty()
        && descriptor.pass_entry_points().len() <= 8
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ExactTime {
    pub numerator: i64,
    pub denominator: i64,
}

impl From<crate::document::Time> for ExactTime {
    fn from(value: crate::document::Time) -> Self {
        Self {
            numerator: value.num,
            denominator: value.den,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum FrameRoleKey {
    Color,
    Normal,
    Roughness,
    Metallic,
    Height,
    Occlusion,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[expect(
    dead_code,
    reason = "reserved cache identity semantics for upcoming encoded and non-color inputs"
)]
pub(crate) enum FrameValueSemantics {
    PremultipliedLinearColor,
    EncodedRgb8Analysis,
    NumericData,
    Other,
}

/// Identity and metadata of one resident input texture. The corresponding
/// cache entry separately holds an `Arc` lease to the frame, so the pointer
/// identity cannot be recycled while the key remains resident.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct InputTextureKey {
    pub gpu_context_identity: usize,
    pub texture_identity: usize,
    pub time: ExactTime,
    pub width: u32,
    pub height: u32,
    pub role: FrameRoleKey,
    pub depth: u8,
    pub hdr: bool,
    pub semantics: FrameValueSemantics,
    /// Caller-owned monotonically changing source generation, when one exists.
    /// It is distinct from PTS and prevents a reused project item/path from
    /// aliasing after a source replacement.
    pub source_generation: u64,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct TargetDomainKey {
    pub authored_extent: [u32; 2],
    pub output_extent: [u32; 2],
    pub divisor: u32,
    /// Exact caller-supplied transform/crop/ROI words in a documented order.
    /// Empty is valid only for a full-frame effect chain whose input texture
    /// already embodies its spatial domain.
    pub domain_words: Vec<u64>,
}

/// Resolved execution identity for one effect. `uniform_words_by_stage` must
/// be the exact little-endian u32 words serialized to each stage's GPU uniform
/// buffer, including size, HDR, count, sampled f32 time, stage index and all
/// 256 canonical f32 value slots. Raw effect JSON is deliberately absent.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ResolvedEffectKey {
    effect_kind: String,
    package_id: String,
    manifest_bytes: Arc<[u8]>,
    shader_source: Arc<str>,
    /// Original descriptor indices actually dispatched, after the exact shipped
    /// keyer identity-stage planner has run. These are not renumbered.
    selected_stage_indices: Vec<u32>,
    pass_entry_points: Vec<String>,
    uniform_words_by_stage: Vec<std::sync::Arc<[u32]>>,
}

impl ResolvedEffectKey {
    /// Construct after schema validation, shader admission, and construction
    /// of actual dispatch uniform bytes. Unsupported or modified packages
    /// simply opt out of memoization.
    pub(crate) fn for_exact_shipped_package(
        effect_kind: &str,
        plugin: &crate::plugin_api::RegisteredPlugin,
        shader_text: &str,
        selected_stage_indices: Vec<u32>,
        uniform_words_by_stage: &[std::sync::Arc<[u32]>],
    ) -> Option<Self> {
        let kind_matches_package = effect_kind == plugin.manifest.id
            || crate::plugin_api::external_replacement_for_legacy_effect(effect_kind)
                == Some(plugin.manifest.id.as_str());
        if !kind_matches_package || !is_exact_shipped_pure_compute(plugin, shader_text) {
            return None;
        }
        let descriptor = plugin.manifest.gpu.as_ref()?;
        let declared_passes = descriptor.pass_entry_points();
        if selected_stage_indices.is_empty()
            || selected_stage_indices
                .windows(2)
                .any(|pair| pair[0] >= pair[1])
            || selected_stage_indices
                .iter()
                .any(|&index| index as usize >= declared_passes.len())
        {
            return None;
        }
        let pass_entry_points = selected_stage_indices
            .iter()
            .map(|&index| declared_passes[index as usize].to_owned())
            .collect::<Vec<_>>();
        const EFFECT_UNIFORM_WORDS: usize = (32 + MAX_PARAMETERS * 4) / 4;
        if uniform_words_by_stage.len() != pass_entry_points.len()
            || uniform_words_by_stage
                .iter()
                .any(|words| words.len() != EFFECT_UNIFORM_WORDS)
        {
            return None;
        }
        let manifest_bytes = serde_json::to_vec(&plugin.manifest).ok()?;
        Some(Self {
            effect_kind: effect_kind.to_owned(),
            package_id: plugin.manifest.id.clone(),
            manifest_bytes: Arc::from(manifest_bytes),
            shader_source: Arc::from(shader_text),
            selected_stage_indices,
            pass_entry_points,
            uniform_words_by_stage: uniform_words_by_stage.to_vec(),
        })
    }

    #[cfg(test)]
    pub(crate) fn uniform_words_for_selected_stage(&self, position: usize) -> Option<&[u32]> {
        self.uniform_words_by_stage.get(position).map(AsRef::as_ref)
    }

    fn estimated_heap_bytes(&self) -> u64 {
        let fixed = std::mem::size_of::<Self>() as u64;
        let strings = self.effect_kind.capacity() as u64
            + self.package_id.capacity() as u64
            + self.manifest_bytes.len() as u64
            + self.shader_source.len() as u64
            + 2 * std::mem::size_of::<usize>() as u64;
        let passes = (self.selected_stage_indices.capacity() * std::mem::size_of::<u32>()) as u64
            + (self.pass_entry_points.capacity() * std::mem::size_of::<String>()) as u64
            + self
                .pass_entry_points
                .iter()
                .map(|pass| pass.capacity() as u64)
                .sum::<u64>();
        let uniforms = (self.uniform_words_by_stage.capacity()
            * std::mem::size_of::<std::sync::Arc<[u32]>>()) as u64
            + self
                .uniform_words_by_stage
                .iter()
                .map(|stage| {
                    (stage.len() * std::mem::size_of::<u32>()) as u64
                        + 2 * std::mem::size_of::<usize>() as u64
                })
                .sum::<u64>();
        fixed
            .saturating_add(strings)
            .saturating_add(passes)
            .saturating_add(uniforms)
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct FrameCseKey {
    inputs: Vec<InputTextureKey>,
    evaluation_time: ExactTime,
    target: TargetDomainKey,
    nesting_depth: u8,
    output_role: FrameRoleKey,
    output_depth: u8,
    output_hdr: bool,
    output_semantics: FrameValueSemantics,
    effects: std::sync::Arc<[ResolvedEffectKey]>,
}

/// Production metadata for a key; effect identity comes exclusively from an
/// opaque `ValidatedEffectChain` resolver token.
pub(crate) struct FrameCseMetadata {
    pub target: TargetDomainKey,
    pub nesting_depth: u8,
}

#[cfg(test)]
type FrameCseRequest = FrameCseMetadataWithEffects;

#[cfg(test)]
pub(crate) struct FrameCseMetadataWithEffects {
    pub inputs: Vec<InputTextureKey>,
    pub evaluation_time: ExactTime,
    pub target: TargetDomainKey,
    pub nesting_depth: u8,
    pub output_role: FrameRoleKey,
    pub output_depth: u8,
    pub output_hdr: bool,
    pub output_semantics: FrameValueSemantics,
    pub effects: Vec<ResolvedEffectKey>,
}

impl FrameCseKey {
    /// Build a production key only from the opaque token that `gpu_effects`
    /// creates after validating and preparing the complete chain. Arbitrary
    /// raw effect requests cannot be passed through this API.
    pub(crate) fn from_validated_chain(
        chain: &crate::gpu_effects::ValidatedEffectChain,
        request: FrameCseMetadata,
        frame: &crate::gpu_frame::GpuFrame,
    ) -> Option<Self> {
        let effects = std::sync::Arc::clone(chain.cache_effects()?);
        if effects.is_empty() {
            return None;
        }
        // The resolver currently admits only color frames. Keep that fact
        // explicit here and derive the key's role from the actual validated
        // input, rather than assuming a generic GPU frame is linear color.
        let role = match frame.role() {
            crate::render::ImageRole::Color => FrameRoleKey::Color,
            crate::render::ImageRole::Normal => FrameRoleKey::Normal,
            crate::render::ImageRole::Roughness => FrameRoleKey::Roughness,
            crate::render::ImageRole::Metallic => FrameRoleKey::Metallic,
            crate::render::ImageRole::Height => FrameRoleKey::Height,
            crate::render::ImageRole::Occlusion => FrameRoleKey::Occlusion,
        };
        if role != FrameRoleKey::Color {
            return None;
        }
        let (context_identity, texture_identity, time, width, height, depth, hdr) =
            chain.input_cse_fields();
        if width == 0
            || height == 0
            || context_identity != std::sync::Arc::as_ptr(&frame.context()) as usize
            || texture_identity != std::sync::Arc::as_ptr(&frame.texture_arc()) as usize
            || time != frame.time()
            || width != frame.width()
            || height != frame.height()
            || depth != frame.depth()
            || hdr != frame.hdr()
        {
            return None;
        }
        let semantics = FrameValueSemantics::PremultipliedLinearColor;
        Some(Self {
            inputs: vec![InputTextureKey {
                gpu_context_identity: context_identity,
                texture_identity,
                time: ExactTime::from(time),
                width,
                height,
                role,
                depth,
                hdr,
                semantics,
                source_generation: 0,
            }],
            evaluation_time: ExactTime::from(time),
            target: request.target,
            nesting_depth: request.nesting_depth,
            output_role: role,
            output_depth: depth,
            output_hdr: hdr,
            output_semantics: semantics,
            effects,
        })
    }

    /// Test-only raw builder for LRU/key mechanics. Production lookup takes
    /// only `ValidatedEffectChain` above.
    #[cfg(test)]
    pub(crate) fn after_full_validation(request: FrameCseRequest) -> Option<Self> {
        if request.inputs.is_empty() || request.effects.is_empty() {
            return None;
        }
        Some(Self {
            inputs: request.inputs,
            evaluation_time: request.evaluation_time,
            target: request.target,
            nesting_depth: request.nesting_depth,
            output_role: request.output_role,
            output_depth: request.output_depth,
            output_hdr: request.output_hdr,
            output_semantics: request.output_semantics,
            effects: std::sync::Arc::from(request.effects),
        })
    }

    fn estimated_heap_bytes(&self) -> u64 {
        let fixed = std::mem::size_of::<Self>() as u64;
        let inputs = (self.inputs.capacity() * std::mem::size_of::<InputTextureKey>()) as u64;
        let domain = (self.target.domain_words.capacity() * std::mem::size_of::<u64>()) as u64;
        let effects = (self.effects.len() * std::mem::size_of::<ResolvedEffectKey>()) as u64
            + 2 * std::mem::size_of::<usize>() as u64
            + self.effects.iter().fold(0u64, |total, effect| {
                total.saturating_add(effect.estimated_heap_bytes())
            });
        fixed
            .saturating_add(inputs)
            .saturating_add(domain)
            .saturating_add(effects)
    }
}

/// A strong input-frame lease retained with a cache entry. `resident_bytes`
/// comes from the already-accounted frame allocation, not an estimate based on
/// dimensions in this cache module.
pub(crate) struct FrameCseInputLease<F> {
    pub frame: Arc<F>,
    pub texture_identity: usize,
    pub resident_bytes: u64,
}

struct Entry<F> {
    key: FrameCseKey,
    _input_leases: Vec<FrameCseInputLease<F>>,
    output: Arc<F>,
    output_texture_identity: usize,
    output_resident_bytes: u64,
    retained_overhead_bytes: u64,
}

/// Small LRU storage for one top-level render job. Insertion is optional: an
/// over-budget frame is rendered normally and simply not retained.
pub(crate) struct BoundedFrameCse<F> {
    entries: VecDeque<Entry<F>>,
    max_entries: usize,
    max_bytes: u64,
    retained_bytes: u64,
    #[cfg(test)]
    hits: usize,
}

impl<F> BoundedFrameCse<F> {
    pub(crate) fn new_job_cache() -> Self {
        Self::with_limits(JOB_FRAME_CSE_ENTRY_LIMIT, JOB_FRAME_CSE_BYTE_LIMIT)
    }

    fn with_limits(max_entries: usize, max_bytes: u64) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries,
            max_bytes,
            retained_bytes: 0,
            #[cfg(test)]
            hits: 0,
        }
    }

    pub(crate) fn get(&mut self, key: &FrameCseKey) -> Option<Arc<F>> {
        let index = self.entries.iter().position(|entry| &entry.key == key)?;
        let entry = self.entries.remove(index)?;
        let output = Arc::clone(&entry.output);
        self.entries.push_back(entry);
        #[cfg(test)]
        {
            self.hits = self.hits.saturating_add(1);
        }
        Some(output)
    }

    /// Visit the frames held by this job-local cache. Callers use this to
    /// account for shared GPU textures by identity instead of charging each
    /// Arc lease as a separate allocation.
    pub(crate) fn for_each_frame(&self, mut visit: impl FnMut(&F)) {
        for entry in &self.entries {
            for input in &entry._input_leases {
                visit(input.frame.as_ref());
            }
            visit(entry.output.as_ref());
        }
    }

    pub(crate) fn insert(
        &mut self,
        key: FrameCseKey,
        input_leases: Vec<FrameCseInputLease<F>>,
        output: Arc<F>,
        output_texture_identity: usize,
        output_resident_bytes: u64,
    ) -> bool {
        if self.max_entries == 0
            || input_leases.len() != key.inputs.len()
            || input_leases.is_empty()
        {
            return false;
        }
        let retained_overhead_bytes = key
            .estimated_heap_bytes()
            .checked_add(std::mem::size_of::<Entry<F>>() as u64)
            .and_then(|bytes| {
                let lease_capacity = u64::try_from(input_leases.capacity()).ok()?;
                let lease_bytes = lease_capacity
                    .checked_mul(std::mem::size_of::<FrameCseInputLease<F>>() as u64)?;
                bytes.checked_add(lease_bytes)
            });
        let Some(retained_overhead_bytes) = retained_overhead_bytes else {
            return false;
        };
        if retained_overhead_bytes > self.max_bytes {
            return false;
        }
        // Reject an entry that cannot fit by itself before changing the LRU.
        // An optional cache insertion must not evict useful entries and then
        // discover that its own resident textures exceed the whole budget.
        let mut candidate_textures = std::collections::BTreeMap::<usize, u64>::new();
        for input in &input_leases {
            candidate_textures
                .entry(input.texture_identity)
                .or_insert(input.resident_bytes);
        }
        candidate_textures
            .entry(output_texture_identity)
            .or_insert(output_resident_bytes);
        let candidate_alone_bytes = candidate_textures
            .values()
            .fold(retained_overhead_bytes, |total, bytes| {
                total.saturating_add(*bytes)
            });
        if candidate_alone_bytes > self.max_bytes {
            return false;
        }
        self.remove_key(&key);
        while self.entries.len() >= self.max_entries {
            if !self.evict_oldest() {
                return false;
            }
        }
        self.entries.push_back(Entry {
            key,
            _input_leases: input_leases,
            output,
            output_texture_identity,
            output_resident_bytes,
            retained_overhead_bytes,
        });
        self.recompute_retained_bytes();
        while self.retained_bytes > self.max_bytes {
            // Keep the newest useful entry and evict older entries until the
            // job's unique live-texture set fits the cache budget.
            if !self.evict_oldest() {
                return false;
            }
            self.recompute_retained_bytes();
        }
        true
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.retained_bytes = 0;
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }

    #[cfg(test)]
    pub(crate) fn hit_count(&self) -> usize {
        self.hits
    }

    fn remove_key(&mut self, key: &FrameCseKey) {
        if let Some(index) = self.entries.iter().position(|entry| &entry.key == key) {
            self.entries.remove(index);
            self.recompute_retained_bytes();
        }
    }

    fn evict_oldest(&mut self) -> bool {
        let Some(_entry) = self.entries.pop_front() else {
            return false;
        };
        self.recompute_retained_bytes();
        true
    }

    fn recompute_retained_bytes(&mut self) {
        let overhead = self.entries.iter().fold(0u64, |total, entry| {
            total.saturating_add(entry.retained_overhead_bytes)
        });
        let mut textures = std::collections::BTreeMap::<usize, u64>::new();
        for entry in &self.entries {
            for input in &entry._input_leases {
                textures
                    .entry(input.texture_identity)
                    .or_insert(input.resident_bytes);
            }
            textures
                .entry(entry.output_texture_identity)
                .or_insert(entry.output_resident_bytes);
        }
        self.retained_bytes = textures
            .values()
            .fold(overhead, |total, bytes| total.saturating_add(*bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn plugin(id: &str) -> crate::plugin_api::RegisteredPlugin {
        let manifest = crate::plugin_api::shipped_gpu_effect_manifest(id)
            .unwrap_or_else(|| panic!("missing enrolled manifest for {id}"))
            .clone();
        crate::plugin_api::RegisteredPlugin {
            manifest_path: PathBuf::from(format!("/bundled/{id}/aetherflow-effect.json")),
            manifest,
        }
    }

    fn zero_stage_words(count: usize) -> Vec<std::sync::Arc<[u32]>> {
        (0..count)
            .map(|_| std::sync::Arc::<[u32]>::from(vec![0; 264]))
            .collect()
    }

    fn key(uniform_word: u32, input_texture: usize) -> FrameCseKey {
        let levels = plugin(PURE_LEVELS_ID);
        let shader = include_str!("../examples/plugins/external-levels/levels.wgsl");
        let mut stage_words = vec![
            1920,
            1080,
            0,
            levels.manifest.parameters.len() as u32,
            0x3f80_0000,
            0,
            0,
            0,
        ];
        stage_words.resize(8 + MAX_PARAMETERS, 0);
        stage_words[8] = uniform_word;
        let effect = ResolvedEffectKey::for_exact_shipped_package(
            PURE_LEVELS_ID,
            &levels,
            shader,
            vec![0],
            &[std::sync::Arc::<[u32]>::from(stage_words)],
        )
        .unwrap();
        FrameCseKey::after_full_validation(FrameCseRequest {
            inputs: vec![InputTextureKey {
                gpu_context_identity: 7,
                texture_identity: input_texture,
                time: ExactTime {
                    numerator: 38,
                    denominator: 24,
                },
                width: 1920,
                height: 1080,
                role: FrameRoleKey::Color,
                depth: 32,
                hdr: false,
                semantics: FrameValueSemantics::PremultipliedLinearColor,
                source_generation: 4,
            }],
            evaluation_time: ExactTime {
                numerator: 38,
                denominator: 24,
            },
            target: TargetDomainKey {
                authored_extent: [1920, 1080],
                output_extent: [1920, 1080],
                divisor: 1,
                domain_words: Vec::new(),
            },
            nesting_depth: 1,
            output_role: FrameRoleKey::Color,
            output_depth: 32,
            output_hdr: false,
            output_semantics: FrameValueSemantics::PremultipliedLinearColor,
            effects: vec![effect],
        })
        .unwrap()
    }

    fn entry_overhead<F>(key: &FrameCseKey, lease_capacity: usize) -> u64 {
        key.estimated_heap_bytes()
            .checked_add(std::mem::size_of::<Entry<F>>() as u64)
            .and_then(|bytes| {
                let capacity = u64::try_from(lease_capacity).ok()?;
                let lease_bytes =
                    capacity.checked_mul(std::mem::size_of::<FrameCseInputLease<F>>() as u64)?;
                bytes.checked_add(lease_bytes)
            })
            .expect("small test cache key overhead fits u64")
    }

    fn single_entry_budget<F>(
        key: &FrameCseKey,
        lease_capacity: usize,
        input_bytes: u64,
        output_bytes: u64,
    ) -> u64 {
        entry_overhead::<F>(key, lease_capacity)
            .checked_add(input_bytes)
            .and_then(|bytes| bytes.checked_add(output_bytes))
            .expect("small test cache entry budget fits u64")
    }

    #[test]
    fn only_exact_enrolled_pure_packages_are_cache_eligible() {
        let levels = plugin(PURE_LEVELS_ID);
        let levels_shader = include_str!("../examples/plugins/external-levels/levels.wgsl");
        assert!(is_exact_shipped_pure_compute(&levels, levels_shader));
        // Levels currently declares a single `main` pass. Chroma Key below
        // covers the shipped multi-pass/original-index cache identity case.
        let selected = ResolvedEffectKey::for_exact_shipped_package(
            PURE_LEVELS_ID,
            &levels,
            levels_shader,
            vec![0],
            &zero_stage_words(1),
        )
        .unwrap();
        assert_eq!(selected.selected_stage_indices, vec![0]);
        assert_eq!(selected.pass_entry_points, vec!["main"]);
        assert_eq!(
            selected
                .uniform_words_for_selected_stage(0)
                .map(<[u32]>::len),
            Some(264)
        );
        assert_eq!(selected.uniform_words_for_selected_stage(1), None);
        assert!(ResolvedEffectKey::for_exact_shipped_package(
            PURE_LEVELS_ID,
            &levels,
            levels_shader,
            vec![0, 0],
            &zero_stage_words(2),
        )
        .is_none());
        assert!(ResolvedEffectKey::for_exact_shipped_package(
            PURE_LEVELS_ID,
            &levels,
            levels_shader,
            vec![0, 99],
            &zero_stage_words(2),
        )
        .is_none());

        // The shipped chroma key declares seven passes, but zero grow and
        // feather dispatch only original stages 0, 1, and 6. The cache key
        // must preserve those original indices rather than treating it as a
        // seven-stage chain or renumbering the remaining passes.
        let chroma = plugin(PURE_CHROMA_KEY_ID);
        let chroma_shader =
            include_str!("../examples/plugins/external-builtin-chroma-key/chroma_key.wgsl");
        let chroma_key = ResolvedEffectKey::for_exact_shipped_package(
            PURE_CHROMA_KEY_ID,
            &chroma,
            chroma_shader,
            vec![0, 1, 6],
            &zero_stage_words(3),
        )
        .unwrap();
        assert_eq!(chroma_key.selected_stage_indices, vec![0, 1, 6]);
        assert_eq!(chroma_key.pass_entry_points, vec!["main", "main", "main"]);
        let different_plan = ResolvedEffectKey::for_exact_shipped_package(
            PURE_CHROMA_KEY_ID,
            &chroma,
            chroma_shader,
            vec![0, 1, 5],
            &zero_stage_words(3),
        )
        .unwrap();
        assert_ne!(
            chroma_key, different_plan,
            "identity-pruned stages remain part of dispatch identity"
        );
        assert!(!is_exact_shipped_pure_compute(
            &levels,
            &format!("{levels_shader}\n// modified")
        ));

        let mut changed_manifest = levels.clone();
        changed_manifest.manifest.version.push_str("-changed");
        assert!(!is_exact_shipped_pure_compute(
            &changed_manifest,
            levels_shader
        ));

        let particles = plugin("com.aetherflow.builtin.particles");
        assert!(!is_exact_shipped_pure_compute(
            &particles,
            include_str!("../examples/plugins/external-builtin-particles/particles.wgsl")
        ));
    }

    #[test]
    fn cse_key_keeps_texture_time_semantics_and_exact_dispatch_words() {
        let base = key(0x3f00_0000, 10);
        assert_eq!(base, key(0x3f00_0000, 10));
        assert_ne!(
            base,
            key(0x3f00_0001, 10),
            "one exact uploaded uniform bit must distinguish outputs"
        );
        let mut changed = base.clone();
        let effects = std::sync::Arc::make_mut(&mut changed.effects);
        let mut words = effects[0].uniform_words_by_stage[0].to_vec();
        words[4] = 0x3f80_0001;
        effects[0].uniform_words_by_stage[0] = std::sync::Arc::from(words);
        assert_ne!(
            base, changed,
            "a one-bit sampled animation-time change must miss"
        );
        let mut changed = base.clone();
        let effects = std::sync::Arc::make_mut(&mut changed.effects);
        let mut words = effects[0].uniform_words_by_stage[0].to_vec();
        words[8] = 0x8000_0000;
        effects[0].uniform_words_by_stage[0] = std::sync::Arc::from(words);
        assert_ne!(
            base, changed,
            "signed zero remains distinct in exact uploaded parameter words"
        );
        assert_ne!(
            base,
            key(0x3f00_0000, 11),
            "different source texture must miss"
        );
        let mut changed = base.clone();
        changed.inputs[0].gpu_context_identity += 1;
        assert_ne!(base, changed, "a different GPU context must miss");
        let mut changed = base.clone();
        changed.inputs[0].width += 1;
        assert_ne!(base, changed, "different source dimensions must miss");
        let mut changed = base.clone();
        changed.inputs[0].role = FrameRoleKey::Normal;
        assert_ne!(base, changed, "different source roles must miss");
        let mut changed = base.clone();
        changed.inputs[0].depth = 16;
        assert_ne!(base, changed, "different source precision must miss");
        let mut changed = base.clone();
        changed.inputs[0].source_generation += 1;
        assert_ne!(base, changed, "source replacement generation must miss");
        let mut changed = base.clone();
        changed.evaluation_time.numerator += 1;
        assert_ne!(base, changed, "different evaluation time must miss");
        let mut changed = base.clone();
        changed.inputs[0].time.numerator += 1;
        assert_ne!(
            base, changed,
            "requested/source time remains exact even when f32 shader time can alias"
        );
        let mut changed = base.clone();
        changed.inputs[0].hdr = true;
        assert_ne!(base, changed);
        let mut changed = base.clone();
        changed.inputs[0].semantics = FrameValueSemantics::NumericData;
        assert_ne!(base, changed);
        let mut changed = base.clone();
        changed.target.output_extent[0] -= 1;
        assert_ne!(base, changed);
        let mut changed = base.clone();
        std::sync::Arc::make_mut(&mut changed.effects)[0].shader_source =
            Arc::from("different shader bytes");
        assert_ne!(base, changed);
    }

    #[test]
    fn cache_is_bounded_lru_and_holds_frame_leases_until_eviction_or_clear() {
        let key_a = key(1, 10);
        let key_b = key(2, 11);
        let max_entry = single_entry_budget::<&str>(&key_a, 1, 100, 200)
            .max(single_entry_budget::<&str>(&key_b, 1, 100, 200));
        let mut cache = BoundedFrameCse::with_limits(1, max_entry);
        let input_a = Arc::new("input a");
        let output_a = Arc::new("output a");
        let input_weak = Arc::downgrade(&input_a);
        let output_weak = Arc::downgrade(&output_a);
        assert!(cache.insert(
            key_a.clone(),
            vec![FrameCseInputLease {
                frame: Arc::clone(&input_a),
                texture_identity: 1,
                resident_bytes: 100,
            }],
            Arc::clone(&output_a),
            2,
            200,
        ));
        drop(input_a);
        drop(output_a);
        assert!(input_weak.upgrade().is_some());
        assert!(output_weak.upgrade().is_some());
        assert!(Arc::ptr_eq(
            &cache.get(&key_a).unwrap(),
            &output_weak.upgrade().unwrap()
        ));
        assert!(cache.insert(
            key_b.clone(),
            vec![FrameCseInputLease {
                frame: Arc::new("input b"),
                texture_identity: 3,
                resident_bytes: 100,
            }],
            Arc::new("output b"),
            4,
            200,
        ));
        assert!(
            input_weak.upgrade().is_none(),
            "LRU eviction releases the input texture lease"
        );
        assert!(
            output_weak.upgrade().is_none(),
            "LRU eviction releases the cached output lease"
        );
        assert!(cache.get(&key_a).is_none());
        assert!(cache.get(&key_b).is_some());
        assert_eq!(cache.len(), 1);
        cache.clear();
        assert_eq!(cache.retained_bytes(), 0);
    }

    #[test]
    fn over_budget_entry_is_skipped_without_render_failure() {
        let mut cache = BoundedFrameCse::with_limits(8, 256);
        let accepted = cache.insert(
            key(1, 1),
            vec![FrameCseInputLease {
                frame: Arc::new(()),
                texture_identity: 1,
                resident_bytes: 100,
            }],
            Arc::new(()),
            2,
            100,
        );
        assert!(
            !accepted,
            "key plus retained input/output exceeds explicit cache cap"
        );
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.retained_bytes(), 0);
    }

    #[test]
    fn rejected_oversized_candidate_preserves_existing_cache_entry() {
        let existing_key = key(0x3f80_0000, 17);
        let candidate_key = key(0x4000_0000, 19);
        let budget = single_entry_budget::<&str>(&existing_key, 1, 100, 200);
        let mut cache = BoundedFrameCse::with_limits(8, budget);
        let input = Arc::new("useful input");
        let output = Arc::new("useful cached output");
        let input_weak = Arc::downgrade(&input);
        let output_weak = Arc::downgrade(&output);
        assert!(cache.insert(
            existing_key.clone(),
            vec![FrameCseInputLease {
                frame: Arc::clone(&input),
                texture_identity: 31,
                resident_bytes: 100,
            }],
            Arc::clone(&output),
            32,
            200,
        ));
        let retained_before = cache.retained_bytes();
        drop(input);
        drop(output);

        assert!(!cache.insert(
            candidate_key,
            vec![FrameCseInputLease {
                frame: Arc::new("oversized input"),
                texture_identity: 41,
                resident_bytes: budget,
            }],
            Arc::new("oversized output"),
            42,
            1,
        ));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.retained_bytes(), retained_before);
        assert!(input_weak.upgrade().is_some());
        assert!(output_weak.upgrade().is_some());
        assert!(cache.get(&existing_key).is_some());
    }

    #[test]
    fn shared_texture_leases_count_once_in_job_cache_budget() {
        let first_key = key(10, 11);
        let second_key = key(10, 12);
        let overhead = entry_overhead::<&str>(&first_key, 1)
            .checked_add(entry_overhead::<&str>(&second_key, 1))
            .expect("two test key overheads fit u64");
        let max_bytes = overhead
            .checked_add(100 + 200 + 300)
            .expect("test resident byte budget fits u64");
        let mut cache = BoundedFrameCse::with_limits(8, max_bytes);
        let shared_input = Arc::new("shared input");
        let first_output = Arc::new("first output");
        assert!(cache.insert(
            first_key,
            vec![FrameCseInputLease {
                frame: Arc::clone(&shared_input),
                texture_identity: 1,
                resident_bytes: 100,
            }],
            first_output,
            2,
            200,
        ));
        let first_retained = cache.retained_bytes();

        let second_overhead = entry_overhead::<&str>(&second_key, 1);
        assert!(cache.insert(
            second_key,
            vec![FrameCseInputLease {
                frame: Arc::clone(&shared_input),
                texture_identity: 1,
                resident_bytes: 100,
            }],
            Arc::new("second output"),
            3,
            300,
        ));

        assert_eq!(
            cache.retained_bytes() - first_retained,
            second_overhead + 300,
            "the shared input texture is one resident allocation despite two Arc leases"
        );
    }
}
