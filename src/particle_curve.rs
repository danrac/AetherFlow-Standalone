//! Host-side Curve emitter resolution. Source paths and transforms stay in the
//! project model; workers receive only the resolved particle positions.

use crate::{
    document::{Document, Effect, Layer, ParticleCurveDistribution, PathGeometryV1, Time},
    particle_core::{ParticleError, ParticleState},
    path_geometry::{ArcLengthTable, Path},
};
const EVEN_RANDOM_CHANNEL: u64 = 0x4355_5256_455f_524e;
const ARC_TOLERANCE: f64 = 0.05;
const MAX_PATH_MEASUREMENTS_PER_QUERY: usize = 256;

#[derive(serde::Serialize)]
struct LayerBinding<'a> {
    id: &'a str,
    position: [f64; 2],
    transform: &'a crate::document::Transform,
    tracks: &'a [crate::document::Track],
    parent: Option<crate::parenting::Link>,
}

#[derive(serde::Serialize)]
struct BindingFingerprint<'a> {
    version: u32,
    composition: (&'a str, u32, u32, Time),
    curve: &'a crate::document::ParticleCurveEmitter,
    geometry: &'a crate::document::PathGeometryV1,
    #[serde(skip_serializing_if="Option::is_none")]
    instance_modifiers: Option<&'a [crate::shape_contents::Modifier]>,
    ancestry: Vec<LayerBinding<'a>>,
}

/// Hash the authored source geometry and complete transform ancestry used by
/// the emitter. This is stored separately from the effect-parameter hash.
pub fn binding_fingerprint_sha256(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
) -> Result<String, String> {
    let binding = effect
        .curve_emitter
        .as_ref()
        .ok_or_else(|| "Curve emitter binding is missing".to_owned())?;
    let composition = doc.composition();
    if !composition
        .layers
        .iter()
        .any(|layer| layer.id == target_layer_id)
    {
        return Err("Curve emitter target layer is missing".into());
    }
    let source = composition
        .layers
        .iter()
        .find(|layer| layer.id == binding.source_layer_id && layer.id != target_layer_id)
        .ok_or_else(|| "Curve emitter source layer is missing".to_owned())?;
    let geometry = source
        .source
        .as_deref()
        .and_then(|source_id| doc.assets.iter().find(|asset| asset.id == source_id))
        .and_then(|asset| asset.path_geometry.as_ref())
        .ok_or_else(|| "Curve emitter source has no path geometry".to_owned())?;
    let mut ancestry = Vec::new();
    let mut current: &Layer = source;
    let mut seen = std::collections::BTreeSet::new();
    loop {
        if !seen.insert(current.id.as_str()) || ancestry.len() >= 32 {
            return Err("Curve emitter transform ancestry is invalid".into());
        }
        let parent = crate::parenting::link(doc, &current.id);
        let parent_id = parent.as_ref().and_then(|link| link.parent.clone());
        ancestry.push(LayerBinding {
            id: &current.id,
            position: current.position,
            transform: &current.transform,
            tracks: &current.tracks,
            parent,
        });
        let Some(parent_id) = parent_id else {
            break;
        };
        current = composition
            .layers
            .iter()
            .find(|layer| layer.id == parent_id)
            .ok_or_else(|| "Curve emitter parent layer is missing".to_owned())?;
    }
    let input = BindingFingerprint {
        version: 1,
        composition: (
            &composition.id,
            composition.width,
            composition.height,
            composition.fps,
        ),
        curve: binding,
        geometry,
        instance_modifiers:source.path_style.as_ref().and_then(|s|s.instance_geometry_modifiers.as_deref()),
        ancestry,
    };
    let bytes = serde_json::to_vec(&input)
        .map_err(|_| "Curve emitter binding cannot be fingerprinted".to_owned())?;
    Ok(crate::particle_bake::hex(&crate::particle_bake::sha256(
        &bytes,
    )))
}

