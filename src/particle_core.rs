//! Deterministic, frame-analytic particle emission core.
//!
//! Deterministic v1 particle evaluation used by the opt-in `particles` effect.
//! Each query derives the same birth states directly from exact composition
//! time, so scrubbing order does not change particle identity or position.
use crate::document::Time;
use std::sync::atomic::{AtomicBool, Ordering};

pub const CORE_VERSION: u32 = 1;
pub const MAX_BIRTHS_PER_QUERY: usize = 100_000;
const MAX_RATE_PER_SECOND: f64 = 1_000_000.0;
const MAX_TIME_SECONDS: f64 = 1_000_000_000.0;
const MAX_LIFETIME_SECONDS: f64 = 31_536_000.0;
const MAX_COORDINATE: f64 = 1_000_000_000.0;
const CANCEL_POLL_INTERVAL: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub numerator: u32,
    pub denominator: u32,
}

impl Rate {
    pub fn new(numerator: u32, denominator: u32) -> Result<Self, ParticleError> {
        if numerator == 0 || denominator == 0 || numerator > 1_000_000 || denominator > 1_000_000 {
            return Err(ParticleError::Invalid("continuous rate is out of bounds"));
        }
        if numerator as f64 / denominator as f64 > MAX_RATE_PER_SECOND {
            return Err(ParticleError::Invalid("continuous rate is out of bounds"));
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EmitterGeometry {
    Point {
        position: [f64; 2],
    },
    Box {
        minimum: [f64; 2],
        maximum: [f64; 2],
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContinuousEmission {
    /// Stable authored identity for this emission stream.
    pub id: u64,
    pub rate: Rate,
    /// Optional piecewise-constant/linear emission rate. Empty keeps the
    /// original exact rational constant-rate schedule.
    pub rate_curve: Vec<RateKey>,
    pub rate_interpolation: RateInterpolation,
    /// Births occur in `[start, end)`; a birth exactly at `start` is included.
    pub start: Time,
    pub end: Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateInterpolation {
    Hold,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RateKey {
    pub time: Time,
    /// Rate in particles per second, already checked against effect bounds.
    pub rate: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Burst {
    /// Stable authored identity; IDs must be unique within a system.
    pub id: u64,
    /// Every particle in the burst is born at this exact composition time.
    pub time: Time,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSystem {
    pub seed: u64,
    pub emitter_id: u64,
    pub geometry: EmitterGeometry,
    /// Initial velocity in composition pixels per second.
    pub velocity: [f64; 2],
    /// Fixed lifetime in exact composition seconds.
    pub lifetime: Time,
    pub continuous: Option<ContinuousEmission>,
    pub bursts: Vec<Burst>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParticleError {
    Invalid(&'static str),
    LimitExceeded,
    Cancelled,
    TimeOverflow,
}

impl std::fmt::Display for ParticleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::LimitExceeded => f.write_str("particle birth budget exceeded"),
            Self::Cancelled => f.write_str("particle query cancelled"),
            Self::TimeOverflow => f.write_str("particle time arithmetic overflow"),
        }
    }
}

impl std::error::Error for ParticleError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ParticleId {
    pub seed: u64,
    pub emitter_id: u64,
    pub event_kind: u8,
    pub event_id: u64,
    pub ordinal: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleState {
    pub id: ParticleId,
    pub birth_time: Time,
    pub initial_position: [f64; 2],
    pub velocity: [f64; 2],
    pub lifetime: Time,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleSample {
    pub id: ParticleId,
    pub birth_time: Time,
    pub age_seconds: f64,
    /// Exact-rational age/lifetime converted to f64 only for curve sampling.
    pub normalized_age: f64,
    pub position: [f64; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParticleFrame {
    pub time: Time,
    pub births_considered: usize,
    /// Stable birth states for particles alive at `time`, sorted by birth time
    /// and identity. These states are the deterministic input to later baking.
    pub particles: Vec<ParticleState>,
}

impl ParticleSystem {
    /// Total number of births in the stable event identified by a particle ID.
    /// Used by finite-interval emitters to map ordinals independently of the
    /// currently alive subset.
    pub fn scheduled_birth_count(&self, id: ParticleId) -> Result<u32, ParticleError> {
        match id.event_kind {
            0 => {
                let stream = self
                    .continuous
                    .as_ref()
                    .filter(|stream| stream.id == id.event_id)
                    .ok_or(ParticleError::Invalid("unknown continuous event"))?;
                u32::try_from(continuous_birth_count(stream)?)
                    .map_err(|_| ParticleError::LimitExceeded)
            }
            1 => self
                .bursts
                .iter()
                .find(|burst| burst.id == id.event_id)
                .map(|burst| burst.count)
                .ok_or(ParticleError::Invalid("unknown burst event")),
            _ => Err(ParticleError::Invalid("unknown particle event kind")),
        }
    }

    pub fn state_for_birth(&self, id: ParticleId, birth_time: Time) -> ParticleState {
        ParticleState {
            id,
            birth_time,
            initial_position: self.initial_position(id),
            velocity: self.velocity,
            lifetime: self.lifetime,
        }
    }

    pub fn validate(&self) -> Result<(), ParticleError> {
        validate_time(self.lifetime)?;
        if self.lifetime.num <= 0 || self.lifetime.seconds() > MAX_LIFETIME_SECONDS {
            return Err(ParticleError::Invalid("particle lifetime is out of bounds"));
        }
        if !self
            .velocity
            .iter()
            .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE)
        {
            return Err(ParticleError::Invalid(
                "particle velocity is not finite or bounded",
            ));
        }
        match self.geometry {
            EmitterGeometry::Point { position } => validate_point(position)?,
            EmitterGeometry::Box { minimum, maximum } => {
                validate_point(minimum)?;
                validate_point(maximum)?;
                if (0..2).any(|axis| minimum[axis] > maximum[axis]) {
                    return Err(ParticleError::Invalid("emitter box bounds are reversed"));
                }
            }
        }
        if let Some(stream) = self.continuous.as_ref() {
            Rate::new(stream.rate.numerator, stream.rate.denominator)?;
            validate_range(stream.start, stream.end)?;
            validate_rate_curve(stream)?;
            continuous_birth_count(stream)?;
        }
        let mut ids = std::collections::BTreeSet::new();
        for burst in &self.bursts {
            validate_time(burst.time)?;
            if !ids.insert(burst.id) {
                return Err(ParticleError::Invalid("burst IDs must be unique"));
            }
        }
        Ok(())
    }

    pub fn sample_at(
        &self,
        time: Time,
        cancelled: Option<&AtomicBool>,
    ) -> Result<ParticleFrame, ParticleError> {
        self.sample_at_with_birth_snapshots(time, self.lifetime, cancelled, |id, birth_time| {
            Ok(ParticleState {
                id,
                birth_time,
                initial_position: self.initial_position(id),
                velocity: self.velocity,
                lifetime: self.lifetime,
            })
        })
    }

    /// Sample using immutable per-birth states. `maximum_lifetime` is a
    /// conservative envelope used only to find candidate births; each
    /// snapshot's own lifetime determines whether it is alive at `time`.
    pub fn sample_at_with_birth_snapshots<F>(
        &self,
        time: Time,
        maximum_lifetime: Time,
        cancelled: Option<&AtomicBool>,
        mut snapshot: F,
    ) -> Result<ParticleFrame, ParticleError>
    where
        F: FnMut(ParticleId, Time) -> Result<ParticleState, ParticleError>,
    {
        self.validate()?;
        validate_time(time)?;
        validate_time(maximum_lifetime)?;
        if maximum_lifetime.num <= 0
            || maximum_lifetime.compare(self.lifetime).is_lt()
            || maximum_lifetime.seconds() > MAX_LIFETIME_SECONDS
        {
            return Err(ParticleError::Invalid(
                "particle lifetime envelope is out of bounds",
            ));
        }
        if is_cancelled(cancelled) {
            return Err(ParticleError::Cancelled);
        }
        let mut continuous_window = None;
        let continuous_count = if let Some(stream) = self.continuous.as_ref() {
            let end = births_through(stream, time)?;
            let oldest_live = first_birth_after(stream, subtract_time(time, maximum_lifetime)?)?;
            let start = oldest_live.min(end);
            continuous_window = Some((stream, start, end));
            end - start
        } else {
            0
        };
        let burst_count = self
            .bursts
            .iter()
            .filter(|burst| time.compare(burst.time).is_ge())
            .try_fold(0usize, |total, burst| {
                let age = subtract_time(time, burst.time)?;
                if age.compare(maximum_lifetime).is_ge() {
                    return Ok(total);
                }
                total
                    .checked_add(burst.count as usize)
                    .ok_or(ParticleError::LimitExceeded)
            })?;
        let births_considered = continuous_count
            .checked_add(burst_count)
            .ok_or(ParticleError::LimitExceeded)?;
        if births_considered > MAX_BIRTHS_PER_QUERY {
            return Err(ParticleError::LimitExceeded);
        }

        let mut particles = Vec::with_capacity(births_considered);
        if let Some((stream, first, end)) = continuous_window {
            if end > u32::MAX as usize + 1 {
                return Err(ParticleError::LimitExceeded);
            }
            for ordinal in first..end {
                poll_cancel(cancelled, ordinal - first)?;
                let ordinal_u64 =
                    u64::try_from(ordinal).map_err(|_| ParticleError::LimitExceeded)?;
                let birth_time = continuous_birth_time(stream, ordinal_u64)?;
                let id = ParticleId {
                    seed: self.seed,
                    emitter_id: self.emitter_id,
                    event_kind: 0,
                    event_id: stream.id,
                    ordinal: u32::try_from(ordinal).map_err(|_| ParticleError::LimitExceeded)?,
                };
                let state = snapshot(id, birth_time)?;
                if state.birth_time != birth_time {
                    return Err(ParticleError::Invalid(
                        "birth snapshot changed the stable birth time",
                    ));
                }
                if state.sample_at(time)?.is_some() {
                    particles.push(state);
                }
            }
        }
        let mut checked = continuous_count;
        for burst in &self.bursts {
            if time.compare(burst.time).is_lt() {
                continue;
            }
            if subtract_time(time, burst.time)?
                .compare(maximum_lifetime)
                .is_ge()
            {
                continue;
            }
            for ordinal in 0..burst.count {
                poll_cancel(cancelled, checked)?;
                checked = checked.saturating_add(1);
                let id = ParticleId {
                    seed: self.seed,
                    emitter_id: self.emitter_id,
                    event_kind: 1,
                    event_id: burst.id,
                    ordinal,
                };
                let state = snapshot(id, burst.time)?;
                if state.birth_time != burst.time {
                    return Err(ParticleError::Invalid(
                        "birth snapshot changed the stable birth time",
                    ));
                }
                if state.sample_at(time)?.is_some() {
                    particles.push(state);
                }
            }
        }
        if is_cancelled(cancelled) {
            return Err(ParticleError::Cancelled);
        }
        particles.sort_by(|a, b| {
            a.birth_time
                .compare(b.birth_time)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(ParticleFrame {
            time,
            births_considered,
            particles,
        })
    }

    /// Enumerate the unique birth states that can be visible at any instant in
    /// `[range_start, range_end)`. Used for compact static-system bakes.
    pub fn birth_states_in_range(
        &self,
        range_start: Time,
        range_end: Time,
        cancelled: Option<&AtomicBool>,
    ) -> Result<Vec<ParticleState>, ParticleError> {
        self.birth_states_in_range_with_snapshots(
            range_start,
            range_end,
            self.lifetime,
            cancelled,
            |id, birth_time| Ok(self.state_for_birth(id, birth_time)),
        )
    }

    /// Enumerate unique candidate births using a conservative lifetime
    /// envelope, then retain only states whose sampled lifetime overlaps the
    /// requested half-open range.
    pub fn birth_states_in_range_with_snapshots<F>(
        &self,
        range_start: Time,
        range_end: Time,
        maximum_lifetime: Time,
        cancelled: Option<&AtomicBool>,
        mut snapshot: F,
    ) -> Result<Vec<ParticleState>, ParticleError>
    where
        F: FnMut(ParticleId, Time) -> Result<ParticleState, ParticleError>,
    {
        self.validate()?;
        validate_time(range_start)?;
        validate_time(range_end)?;
        validate_time(maximum_lifetime)?;
        if range_start.compare(range_end).is_ge() {
            return Err(ParticleError::Invalid(
                "particle bake range must be nonempty",
            ));
        }
        if maximum_lifetime.num <= 0
            || maximum_lifetime.compare(self.lifetime).is_lt()
            || maximum_lifetime.seconds() > MAX_LIFETIME_SECONDS
        {
            return Err(ParticleError::Invalid(
                "particle lifetime envelope is out of bounds",
            ));
        }
        if is_cancelled(cancelled) {
            return Err(ParticleError::Cancelled);
        }
        let cutoff = subtract_time(range_start, maximum_lifetime)?;
        let mut windows = Vec::new();
        let mut total = 0usize;
        if let Some(stream) = self.continuous.as_ref() {
            let first = first_birth_after(stream, cutoff)?;
            let end = births_before(stream, range_end)?;
            let end = end.max(first);
            total = end - first;
            windows.push((stream, first, end));
        }
        for burst in &self.bursts {
            if burst.time.compare(range_end).is_lt()
                && subtract_time(death_time(burst.time, maximum_lifetime)?, range_start)?.num > 0
            {
                total = total
                    .checked_add(burst.count as usize)
                    .ok_or(ParticleError::LimitExceeded)?;
            }
        }
        if total > MAX_BIRTHS_PER_QUERY {
            return Err(ParticleError::LimitExceeded);
        }
        let mut states = Vec::with_capacity(total);
        let mut checked = 0usize;
        for (stream, first, end) in windows {
            if end > u32::MAX as usize + 1 {
                return Err(ParticleError::LimitExceeded);
            }
            for ordinal in first..end {
                poll_cancel(cancelled, checked)?;
                checked += 1;
                let birth = continuous_birth_time(stream, ordinal as u64)?;
                let id = ParticleId {
                    seed: self.seed,
                    emitter_id: self.emitter_id,
                    event_kind: 0,
                    event_id: stream.id,
                    ordinal: ordinal as u32,
                };
                let state = snapshot(id, birth)?;
                if state.birth_time != birth {
                    return Err(ParticleError::Invalid(
                        "birth snapshot changed the stable birth time",
                    ));
                }
                if subtract_time(death_time(birth, state.lifetime)?, range_start)?.num > 0 {
                    states.push(state);
                }
            }
        }
        for burst in &self.bursts {
            if burst.time.compare(range_end).is_ge()
                || subtract_time(death_time(burst.time, maximum_lifetime)?, range_start)?.num <= 0
            {
                continue;
            }
            for ordinal in 0..burst.count {
                poll_cancel(cancelled, checked)?;
                checked += 1;
                let id = ParticleId {
                    seed: self.seed,
                    emitter_id: self.emitter_id,
                    event_kind: 1,
                    event_id: burst.id,
                    ordinal,
                };
                let state = snapshot(id, burst.time)?;
                if state.birth_time != burst.time {
                    return Err(ParticleError::Invalid(
                        "birth snapshot changed the stable birth time",
                    ));
                }
                if subtract_time(death_time(burst.time, state.lifetime)?, range_start)?.num > 0 {
                    states.push(state);
                }
            }
        }
        states.sort_by(|a, b| {
            a.birth_time
                .compare(b.birth_time)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(states)
    }

    fn initial_position(&self, id: ParticleId) -> [f64; 2] {
        match self.geometry {
            EmitterGeometry::Point { position } => position,
            EmitterGeometry::Box { minimum, maximum } => {
                let x = property_unit(id, 0x706f_7369_7469_6f6e);
                let y = property_unit(id, 0x706f_7369_7469_6f6f);
                [
                    minimum[0] + (maximum[0] - minimum[0]) * x,
                    minimum[1] + (maximum[1] - minimum[1]) * y,
                ]
            }
        }
    }
}

impl ParticleState {
    /// Evaluate analytic motion at exact composition time. A particle is alive
    /// on `[birth_time, birth_time + lifetime)`.
    pub fn sample_at(self, time: Time) -> Result<Option<ParticleSample>, ParticleError> {
        validate_time(time)?;
        validate_time(self.birth_time)?;
        validate_time(self.lifetime)?;
        validate_point(self.initial_position)?;
        if self.lifetime.num <= 0 || self.lifetime.seconds() > MAX_LIFETIME_SECONDS {
            return Err(ParticleError::Invalid("particle lifetime is out of bounds"));
        }
        if !self
            .velocity
            .iter()
            .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE)
        {
            return Err(ParticleError::Invalid(
                "particle velocity is not finite or bounded",
            ));
        }
        if time.compare(self.birth_time).is_lt() {
            return Ok(None);
        }
        let age = subtract_time(time, self.birth_time)?;
        if age.compare(self.lifetime).is_ge() {
            return Ok(None);
        }
        let age_seconds = age.seconds();
        let normalized_age = (age_seconds / self.lifetime.seconds()).clamp(0.0, 1.0);
        let position = [
            self.initial_position[0] + self.velocity[0] * age_seconds,
            self.initial_position[1] + self.velocity[1] * age_seconds,
        ];
        if !position
            .iter()
            .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE)
        {
            return Err(ParticleError::Invalid("particle position overflow"));
        }
        Ok(Some(ParticleSample {
            id: self.id,
            birth_time: self.birth_time,
            age_seconds,
            normalized_age,
            position,
        }))
    }
}

/// Stable property-channel sample in `[0, 1)`. Channel IDs are fixed by the
/// caller; adding a new property does not perturb existing channels.
pub fn property_unit(id: ParticleId, channel: u64) -> f64 {
    let mut state = mix64(id.seed ^ 0xa076_1d64_78bd_642f);
    state = mix64(state ^ id.emitter_id);
    state = mix64(state ^ id.event_id);
    state = mix64(state ^ (u64::from(id.ordinal) << 8) ^ u64::from(id.event_kind));
    state = mix64(state ^ channel);
    (state >> 11) as f64 * (1.0 / ((1u64 << 53) as f64))
}

fn mix64(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// Preserve the rational scheduler for unkeyed rates and tracks whose values
/// are all the same, quantizing animated rates to the historical milli-rate
/// precision used by `Rate` construction.
fn constant_rate(stream: &ContinuousEmission) -> Result<Option<Rate>, ParticleError> {
    let Some(first) = stream.rate_curve.first() else {
        return Ok(Some(stream.rate));
    };
    if stream.rate_curve.iter().all(|key| key.rate == first.rate) {
        let milli_rate = (first.rate * 1000.0).round();
        if !milli_rate.is_finite() || !(1.0..=1_000_000.0).contains(&milli_rate) {
            return Err(ParticleError::Invalid("particle rate is out of bounds"));
        }
        return Ok(Some(Rate::new(milli_rate as u32, 1000)?));
    }
    Ok(None)
}

fn continuous_birth_count(stream: &ContinuousEmission) -> Result<usize, ParticleError> {
    validate_range(stream.start, stream.end)?;
    if constant_rate(stream)?.is_none() {
        return count_curve_events(stream, stream.end, false);
    }
    let rate = constant_rate(stream)?.unwrap();
    let duration = subtract_time(stream.end, stream.start)?;
    let numerator = i128::from(duration.num)
        .checked_mul(i128::from(rate.numerator))
        .ok_or(ParticleError::TimeOverflow)?;
    let denominator = i128::from(duration.den)
        .checked_mul(i128::from(rate.denominator))
        .ok_or(ParticleError::TimeOverflow)?;
    let count = ceil_div(numerator, denominator)?;
    usize::try_from(count).map_err(|_| ParticleError::LimitExceeded)
}

fn births_through(stream: &ContinuousEmission, query: Time) -> Result<usize, ParticleError> {
    if query.compare(stream.start).is_lt() {
        return Ok(0);
    }
    let total = continuous_birth_count(stream)?;
    if total == 0 {
        return Ok(0);
    }
    if constant_rate(stream)?.is_none() {
        let at = if query.compare(stream.end).is_ge() {
            stream.end
        } else {
            query
        };
        if query.compare(stream.end).is_ge() {
            return Ok(total);
        }
        return Ok(count_curve_events(stream, at, true)?.min(total));
    }
    let elapsed = if query.compare(stream.end).is_ge() {
        subtract_time(stream.end, stream.start)?
    } else {
        subtract_time(query, stream.start)?
    };
    let rate = constant_rate(stream)?.unwrap();
    let numerator = i128::from(elapsed.num)
        .checked_mul(i128::from(rate.numerator))
        .ok_or(ParticleError::TimeOverflow)?;
    let denominator = i128::from(elapsed.den)
        .checked_mul(i128::from(rate.denominator))
        .ok_or(ParticleError::TimeOverflow)?;
    let count = floor_div(numerator, denominator)?
        .checked_add(1)
        .ok_or(ParticleError::TimeOverflow)?;
    Ok(usize::try_from(count)
        .map_err(|_| ParticleError::LimitExceeded)?
        .min(total))
}

/// Return the first authored ordinal whose birth is strictly later than the
/// cutoff. Particles die at `birth + lifetime`, so a birth on the cutoff is
/// already dead at the query time.
fn first_birth_after(stream: &ContinuousEmission, cutoff: Time) -> Result<usize, ParticleError> {
    if cutoff.compare(stream.start).is_lt() {
        return Ok(0);
    }
    let total = continuous_birth_count(stream)?;
    if cutoff.compare(stream.end).is_ge() {
        return Ok(total);
    }
    if constant_rate(stream)?.is_none() {
        return Ok(count_curve_events(stream, cutoff, true)?.min(total));
    }
    let elapsed = subtract_time(cutoff, stream.start)?;
    // Birth n is start + n * rate.denominator / rate.numerator, so the
    // elapsed birth ordinal is elapsed * rate.numerator / rate.denominator.
    let rate = constant_rate(stream)?.unwrap();
    let numerator = i128::from(elapsed.num)
        .checked_mul(i128::from(rate.numerator))
        .ok_or(ParticleError::TimeOverflow)?;
    let denominator = i128::from(elapsed.den)
        .checked_mul(i128::from(rate.denominator))
        .ok_or(ParticleError::TimeOverflow)?;
    let first = floor_div(numerator, denominator)?
        .checked_add(1)
        .ok_or(ParticleError::TimeOverflow)?;
    usize::try_from(first)
        .map(|ordinal| ordinal.min(total))
        .map_err(|_| ParticleError::LimitExceeded)
}

fn births_before(stream: &ContinuousEmission, query: Time) -> Result<usize, ParticleError> {
    if query.compare(stream.start).is_le() {
        return Ok(0);
    }
    let total = continuous_birth_count(stream)?;
    if query.compare(stream.end).is_ge() {
        return Ok(total);
    }
    if constant_rate(stream)?.is_none() {
        return Ok(count_curve_events(stream, query, false)?.min(total));
    }
    let elapsed = subtract_time(query, stream.start)?;
    let rate = constant_rate(stream)?.unwrap();
    let numerator = i128::from(elapsed.num)
        .checked_mul(i128::from(rate.numerator))
        .ok_or(ParticleError::TimeOverflow)?;
    let denominator = i128::from(elapsed.den)
        .checked_mul(i128::from(rate.denominator))
        .ok_or(ParticleError::TimeOverflow)?;
    usize::try_from(ceil_div(numerator, denominator)?)
        .map(|count| count.min(total))
        .map_err(|_| ParticleError::LimitExceeded)
}

fn death_time(birth: Time, lifetime: Time) -> Result<Time, ParticleError> {
    let numerator = i128::from(birth.num)
        .checked_mul(i128::from(lifetime.den))
        .and_then(|value| {
            i128::from(lifetime.num)
                .checked_mul(i128::from(birth.den))
                .and_then(|life| value.checked_add(life))
        })
        .ok_or(ParticleError::TimeOverflow)?;
    let denominator = i128::from(birth.den)
        .checked_mul(i128::from(lifetime.den))
        .ok_or(ParticleError::TimeOverflow)?;
    Time::wide(numerator, denominator).map_err(|_| ParticleError::TimeOverflow)
}

fn continuous_birth_time(stream: &ContinuousEmission, ordinal: u64) -> Result<Time, ParticleError> {
    if constant_rate(stream)?.is_none() {
        return integrated_birth_time(stream, ordinal);
    }
    let rate = constant_rate(stream)?.unwrap();
    let rate_numerator = i128::from(rate.numerator);
    let rate_denominator = i128::from(rate.denominator);
    let numerator = i128::from(stream.start.num)
        .checked_mul(rate_numerator)
        .and_then(|value| {
            i128::from(ordinal)
                .checked_mul(rate_denominator)?
                .checked_mul(i128::from(stream.start.den))?
                .checked_add(value)
        })
        .ok_or(ParticleError::TimeOverflow)?;
    let denominator = i128::from(stream.start.den)
        .checked_mul(rate_numerator)
        .ok_or(ParticleError::TimeOverflow)?;
    crate::document::Time::wide(numerator, denominator).map_err(|_| ParticleError::TimeOverflow)
}

const BIRTH_TIME_DENOMINATOR: i128 = 1_000_000;

fn count_to_usize(count: f64) -> Result<usize, ParticleError> {
    if !count.is_finite() || count < 0.0 || count > usize::MAX as f64 {
        return Err(ParticleError::LimitExceeded);
    }
    Ok(count as usize)
}

fn validate_rate_curve(stream: &ContinuousEmission) -> Result<(), ParticleError> {
    let mut previous = None;
    for key in &stream.rate_curve {
        validate_time(key.time)?;
        if !key.rate.is_finite() || !(0.001..=1000.0).contains(&key.rate) {
            return Err(ParticleError::Invalid("particle rate is out of bounds"));
        }
        if previous.is_some_and(|time: Time| time.compare(key.time).is_ge()) {
            return Err(ParticleError::Invalid(
                "particle rate key times must be strictly increasing",
            ));
        }
        previous = Some(key.time);
    }
    Ok(())
}

fn rate_at(stream: &ContinuousEmission, seconds: f64) -> f64 {
    let keys = &stream.rate_curve;
    if keys.is_empty() {
        return stream.rate.numerator as f64 / stream.rate.denominator as f64;
    }
    if seconds <= keys[0].time.seconds() {
        return keys[0].rate;
    }
    for pair in keys.windows(2) {
        let left_time = pair[0].time.seconds();
        let right_time = pair[1].time.seconds();
        if seconds <= right_time {
            return match stream.rate_interpolation {
                RateInterpolation::Hold => pair[0].rate,
                RateInterpolation::Linear => {
                    let u = (seconds - left_time) / (right_time - left_time);
                    pair[0].rate + (pair[1].rate - pair[0].rate) * u
                }
            };
        }
    }
    keys.last().unwrap().rate
}

/// Integrate the validated positive, piecewise-linear/constant rate curve.
/// Splitting at authored keys makes this independent of query/frame stepping.
fn emission_area(
    stream: &ContinuousEmission,
    start: Time,
    end: Time,
) -> Result<f64, ParticleError> {
    if end.compare(start).is_le() {
        return Ok(0.0);
    }
    if let Some(rate) = constant_rate(stream)? {
        let duration = subtract_time(end, start)?;
        let area = duration.seconds() * rate.numerator as f64 / rate.denominator as f64;
        return area
            .is_finite()
            .then_some(area)
            .ok_or(ParticleError::TimeOverflow);
    }
    let a = start.seconds();
    let b = end.seconds();
    let mut cuts = Vec::with_capacity(stream.rate_curve.len() + 2);
    cuts.push(a);
    cuts.extend(
        stream
            .rate_curve
            .iter()
            .map(|key| key.time.seconds())
            .filter(|time| *time > a && *time < b),
    );
    cuts.push(b);
    cuts.sort_by(f64::total_cmp);
    let mut area = 0.0;
    for span in cuts.windows(2) {
        let (left, right) = (span[0], span[1]);
        let dt = right - left;
        let contribution = match stream.rate_interpolation {
            RateInterpolation::Hold => dt * rate_at(stream, (left + right) * 0.5),
            RateInterpolation::Linear => {
                dt * (rate_at(stream, left) + rate_at(stream, right)) * 0.5
            }
        };
        area += contribution;
        if !area.is_finite() {
            return Err(ParticleError::TimeOverflow);
        }
    }
    Ok(area.max(0.0))
}

fn integrated_birth_time(stream: &ContinuousEmission, ordinal: u64) -> Result<Time, ParticleError> {
    if ordinal == 0 {
        return Ok(stream.start);
    }
    let target = ordinal as f64;
    let total = emission_area(stream, stream.start, stream.end)?;
    if target > total {
        return Ok(stream.end);
    }
    for key in &stream.rate_curve {
        if key.time.compare(stream.start).is_gt() && key.time.compare(stream.end).is_lt() {
            let at_key = emission_area(stream, stream.start, key.time)?;
            if (at_key - target).abs() <= floating_tolerance(at_key.max(target)) {
                return Ok(key.time);
            }
        }
    }
    let mut cuts = Vec::with_capacity(stream.rate_curve.len() + 2);
    cuts.push(stream.start);
    cuts.extend(stream.rate_curve.iter().filter_map(|key| {
        (key.time.compare(stream.start).is_gt() && key.time.compare(stream.end).is_lt())
            .then_some(key.time)
    }));
    cuts.push(stream.end);
    let mut cumulative = 0.0;
    let mut crossing_seconds = None;
    for pair in cuts.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        let (rate_left, rate_right) = rate_segment_bounds(stream, left, right);
        let dt = right.seconds() - left.seconds();
        let segment_area = match stream.rate_interpolation {
            RateInterpolation::Hold => dt * rate_left,
            RateInterpolation::Linear => dt * (rate_left + rate_right) * 0.5,
        };
        let end_area = cumulative + segment_area;
        if (end_area - target).abs() <= floating_tolerance(end_area.max(target)) {
            crossing_seconds = Some(right.seconds());
            break;
        }
        if target < end_area {
            let local = (target - cumulative).max(0.0);
            let offset = match stream.rate_interpolation {
                RateInterpolation::Hold => local / rate_left,
                RateInterpolation::Linear => {
                    let slope = (rate_right - rate_left) / dt;
                    let discriminant = (rate_left * rate_left + 2.0 * slope * local).max(0.0);
                    2.0 * local / (rate_left + discriminant.sqrt())
                }
            };
            crossing_seconds = Some(left.seconds() + offset.clamp(0.0, dt));
            break;
        }
        cumulative = end_area;
    }
    let seconds = crossing_seconds.unwrap_or(stream.end.seconds());
    // Round upward so a returned birth time never precedes its integrated
    // ordinal crossing; all bounds are evaluated against this serialized time.
    let scaled = (seconds * BIRTH_TIME_DENOMINATOR as f64).ceil();
    if !scaled.is_finite() || scaled < 0.0 || scaled > i64::MAX as f64 {
        return Err(ParticleError::TimeOverflow);
    }
    Time::wide(scaled as i128, BIRTH_TIME_DENOMINATOR).map_err(|_| ParticleError::TimeOverflow)
}

fn rate_segment_bounds(stream: &ContinuousEmission, start: Time, end: Time) -> (f64, f64) {
    let a = start.seconds();
    let b = end.seconds();
    let midpoint = a + (b - a) * 0.5;
    let keys = &stream.rate_curve;
    if midpoint <= keys[0].time.seconds() {
        return (keys[0].rate, keys[0].rate);
    }
    for pair in keys.windows(2) {
        let left = pair[0].time.seconds();
        let right = pair[1].time.seconds();
        if midpoint <= right {
            if stream.rate_interpolation == RateInterpolation::Hold {
                return (pair[0].rate, pair[0].rate);
            }
            let evaluate = |time: f64| {
                let u = (time - left) / (right - left);
                pair[0].rate + (pair[1].rate - pair[0].rate) * u
            };
            return (evaluate(a), evaluate(b));
        }
    }
    let last = keys.last().unwrap().rate;
    (last, last)
}

fn floating_tolerance(value: f64) -> f64 {
    8.0 * f64::EPSILON * value.abs().max(1.0)
}

/// Count crossings by comparing their serialized event times with the query
/// boundary. This avoids an area epsilon that can erase tiny positive areas or
/// move a crossing across a boundary.
fn count_curve_events(
    stream: &ContinuousEmission,
    boundary: Time,
    inclusive: bool,
) -> Result<usize, ParticleError> {
    if boundary.compare(stream.start).is_lt() {
        return Ok(0);
    }
    let area = emission_area(stream, stream.start, stream.end)?;
    let upper = count_to_usize(area.ceil())?
        .checked_add(1)
        .ok_or(ParticleError::LimitExceeded)?;
    let qualifies = |ordinal: usize| -> Result<bool, ParticleError> {
        let event = continuous_birth_time(stream, ordinal as u64)?;
        Ok(if inclusive {
            event.compare(boundary).is_le()
        } else {
            event.compare(boundary).is_lt()
        })
    };
    let (mut low, mut high) = (0usize, upper);
    while low < high {
        let mid = low + (high - low) / 2;
        if qualifies(mid)? {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    Ok(low)
}

fn validate_range(start: Time, end: Time) -> Result<(), ParticleError> {
    validate_time(start)?;
    validate_time(end)?;
    if start.num < 0 || end.num < 0 || start.compare(end).is_ge() {
        return Err(ParticleError::Invalid(
            "emission range must be nonnegative and nonempty",
        ));
    }
    Ok(())
}

fn validate_time(time: Time) -> Result<(), ParticleError> {
    if time.den <= 0
        || time.num < 0
        || !time.seconds().is_finite()
        || time.seconds() > MAX_TIME_SECONDS
    {
        return Err(ParticleError::Invalid("particle time is out of bounds"));
    }
    crate::document::Time::new(time.num, time.den).map_err(|_| ParticleError::TimeOverflow)?;
    Ok(())
}

fn validate_point(point: [f64; 2]) -> Result<(), ParticleError> {
    if !point
        .iter()
        .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE)
    {
        return Err(ParticleError::Invalid(
            "emitter geometry is not finite or bounded",
        ));
    }
    Ok(())
}

fn subtract_time(end: Time, start: Time) -> Result<Time, ParticleError> {
    let numerator = i128::from(end.num)
        .checked_mul(i128::from(start.den))
        .and_then(|a| {
            i128::from(start.num)
                .checked_mul(i128::from(end.den))
                .and_then(|b| a.checked_sub(b))
        })
        .ok_or(ParticleError::TimeOverflow)?;
    let denominator = i128::from(end.den)
        .checked_mul(i128::from(start.den))
        .ok_or(ParticleError::TimeOverflow)?;
    crate::document::Time::wide(numerator, denominator).map_err(|_| ParticleError::TimeOverflow)
}

fn ceil_div(numerator: i128, denominator: i128) -> Result<i128, ParticleError> {
    if numerator < 0 || denominator <= 0 {
        return Err(ParticleError::Invalid("invalid particle count arithmetic"));
    }
    numerator
        .checked_add(denominator - 1)
        .map(|value| value / denominator)
        .ok_or(ParticleError::TimeOverflow)
}

fn floor_div(numerator: i128, denominator: i128) -> Result<i128, ParticleError> {
    if numerator < 0 || denominator <= 0 {
        return Err(ParticleError::Invalid("invalid particle count arithmetic"));
    }
    Ok(numerator / denominator)
}

fn is_cancelled(cancelled: Option<&AtomicBool>) -> bool {
    cancelled.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

fn poll_cancel(cancelled: Option<&AtomicBool>, ordinal: usize) -> Result<(), ParticleError> {
    if ordinal.is_multiple_of(CANCEL_POLL_INTERVAL) && is_cancelled(cancelled) {
        Err(ParticleError::Cancelled)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(numerator: i64, denominator: i64) -> Time {
        Time::new(numerator, denominator).unwrap()
    }

    fn system() -> ParticleSystem {
        ParticleSystem {
            seed: 17,
            emitter_id: 4,
            geometry: EmitterGeometry::Point {
                position: [10.0, 20.0],
            },
            velocity: [2.0, -4.0],
            lifetime: time(2, 1),
            continuous: Some(ContinuousEmission {
                id: 8,
                rate: Rate::new(2, 1).unwrap(),
                rate_curve: Vec::new(),
                rate_interpolation: crate::particle_core::RateInterpolation::Linear,
                start: time(1, 2),
                end: time(5, 2),
            }),
            bursts: vec![Burst {
                id: 9,
                time: time(1, 1),
                count: 2,
            }],
        }
    }

    #[test]
    fn continuous_and_burst_boundaries_are_exact_and_half_open() {
        let effect = system();
        let at_start = effect.sample_at(time(1, 2), None).unwrap();
        assert_eq!(at_start.births_considered, 1);
        assert_eq!(at_start.particles.len(), 1);

        let at_burst = effect.sample_at(time(1, 1), None).unwrap();
        assert_eq!(at_burst.births_considered, 4);
        assert_eq!(at_burst.particles.len(), 4);
        assert_eq!(
            at_burst
                .particles
                .iter()
                .filter(|p| p.birth_time == time(1, 1))
                .count(),
            3
        );

        let at_end = effect.sample_at(time(5, 2), None).unwrap();
        assert_eq!(at_end.births_considered, 5);
        assert!(at_end
            .particles
            .iter()
            .all(|particle| particle.birth_time.compare(time(5, 2)).is_lt()));
    }

    #[test]
    fn late_queries_visit_only_live_ordinals_and_keep_global_identity() {
        let mut effect = system();
        effect.lifetime = time(1, 1000);
        effect.continuous = Some(ContinuousEmission {
            id: 8,
            rate: Rate::new(1000, 1).unwrap(),
            rate_curve: Vec::new(),
            rate_interpolation: crate::particle_core::RateInterpolation::Linear,
            start: time(0, 1),
            end: time(201, 1),
        });
        effect.bursts.clear();

        let frame = effect.sample_at(time(200, 1), None).unwrap();
        assert_eq!(frame.births_considered, 1);
        assert_eq!(frame.particles.len(), 1);
        assert_eq!(frame.particles[0].id.ordinal, 200_000);
        assert_eq!(frame.particles[0].birth_time, time(200, 1));
    }

    #[test]
    fn fractional_rate_lifetime_boundaries_are_rational_and_end_is_exclusive() {
        let mut effect = system();
        effect.lifetime = time(1, 2);
        effect.continuous = Some(ContinuousEmission {
            id: 8,
            rate: Rate::new(3, 2).unwrap(),
            rate_curve: Vec::new(),
            rate_interpolation: crate::particle_core::RateInterpolation::Linear,
            start: time(0, 1),
            end: time(4, 3),
        });
        effect.bursts.clear();

        // Scheduled births are at 0 and 2/3; the next at 4/3 is exactly at
        // the exclusive end and must never be emitted. At t=1, birth 2/3 is
        // live while birth 0 is exactly at the death boundary and excluded.
        let at_one = effect.sample_at(time(1, 1), None).unwrap();
        assert_eq!(at_one.particles.len(), 1);
        assert_eq!(at_one.particles[0].id.ordinal, 1);
        effect.lifetime = time(1, 1);
        let at_end = effect.sample_at(time(4, 3), None).unwrap();
        assert!(at_end.particles.iter().all(|p| p.id.ordinal != 2));
    }

    #[test]
    fn dead_bursts_do_not_consume_live_query_budget() {
        let mut effect = system();
        effect.continuous = None;
        effect.lifetime = time(1, 1);
        effect.bursts = vec![
            Burst {
                id: 9,
                time: time(0, 1),
                count: MAX_BIRTHS_PER_QUERY as u32,
            },
            Burst {
                id: 10,
                time: time(10, 1),
                count: 1,
            },
        ];
        let frame = effect.sample_at(time(10, 1), None).unwrap();
        assert_eq!(frame.births_considered, 1);
        assert_eq!(frame.particles[0].id.event_id, 10);
    }

    #[test]
    fn range_birth_state_union_is_unique_and_uses_half_open_boundaries() {
        let mut effect = system();
        effect.continuous = Some(ContinuousEmission {
            id: 8,
            rate: Rate::new(2, 1).unwrap(),
            rate_curve: Vec::new(),
            rate_interpolation: crate::particle_core::RateInterpolation::Linear,
            start: time(0, 1),
            end: time(3, 1),
        });
        effect.bursts = vec![Burst {
            id: 9,
            time: time(1, 1),
            count: 2,
        }];
        effect.lifetime = time(1, 1);
        let states = effect
            .birth_states_in_range(time(1, 1), time(2, 1), None)
            .unwrap();
        let identities: std::collections::BTreeSet<_> =
            states.iter().map(|state| state.id).collect();
        assert_eq!(identities.len(), states.len());
        assert!(states
            .iter()
            .all(|state| state.birth_time.compare(time(2, 1)).is_lt()));
        assert!(states.iter().all(|state| {
            let dead = death_time(state.birth_time, state.lifetime).unwrap();
            dead.compare(time(1, 1)).is_gt()
        }));
        assert_eq!(
            states
                .iter()
                .filter(|state| state.id.event_kind == 1)
                .count(),
            2
        );
    }

    #[test]
    fn lifetime_is_inclusive_at_birth_and_exclusive_at_death() {
        let mut effect = system();
        effect.continuous = None;
        effect.bursts = vec![Burst {
            id: 1,
            time: time(1, 1),
            count: 1,
        }];
        assert_eq!(
            effect.sample_at(time(1, 1), None).unwrap().particles.len(),
            1
        );
        assert_eq!(
            effect.sample_at(time(3, 1), None).unwrap().particles.len(),
            0
        );
    }

    #[test]
    fn motion_uses_seconds_and_does_not_depend_on_frame_rate() {
        let mut effect = system();
        effect.continuous = None;
        effect.bursts = vec![Burst {
            id: 1,
            time: time(0, 1),
            count: 1,
        }];
        let at_24fps = effect.sample_at(time(12, 24), None).unwrap();
        let at_30fps = effect.sample_at(time(15, 30), None).unwrap();
        assert_eq!(at_24fps, at_30fps);
        let sample = at_24fps.particles[0]
            .sample_at(time(1, 2))
            .unwrap()
            .unwrap();
        assert_eq!(sample.position, [11.0, 18.0]);
    }

    #[test]
    fn out_of_order_queries_and_property_channels_are_stable() {
        let effect = system();
        let later_first = effect.sample_at(time(2, 1), None).unwrap();
        let earlier = effect.sample_at(time(1, 1), None).unwrap();
        let later_again = effect.sample_at(time(2, 1), None).unwrap();
        assert_eq!(later_first, later_again);
        let initial = earlier.particles.first().unwrap();
        assert_eq!(
            property_unit(initial.id, 33),
            property_unit(earlier.particles.first().unwrap().id, 33)
        );
        assert_ne!(property_unit(initial.id, 33), property_unit(initial.id, 34));
        let mut changed_seed = effect.clone();
        changed_seed.seed += 1;
        assert_ne!(
            property_unit(initial.id, 33),
            property_unit(
                changed_seed.sample_at(time(1, 1), None).unwrap().particles[0].id,
                33
            )
        );
    }

    #[test]
    fn box_births_stay_inside_bounds_and_point_births_are_exact() {
        let mut effect = system();
        effect.continuous = None;
        effect.geometry = EmitterGeometry::Box {
            minimum: [-2.0, 3.0],
            maximum: [7.0, 9.0],
        };
        effect.bursts = vec![Burst {
            id: 7,
            time: time(0, 1),
            count: 64,
        }];
        let frame = effect.sample_at(time(0, 1), None).unwrap();
        for state in frame.particles {
            assert!((-2.0..=7.0).contains(&state.initial_position[0]));
            assert!((3.0..=9.0).contains(&state.initial_position[1]));
        }
        effect.geometry = EmitterGeometry::Point {
            position: [5.0, -8.0],
        };
        assert!(effect
            .sample_at(time(0, 1), None)
            .unwrap()
            .particles
            .iter()
            .all(|state| state.initial_position == [5.0, -8.0]));
    }

    #[test]
    fn fractional_rate_has_exact_start_and_end_counts() {
        let mut effect = system();
        effect.bursts.clear();
        effect.continuous = Some(ContinuousEmission {
            id: 3,
            rate: Rate::new(5, 2).unwrap(),
            rate_curve: Vec::new(),
            rate_interpolation: crate::particle_core::RateInterpolation::Linear,
            start: time(0, 1),
            end: time(1, 1),
        });
        assert_eq!(
            effect
                .sample_at(time(0, 1), None)
                .unwrap()
                .births_considered,
            1
        );
        assert_eq!(
            effect
                .sample_at(time(2, 5), None)
                .unwrap()
                .births_considered,
            2
        );
        assert_eq!(
            effect
                .sample_at(time(1, 1), None)
                .unwrap()
                .births_considered,
            3
        );
    }

    fn scheduled_system(interpolation: RateInterpolation) -> ParticleSystem {
        let mut system = system();
        system.bursts.clear();
        system.continuous = Some(ContinuousEmission {
            id: 8,
            rate: Rate::new(2, 1).unwrap(),
            rate_curve: vec![
                RateKey {
                    time: time(0, 1),
                    rate: 2.0,
                },
                RateKey {
                    time: time(1, 1),
                    rate: 4.0,
                },
                RateKey {
                    time: time(2, 1),
                    rate: 4.0,
                },
            ],
            rate_interpolation: interpolation,
            start: time(0, 1),
            end: time(2, 1),
        });
        system
    }

    #[test]
    fn piecewise_linear_rate_integral_has_stable_ordinals_at_boundaries_and_random_seeks() {
        let system = scheduled_system(RateInterpolation::Linear);
        system.validate().unwrap();
        let crossing = continuous_birth_time(system.continuous.as_ref().unwrap(), 2).unwrap();
        assert!((crossing.seconds() - (3.0f64.sqrt() - 1.0)).abs() <= 1.0e-6);
        assert!(
            emission_area(system.continuous.as_ref().unwrap(), time(0, 1), crossing).unwrap()
                >= 2.0
        );
        let crossing_at_key =
            continuous_birth_time(system.continuous.as_ref().unwrap(), 3).unwrap();
        assert_eq!(crossing_at_key, time(1, 1));
        assert_eq!(
            system
                .scheduled_birth_count(ParticleId {
                    seed: system.seed,
                    emitter_id: system.emitter_id,
                    event_kind: 0,
                    event_id: 8,
                    ordinal: 0,
                })
                .unwrap(),
            7
        );

        let queries = [time(2, 1), time(1, 2), time(1, 1), time(0, 1)];
        let results: Vec<_> = queries
            .iter()
            .map(|query| system.sample_at(*query, None).unwrap())
            .collect();
        let repeated: Vec<_> = queries
            .iter()
            .rev()
            .map(|query| system.sample_at(*query, None).unwrap())
            .collect();
        for (left, right) in results.iter().zip(repeated.iter().rev()) {
            assert_eq!(left.particles, right.particles);
        }
        let at_key = system.sample_at(time(1, 1), None).unwrap();
        assert!(at_key
            .particles
            .iter()
            .any(|particle| { particle.id.ordinal == 3 && particle.birth_time == time(1, 1) }));

        let baked = system
            .birth_states_in_range(time(0, 1), time(2, 1), None)
            .unwrap();
        assert_eq!(baked.len(), 7);
        assert!(results[0]
            .particles
            .iter()
            .all(|particle| baked.contains(particle)));
        assert_eq!(baked[0].id.ordinal, 0); // Alive during the range, dead at its exclusive end.
    }

    #[test]
    fn hold_rate_integrates_constant_segments_and_unkeyed_schedule_stays_exact() {
        let hold = scheduled_system(RateInterpolation::Hold);
        let at_boundary = hold.sample_at(time(1, 1), None).unwrap();
        assert_eq!(at_boundary.births_considered, 3);
        assert_eq!(
            continuous_birth_time(hold.continuous.as_ref().unwrap(), 2).unwrap(),
            time(1, 1)
        );

        let mut legacy = system();
        legacy.bursts.clear();
        let stream = legacy.continuous.as_mut().unwrap();
        stream.start = time(0, 1);
        stream.end = time(2, 1);
        stream.rate = Rate::new(2, 1).unwrap();
        stream.rate_curve.clear();
        assert_eq!(continuous_birth_time(stream, 0).unwrap(), time(0, 1));
        assert_eq!(continuous_birth_time(stream, 1).unwrap(), time(1, 2));
        assert_eq!(continuous_birth_time(stream, 2).unwrap(), time(1, 1));
        assert_eq!(
            legacy
                .sample_at(time(1, 1), None)
                .unwrap()
                .births_considered,
            3
        );
    }

    #[test]
    fn tiny_positive_curve_area_keeps_the_start_birth() {
        let mut system = system();
        system.bursts.clear();
        system.continuous = Some(ContinuousEmission {
            id: 8,
            rate: Rate::new(1, 1000).unwrap(),
            rate_curve: vec![
                RateKey {
                    time: time(0, 1),
                    rate: 0.001,
                },
                RateKey {
                    time: time(1, 1_000_000),
                    rate: 0.001,
                },
            ],
            rate_interpolation: RateInterpolation::Linear,
            start: time(0, 1),
            end: time(1, 1_000_000),
        });
        system.validate().unwrap();
        assert_eq!(
            continuous_birth_count(system.continuous.as_ref().unwrap()).unwrap(),
            1
        );
        assert_eq!(
            system
                .sample_at(time(0, 1), None)
                .unwrap()
                .births_considered,
            1
        );
        assert_eq!(
            system
                .birth_states_in_range(time(0, 1), time(1, 1_000_000), None)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn curve_crossing_before_at_after_and_window_bake_share_serialized_boundary() {
        let system = scheduled_system(RateInterpolation::Linear);
        let stream = system.continuous.as_ref().unwrap();
        let crossing = continuous_birth_time(stream, 2).unwrap();
        let before = time(732_050, 1_000_000);
        let after = time(732_052, 1_000_000);
        assert!(before.compare(crossing).is_lt());
        assert!(after.compare(crossing).is_gt());
        assert_eq!(births_through(stream, before).unwrap(), 2);
        assert_eq!(births_through(stream, crossing).unwrap(), 3);
        assert_eq!(births_through(stream, after).unwrap(), 3);
        assert_eq!(births_before(stream, crossing).unwrap(), 2);
        assert_eq!(first_birth_after(stream, crossing).unwrap(), 3);
        let sample = system.sample_at(crossing, None).unwrap();
        assert!(sample
            .particles
            .iter()
            .any(|particle| particle.id.ordinal == 2 && particle.birth_time == crossing));
        let baked = system
            .birth_states_in_range(time(0, 1), after, None)
            .unwrap();
        assert!(baked
            .iter()
            .any(|particle| particle.id.ordinal == 2 && particle.birth_time == crossing));
        let excludes_end = system
            .birth_states_in_range(time(0, 1), crossing, None)
            .unwrap();
        assert!(!excludes_end.iter().any(|particle| particle.id.ordinal == 2));
    }

    #[test]
    fn quantized_birth_clock_keeps_near_cutoff_particles_alive_in_sample_and_bake() {
        let mut system = system();
        system.bursts.clear();
        system.lifetime = time(1, 1);
        system.continuous = Some(ContinuousEmission {
            id: 8,
            rate: Rate::new(600, 1).unwrap(),
            rate_curve: vec![
                RateKey {
                    time: time(0, 1),
                    rate: 600.0,
                },
                RateKey {
                    time: time(1, 1),
                    rate: 600.0,
                },
                RateKey {
                    time: time(2, 1),
                    rate: 700.0,
                },
            ],
            rate_interpolation: RateInterpolation::Linear,
            start: time(0, 1),
            end: time(2, 1),
        });
        let stored_birth = continuous_birth_time(system.continuous.as_ref().unwrap(), 1).unwrap();
        assert_eq!(stored_birth, time(1667, 1_000_000));
        let query = time(1_001_666_999, 1_000_000_000);
        let sample = system.sample_at(query, None).unwrap();
        assert!(sample
            .particles
            .iter()
            .any(|particle| particle.id.ordinal == 1 && particle.birth_time == stored_birth));
        let bake = system
            .birth_states_in_range_with_snapshots(
                query,
                time(1_001_667_001, 1_000_000_000),
                system.lifetime,
                None,
                |id, birth| Ok(system.state_for_birth(id, birth)),
            )
            .unwrap();
        assert!(bake
            .iter()
            .any(|particle| particle.id.ordinal == 1 && particle.birth_time == stored_birth));
    }

    #[test]
    fn keyed_count_respects_integer_area_on_each_side_without_epsilon() {
        let mut system = scheduled_system(RateInterpolation::Linear);
        let stream = system.continuous.as_mut().unwrap();
        // The 2-second rate curve has area 7. A tiny extra tail adds ordinal 7.
        stream.end = time(20_000_000_001, 10_000_000_000);
        assert_eq!(continuous_birth_count(stream).unwrap(), 8);
        assert_eq!(births_before(stream, stream.end).unwrap(), 8);

        let mut exact = scheduled_system(RateInterpolation::Linear);
        let exact_stream = exact.continuous.as_mut().unwrap();
        exact_stream.end = time(2, 1);
        assert_eq!(continuous_birth_count(exact_stream).unwrap(), 7);
        assert_eq!(
            continuous_birth_time(exact_stream, 7).unwrap(),
            exact_stream.end
        );

        exact_stream.end = time(19_999_999_999, 10_000_000_000);
        assert_eq!(continuous_birth_count(exact_stream).unwrap(), 7);
        exact_stream.end = time(20_000_000_001, 10_000_000_000);
        assert_eq!(continuous_birth_count(exact_stream).unwrap(), 8);
    }

    #[test]
    fn identical_keyed_rate_uses_legacy_constant_rate_birth_times() {
        let mut keyed = system();
        keyed.bursts.clear();
        let constant = ContinuousEmission {
            id: 8,
            rate: Rate::new(600, 1).unwrap(),
            rate_curve: Vec::new(),
            rate_interpolation: RateInterpolation::Linear,
            start: time(0, 1),
            end: time(1, 1),
        };
        keyed.continuous = Some(constant.clone());
        let exact = (0..600)
            .map(|ordinal| continuous_birth_time(&constant, ordinal).unwrap())
            .collect::<Vec<_>>();
        let mut same_keyed = constant.clone();
        same_keyed.rate_curve = vec![
            RateKey {
                time: time(0, 1),
                rate: 600.0,
            },
            RateKey {
                time: time(1, 1),
                rate: 600.0,
            },
        ];
        let keyed_times = (0..600)
            .map(|ordinal| continuous_birth_time(&same_keyed, ordinal).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(exact, keyed_times);
    }

    #[test]
    fn invalid_inputs_cancellation_and_budget_are_rejected_without_truncation() {
        let mut invalid = system();
        invalid.geometry = EmitterGeometry::Box {
            minimum: [1.0, 0.0],
            maximum: [0.0, 1.0],
        };
        assert!(invalid.validate().is_err());
        invalid.geometry = EmitterGeometry::Point {
            position: [f64::NAN, 0.0],
        };
        assert!(invalid.validate().is_err());
        assert!(Rate::new(1, 0).is_err());

        let flag = AtomicBool::new(true);
        assert_eq!(
            system().sample_at(time(1, 1), Some(&flag)),
            Err(ParticleError::Cancelled)
        );

        let mut too_many = system();
        too_many.continuous = Some(ContinuousEmission {
            id: 1,
            rate: Rate::new(100_000, 1).unwrap(),
            rate_curve: Vec::new(),
            rate_interpolation: crate::particle_core::RateInterpolation::Linear,
            start: time(0, 1),
            end: time(2, 1),
        });
        too_many.bursts.clear();
        assert_eq!(
            too_many.sample_at(time(2, 1), None),
            Err(ParticleError::LimitExceeded)
        );
    }
}