/// Resolve all currently alive states for a Curve emitter. The active
/// composition is used as the binding scope; the target layer must belong to
/// it. Animated source and parent transforms are evaluated exactly at birth.
pub fn states_at(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
) -> Result<Vec<ParticleState>, String> {
    let binding = effect
        .curve_emitter
        .as_ref()
        .ok_or_else(|| "Curve emitter binding is missing".to_owned())?;
    if !effect.enabled || effect.kind != "particles" {
        return Err("Curve emitter requires an enabled Particle System".into());
    }
    if !binding.start_percent.is_finite()
        || !binding.end_percent.is_finite()
        || binding.start_percent < 0.0
        || binding.end_percent > 100.0
        || binding.start_percent >= binding.end_percent
        || !binding.tangent_speed.is_finite()
        || binding.tangent_speed.abs() > 10_000.0
    {
        return Err("Curve emitter range or tangent speed is invalid".into());
    }

    let composition = doc.composition();
    let render_scale = [
        width as f64 / composition.width as f64,
        height as f64 / composition.height as f64,
    ];
    if render_scale
        .iter()
        .any(|scale| !scale.is_finite() || *scale <= 0.0)
        || (render_scale[0] - render_scale[1]).abs() > 1e-6
    {
        return Err("Curve emitter render scale is incompatible".into());
    }
    let target = composition
        .layers
        .iter()
        .find(|layer| layer.id == target_layer_id)
        .ok_or_else(|| "Curve emitter target layer is missing".to_owned())?;
    let source = composition
        .layers
        .iter()
        .find(|layer| layer.id == binding.source_layer_id)
        .filter(|layer| layer.id != target.id)
        .ok_or_else(|| "Curve emitter source layer is missing or unsupported".to_owned())?;
    let source_id = source
        .source
        .as_deref()
        .ok_or_else(|| "Curve emitter source has no path geometry".to_owned())?;
    let path_item = doc
        .assets
        .iter()
        .find(|item| item.id == source_id)
        .and_then(|item| item.path_geometry.as_ref())
        .ok_or_else(|| "Curve emitter source has no path geometry".to_owned())?;

    if let Some(reference) = effect
        .simulation_bake
        .as_ref()
        .filter(|reference| reference.frozen)
    {
        let expected_binding = binding_fingerprint_sha256(doc, target_layer_id, effect)?;
        if reference.binding_fingerprint_sha256.as_deref() != Some(&expected_binding) {
            return Err("Frozen Curve emitter bake is stale".into());
        }
        crate::particle_bake::validate_reference_for_effect(
            effect,
            reference.width,
            reference.height,
            reference,
        )
        .map_err(|_| "Frozen Curve emitter bake is invalid".to_owned())?;
        let start = time_for_frame(reference.start_frame, reference.fps)?;
        let end = time_for_frame(reference.end_frame_exclusive, reference.fps)?;
        if time.compare(start).is_lt() || time.compare(end).is_ge() {
            return Err("Frozen Curve emitter bake does not cover this frame".into());
        }
        let scale_x = width as f64 / reference.width as f64;
        let scale_y = height as f64 / reference.height as f64;
        if !scale_x.is_finite() || scale_x <= 0.0 || (scale_x - scale_y).abs() > 1e-6 {
            return Err("Frozen Curve emitter scale is incompatible".into());
        }
        let bake = crate::particle_bake::load_resolved_reference(reference)
            .map_err(|_| "Frozen Curve emitter bake is invalid".to_owned())?;
        return bake
            .states
            .iter()
            .copied()
            .filter_map(|mut state| {
                state.initial_position[0] *= scale_x;
                state.initial_position[1] *= scale_y;
                state.velocity[0] *= scale_x;
                state.velocity[1] *= scale_y;
                match state.sample_at(time) {
                    Ok(Some(_)) => Some(Ok(state)),
                    Ok(None) => None,
                    Err(error) => Some(Err(error)),
                }
            })
            .collect::<Result<Vec<_>, ParticleError>>()
            .map_err(|error| error.to_string());
    }

    let system = crate::effects::particle_system_for_effect(effect, width, height)
        .map_err(|error| error.to_string())?;
    let frame = if crate::effects::particle_system_version(effect) == 2 {
        system
            .sample_at_with_birth_snapshots(
                time,
                crate::effects::particle_lifetime_envelope(effect)
                    .map_err(|error| error.to_string())?,
                None,
                |id, birth| {
                    crate::effects::particle_birth_state_v2(effect, width, height, id, birth)
                },
            )
            .map_err(|error| error.to_string())?
    } else {
        system
            .sample_at(time, None)
            .map_err(|error| error.to_string())?
    };

    apply_binding_to_states(
        doc,
        target_layer_id,
        binding,
        path_item,
        &system,
        frame.particles,
        time,
        render_scale,
        None,
    )
}

#[allow(clippy::too_many_arguments)] // Each value is independently validated host context.
fn apply_binding_to_states(
    doc: &Document,
    target_layer_id: &str,
    binding: &crate::document::ParticleCurveEmitter,
    geometry: &PathGeometryV1,
    system: &crate::particle_core::ParticleSystem,
    states: Vec<ParticleState>,
    query_time: Time,
    render_scale: [f64; 2],
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Vec<ParticleState>, String> {
    let composition = doc.composition();
    let source = composition
        .layers
        .iter()
        .find(|layer| layer.id == binding.source_layer_id && layer.id != target_layer_id)
        .ok_or_else(|| "Curve emitter source layer is missing or unsupported".to_owned())?;
    // Keep only the most recently used table. Particle states are sorted by
    // birth time, so this reuses the table across a burst while bounding the
    // cache to one (potentially subdivided) path.
    let animated=crate::shape_contents::effective_modifiers(geometry,source).iter().any(|m|m.enabled&&!m.tracks.is_empty());
    let evaluate_path=|time|crate::shape_contents::instance_path_at(geometry,source,time)
        .map_err(|_|"Curve emitter path geometry is invalid".to_owned());
    let static_path=if animated{None}else{Some(evaluate_path(query_time)?.ok_or_else(||"Curve emitter Shape path was completely trimmed".to_owned())?)};
    let mut cached_table: Option<(crate::parenting::Matrix, Option<Time>, ArcLengthTable)> = None;
    let mut measurements = 0usize;
    if states.is_empty() {
        // Report a degenerate authored source even when the current query has
        // no live particles; otherwise the binding would appear valid until
        // the first birth.
        let matrix = crate::parenting::multiply(
            [render_scale[0], 0.0, 0.0, render_scale[1], 0.0, 0.0],
            crate::parenting::world(doc, source, query_time)
                .map_err(|_| "Curve emitter source transform is invalid".to_owned())?,
        );
        let sampled=if let Some(p)=&static_path{Some(p.clone())}else{evaluate_path(query_time)?};
        let Some(sampled)=sampled else{return Ok(vec![])};
        let path = transform_path(&sampled, matrix)?;
        ArcLengthTable::measure(&path, ARC_TOLERANCE)
            .map_err(|error| format!("Curve emitter path is unavailable: {error}"))?;
        measurements = 1;
    }
    let mut result = Vec::with_capacity(states.len());
    for (index, mut state) in states.into_iter().enumerate() {
        if index.is_multiple_of(256)
            && cancelled.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
        {
            return Err("Curve emitter operation cancelled".into());
        }
        let matrix = crate::parenting::multiply(
            [render_scale[0], 0.0, 0.0, render_scale[1], 0.0, 0.0],
            crate::parenting::world(doc, source, state.birth_time)
                .map_err(|_| "Curve emitter source transform is invalid".to_owned())?,
        );
        if cached_table
            .as_ref()
            .is_none_or(|(cached_matrix,cached_time,_)| *cached_matrix != matrix || *cached_time!=animated.then_some(state.birth_time))
        {
            if measurements >= MAX_PATH_MEASUREMENTS_PER_QUERY {
                return Err("Curve emitter path-measurement budget exceeded".into());
            }
            let sampled=if let Some(p)=&static_path{Some(p.clone())}else{evaluate_path(state.birth_time)?};
            // A fully trimmed animated source emits nothing at that birth.
            let Some(sampled)=sampled else{cached_table=None;continue;};
            let path = transform_path(&sampled, matrix)?;
            let table = ArcLengthTable::measure(&path, ARC_TOLERANCE)
                .map_err(|error| format!("Curve emitter path is unavailable: {error}"))?;
            cached_table = Some((matrix, animated.then_some(state.birth_time), table));
            measurements += 1;
        }
        let table = &cached_table.as_ref().expect("table inserted above").2;
        let progress = match binding.distribution {
            ParticleCurveDistribution::Even => {
                let count = system
                    .scheduled_birth_count(state.id)
                    .map_err(|error| error.to_string())?;
                if count == 0 || state.id.ordinal >= count {
                    return Err("Curve emitter birth ordinal is invalid".into());
                }
                (f64::from(state.id.ordinal) + 0.5) / f64::from(count)
            }
            ParticleCurveDistribution::SeededRandom => {
                crate::particle_core::property_unit(state.id, EVEN_RANDOM_CHANNEL)
            }
        };
        let fraction = (binding.start_percent
            + (binding.end_percent - binding.start_percent) * progress)
            / 100.0;
        let sample = table
            .sample_fraction(fraction)
            .map_err(|error| format!("Curve emitter path is unavailable: {error}"))?;
        state.initial_position = sample.position;
        state.velocity[0] += sample.tangent[0] * binding.tangent_speed * render_scale[0];
        state.velocity[1] += sample.tangent[1] * binding.tangent_speed * render_scale[1];
        result.push(state);
    }
    Ok(result)
}

fn time_for_frame(frame: i64, fps: Time) -> Result<Time, String> {
    Time::wide(
        i128::from(frame)
            .checked_mul(i128::from(fps.den))
            .ok_or_else(|| "Particle frame time overflow".to_owned())?,
        i128::from(fps.num),
    )
    .map_err(|_| "Particle frame time is invalid".to_owned())
}

/// Build unique analytic birth states for a Curve emitter. Path transforms
/// use the same resolver as live rendering; the returned dependency hash must
/// be copied to `ParticleBakeRef::binding_fingerprint_sha256`.
#[allow(clippy::too_many_arguments)] // Mirrors the bounded bake API used by the UI job.
pub fn build_bake_cancellable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(crate::particle_bake::ParticleBake, String), String> {
    if effect.kind != "particles" || effect.curve_emitter.is_none() {
        return Err("Curve emitter bake requires a Curve Particle System".into());
    }
    if start_frame < 0 || end_frame_exclusive <= start_frame {
        return Err("Curve emitter bake range is invalid".into());
    }
    let binding_fingerprint = binding_fingerprint_sha256(doc, target_layer_id, effect)?;
    let system = crate::effects::particle_system_for_effect(effect, width, height)
        .map_err(|error| error.to_string())?;
    let range_start = time_for_frame(start_frame, fps)?;
    let range_end = time_for_frame(end_frame_exclusive, fps)?;
    let algorithm_version = match crate::effects::particle_system_version(effect) {
        1 => {
            const DRIVERS: &[&str] = &[
                "emitter_x",
                "emitter_y",
                "emitter_width",
                "emitter_height",
                "emission_mode",
                "rate",
                "start_time",
                "end_time",
                "burst_count",
                "burst_time",
                "seed",
                "lifetime",
                "velocity_x",
                "velocity_y",
            ];
            if DRIVERS
                .iter()
                .any(|driver| effect.animation.contains_key(*driver))
            {
                return Err("Curve v1 bake requires unanimated simulation settings".into());
            }
            crate::particle_bake::ALGORITHM_VERSION
        }
        2 => {
            crate::effects::validate_particle_v2_tracks(effect)
                .map_err(|_| "Curve v2 bake has unsupported animation".to_owned())?;
            crate::particle_bake::ALGORITHM_VERSION_BIRTH_SNAPSHOT
        }
        _ => return Err("Curve emitter requires Particle System version 1 or 2".into()),
    };
    let mut states = if algorithm_version == crate::particle_bake::ALGORITHM_VERSION {
        system
            .birth_states_in_range(range_start, range_end, cancelled)
            .map_err(|error| error.to_string())?
    } else {
        system
            .birth_states_in_range_with_snapshots(
                range_start,
                range_end,
                crate::effects::particle_lifetime_envelope(effect)
                    .map_err(|error| error.to_string())?,
                cancelled,
                |id, birth| {
                    crate::effects::particle_birth_state_v2(effect, width, height, id, birth)
                },
            )
            .map_err(|error| error.to_string())?
    };
    let binding = effect.curve_emitter.as_ref().expect("checked above");
    let source = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == binding.source_layer_id)
        .ok_or_else(|| "Curve emitter source layer is missing".to_owned())?;
    let geometry = source
        .source
        .as_deref()
        .and_then(|id| doc.assets.iter().find(|asset| asset.id == id))
        .and_then(|asset| asset.path_geometry.as_ref())
        .ok_or_else(|| "Curve emitter source has no path geometry".to_owned())?;
    states = apply_binding_to_states(
        doc,
        target_layer_id,
        binding,
        geometry,
        &system,
        states,
        range_start,
        [1.0, 1.0],
        cancelled,
    )?;
    let fingerprint = if algorithm_version == crate::particle_bake::ALGORITHM_VERSION {
        crate::particle_bake::fingerprint_v1(
            effect,
            width,
            height,
            fps,
            start_frame,
            end_frame_exclusive,
        )
    } else {
        crate::particle_bake::fingerprint_v2(
            effect,
            width,
            height,
            fps,
            start_frame,
            end_frame_exclusive,
        )
    }
    .map_err(|error| error.to_string())?;
    let bake = crate::particle_bake::ParticleBake {
        algorithm_version,
        start_frame,
        end_frame_exclusive,
        fps,
        width,
        height,
        fingerprint,
        states,
    };
    bake.validate().map_err(|error| error.to_string())?;
    Ok((bake, binding_fingerprint))
}

pub(crate) fn transform_path(path: &Path, matrix: crate::parenting::Matrix) -> Result<Path, String> {
    let mut result = path.clone();
    for cubic in &mut result.cubics {
        cubic.p0 = crate::parenting::point(matrix, cubic.p0);
        cubic.p1 = crate::parenting::point(matrix, cubic.p1);
        cubic.p2 = crate::parenting::point(matrix, cubic.p2);
        cubic.p3 = crate::parenting::point(matrix, cubic.p3);
        if [cubic.p0, cubic.p1, cubic.p2, cubic.p3]
            .into_iter()
            .flatten()
            .any(|coordinate| !coordinate.is_finite() || coordinate.abs() > 1.0e9)
        {
            return Err("Curve emitter transformed path is invalid".into());
        }
    }
    Ok(result)
}

/// Convert resolved birth states to positions at the query time, preserving
/// ordering and identity expected by the external worker payload.
pub fn positions_at(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
) -> Result<Vec<[f64; 2]>, String> {
    states_at(doc, target_layer_id, effect, width, height, time)?
        .iter()
        .map(|state| {
            state
                .sample_at(time)
                .map_err(|error: ParticleError| error.to_string())?
                .map(|sample| sample.position)
                .ok_or_else(|| "Curve emitter returned a dead particle".to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{PathGeometryV1, PathStyleV1, ProjectItem};

    #[test]
    fn transformed_cubic_preserves_composition_space_controls() {
        let path = Path {
            cubics: vec![crate::path_geometry::Cubic {
                p0: [0.0, 0.0],
                p1: [1.0, 0.0],
                p2: [2.0, 0.0],
                p3: [3.0, 0.0],
            }],
            closed: false,
        };
        let transformed = transform_path(&path, [2.0, 0.0, 0.0, 1.0, 10.0, -2.0]).unwrap();
        assert_eq!(transformed.cubics[0].p0, [10.0, -2.0]);
        assert_eq!(transformed.cubics[0].p3, [16.0, -2.0]);
    }

    fn curve_document(distribution: ParticleCurveDistribution) -> Document {
        let mut doc: Document = serde_json::from_str(include_str!(
            "../examples/particle-system-v1-demo.aetherflow.json"
        ))
        .unwrap();
        doc.required_features
            .push("particle-curve-emitter.v1".into());
        doc.required_features.push("path-strokes.v1".into());
        doc.assets.push(ProjectItem {
            path_geometry: Some(PathGeometryV1 {
                version: 1,
                geometry_modifiers: vec![],
                closed: false,
                points: vec![
                    [0.0, 0.0],
                    [0.0, 0.0],
                    [33.0, 0.0],
                    [100.0, 0.0],
                    [66.0, 0.0],
                    [100.0, 0.0],
                ],
            }),
            primitive: None,
            shape: None,
            path: None,
            duration: None,
            id: "curve-path".into(),
            name: "Curve Path".into(),
            kind: "solid".into(),
            size: [100.0, 100.0],
            color_linear: [1.0; 4],
        });
        let mut source = doc.composition().layers[0].clone();
        source.id = "curve-source".into();
        source.name = "Curve Path".into();
        source.kind = "solid".into();
        source.source = Some("curve-path".into());
        source.path_style = Some(PathStyleV1::new_path_default(false));
        source.effects.clear();
        source.position = [0.0; 2];
        let composition = doc.composition_mut();
        composition.layer_order.push(source.id.clone());
        composition.layers.push(source);
        let target = composition
            .layers
            .iter_mut()
            .find(|layer| layer.id == "solid-blue")
            .unwrap();
        let effect = target.effects.first_mut().unwrap();
        effect.params.insert("emitter_shape".into(), 2.0);
        effect.params.insert("burst_count".into(), 2.0);
        effect.curve_emitter = Some(crate::document::ParticleCurveEmitter {
            source_layer_id: "curve-source".into(),
            distribution,
            start_percent: 0.0,
            end_percent: 100.0,
            tangent_speed: 10.0,
        });
        doc
    }

    #[test]
    fn even_burst_uses_global_ordinal_and_curve_tangent_for_initial_state() {
        let doc = curve_document(ParticleCurveDistribution::Even);
        let effect = &doc.composition().layers[0].effects[0];
        let first = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(first.len(), 2);
        assert!((first[0].initial_position[0] - 25.0).abs() < 0.01);
        assert!((first[1].initial_position[0] - 75.0).abs() < 0.01);
        assert_eq!(first[0].initial_position[1], 0.0);
        assert!((first[0].velocity[0] - 10.0).abs() < 0.001);

        let later = positions_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(1, 2).unwrap(),
        )
        .unwrap();
        let reverse = positions_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(1, 2).unwrap(),
        )
        .unwrap();
        assert_eq!(later, reverse);
        assert!((later[0][0] - 30.0).abs() < 0.01);
    }

    #[test]
    fn seeded_distribution_is_query_order_independent() {
        let doc = curve_document(ParticleCurveDistribution::SeededRandom);
        let effect = &doc.composition().layers[0].effects[0];
        let ids_at_start: Vec<_> = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap()
        .into_iter()
        .map(|state| (state.id, state.initial_position))
        .collect();
        let _later = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(1, 2).unwrap(),
        )
        .unwrap();
        let after = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(ids_at_start.len(), after.len());
        for (state, (id, position)) in after.iter().zip(ids_at_start) {
            assert_eq!(state.id, id);
            assert_eq!(state.initial_position, position);
        }
    }

    #[test]
    fn animated_source_translation_is_sampled_at_each_birth_time() {
        let mut doc = curve_document(ParticleCurveDistribution::Even);
        let composition = doc.composition_mut();
        let particle = composition
            .layers
            .iter_mut()
            .find(|layer| layer.id == "solid-blue")
            .unwrap();
        let effect = &mut particle.effects[0];
        effect.params.insert("emission_mode".into(), 0.0);
        effect.params.insert("rate".into(), 1.0);
        effect.params.insert("start_time".into(), 0.0);
        effect.params.insert("end_time".into(), 2.0);
        effect.params.insert("lifetime".into(), 10.0);
        composition
            .layers
            .iter_mut()
            .find(|layer| layer.id == "curve-source")
            .unwrap()
            .tracks
            .push(crate::document::Track {
                property: "position".into(),
                interpolation: "linear".into(),
                keys: vec![
                    crate::document::Key {
                        tangents: None,
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!([0.0, 0.0]),
                    },
                    crate::document::Key {
                        tangents: None,
                        time: Time::new(1, 1).unwrap(),
                        value: serde_json::json!([10.0, 0.0]),
                    },
                ],
            });
        let effect = &doc.composition().layers[0].effects[0];
        let states = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(1, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(states.len(), 2);
        assert!((states[0].initial_position[0] - 25.0).abs() < 0.01);
        // The source layer's authored base position is 60px; the keyframe
        // adds another 10px at the second birth. This confirms birth-time
        // transform sampling rather than evaluating all particles at query time.
        assert!((states[1].initial_position[0] - 85.0).abs() < 0.01);
    }

    #[test]
    fn curve_bake_uses_live_birth_resolver_and_tracks_source_fingerprint() {
        let doc = curve_document(ParticleCurveDistribution::Even);
        let composition = doc.composition();
        let effect = &composition.layers[0].effects[0];
        let (bake, binding_hash) = build_bake_cancellable(
            &doc,
            "solid-blue",
            effect,
            composition.width,
            composition.height,
            composition.fps,
            0,
            2,
            None,
        )
        .unwrap();
        assert_eq!(bake.states.len(), 2);
        let live = states_at(
            &doc,
            "solid-blue",
            effect,
            composition.width,
            composition.height,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(bake.states, live);
        let mut changed = doc.clone();
        changed
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "curve-source")
            .unwrap()
            .position[0] += 1.0;
        let changed_effect = &changed.composition().layers[0].effects[0];
        assert_ne!(
            binding_hash,
            binding_fingerprint_sha256(&changed, "solid-blue", changed_effect).unwrap()
        );
    }

    #[test]
    fn curve_bake_binding_and_sidecar_survive_save_as_and_reopen() {
        use std::fs;

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "aetherflow-curve-relocate-{}-{nonce}",
            std::process::id()
        ));
        let source_root = base.join("source");
        let destination = base.join("destination");
        fs::create_dir_all(&source_root).unwrap();
        fs::create_dir_all(&destination).unwrap();

        let mut document = curve_document(ParticleCurveDistribution::Even);
        let composition = document.composition();
        let target = &composition.layers[0];
        let effect = &target.effects[0];
        let (bake, binding_hash) = build_bake_cancellable(
            &document,
            &target.id,
            effect,
            composition.width,
            composition.height,
            composition.fps,
            0,
            2,
            None,
        )
        .unwrap();
        let uri = crate::particle_bake::write_project_bake(&source_root, &bake).unwrap();
        let mut reference =
            crate::particle_bake::ParticleBakeRef::from_bake(uri, &bake, true).unwrap();
        reference.binding_fingerprint_sha256 = Some(binding_hash.clone());
        reference.resolved_project_root = Some(source_root.clone());
        document.composition_mut().layers[0].effects[0].simulation_bake = Some(reference);
        crate::editor::feature(&mut document, "particle-bake.v1");
        crate::editor::feature(&mut document, "particle-curve-emitter.v1");
        crate::editor::feature(&mut document, "project-items.v1");
        crate::editor::feature(&mut document, "path-strokes.v1");
        document.validate().unwrap();

        let source_project = source_root.join("Curve.aetherflow.json");
        crate::storage::atomic_write(
            &source_project,
            &crate::storage::project_bytes(&document, &source_project).unwrap(),
            crate::storage::Fault::None,
        )
        .unwrap();
        let reopened = crate::storage::open(&source_project).unwrap();
        let staged = crate::storage::stage_particle_bakes(&reopened, &destination).unwrap();
        let saved_project = destination.join("Curve.aetherflow.json");
        crate::storage::atomic_write(
            &saved_project,
            &crate::storage::project_bytes(&staged, &saved_project).unwrap(),
            crate::storage::Fault::None,
        )
        .unwrap();
        let relocated = crate::storage::open(&saved_project).unwrap();
        let relocated_effect = &relocated.composition().layers[0].effects[0];
        assert_eq!(
            relocated_effect
                .simulation_bake
                .as_ref()
                .unwrap()
                .binding_fingerprint_sha256
                .as_deref(),
            Some(binding_hash.as_str())
        );
        fs::remove_dir_all(&source_root).unwrap();
        let frozen_states = states_at(
            &relocated,
            "solid-blue",
            relocated_effect,
            relocated.composition().width,
            relocated.composition().height,
            Time::new(1, 48).unwrap(),
        )
        .unwrap();
        assert_eq!(frozen_states.len(), 2);
        fs::remove_dir_all(base).unwrap();
    }
}
