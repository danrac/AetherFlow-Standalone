//! Opt-in, thread-local host wall-stage instrumentation for native previews.
//! Each stage is inclusive, nested stages overlap. No timings or labels are
//! allocated when capture is off. No pixel operations or GPU waits are added.
use std::{cell::RefCell, collections::BTreeMap, time::Instant};

const MAX_STAGES: usize = 512;
#[derive(Clone, Debug, serde::Serialize)]
pub struct HostStage {
    pub label: String,
    pub calls: u32,
    pub elapsed_ms: f64,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct HostCounter {
    pub label: String,
    pub observations: u32,
    pub sum: u64,
    pub max: u64,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct CaptureReport {
    pub stages: Vec<HostStage>,
    pub counters: Vec<HostCounter>,
}
#[derive(Default)]
struct Recorder {
    stages: BTreeMap<String, (u32, f64)>,
    dropped: u32,
    counts: BTreeMap<String, (u32, u64, u64)>,
    dropped_counts: u32,
}
thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

pub struct CaptureGuard {
    active: bool,
    // Prevent moving a capture to another thread.
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
pub fn begin() -> CaptureGuard {
    let active = RECORDER.with_borrow_mut(|r| {
        if r.is_some() {
            false
        } else {
            *r = Some(Recorder::default());
            true
        }
    });
    CaptureGuard {
        active,
        _thread: std::marker::PhantomData,
    }
}
impl CaptureGuard {
    pub fn finish(self) -> Vec<HostStage> {
        self.finish_report().stages
    }
    pub fn finish_report(mut self) -> CaptureReport {
        if !self.active {
            return CaptureReport::default();
        }
        self.active = false;
        let Some(recorder) = RECORDER.with_borrow_mut(Option::take) else {
            return CaptureReport::default();
        };
        let mut stages = recorder
            .stages
            .into_iter()
            .map(|(label, (calls, elapsed_ms))| HostStage {
                label,
                calls,
                elapsed_ms,
            })
            .collect::<Vec<_>>();
        if recorder.dropped > 0 {
            stages.push(HostStage {
                label: "Additional stage samples dropped (capacity)".into(),
                calls: recorder.dropped,
                elapsed_ms: 0.,
            });
        }
        let mut counters = recorder
            .counts
            .into_iter()
            .map(|(label, (observations, sum, max))| HostCounter {
                label,
                observations,
                sum,
                max,
            })
            .collect::<Vec<_>>();
        if recorder.dropped_counts > 0 {
            counters.push(HostCounter {
                label: "Additional counter observations dropped (capacity)".into(),
                observations: recorder.dropped_counts,
                sum: 0,
                max: 0,
            });
        }
        CaptureReport { stages, counters }
    }
}
impl Drop for CaptureGuard {
    fn drop(&mut self) {
        if self.active {
            RECORDER.with_borrow_mut(|r| {
                *r = None;
            });
        }
    }
}
pub struct Scope {
    timer: Option<(Instant, std::borrow::Cow<'static, str>)>,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
fn scoped(label: impl FnOnce() -> std::borrow::Cow<'static, str>) -> Scope {
    Scope {
        timer: RECORDER
            .with_borrow(|r| r.is_some())
            .then(|| (Instant::now(), label())),
        _thread: std::marker::PhantomData,
    }
}
/// Record a numeric observation; sum counts work across invocations, max is
/// the largest individual observation (not a resident/aggregate live total).
pub fn count(label: &'static str, value: u64) {
    RECORDER.with_borrow_mut(|r| {
        let Some(r) = r.as_mut() else { return };
        if let Some((n, sum, max)) = r.counts.get_mut(label) {
            *n = n.saturating_add(1);
            *sum = sum.saturating_add(value);
            *max = (*max).max(value);
        } else if r.counts.len() < MAX_STAGES {
            r.counts.insert(label.into(), (1, value, value));
        } else {
            r.dropped_counts = r.dropped_counts.saturating_add(1);
        }
    });
}
/// Read a current opt-in capture counter without ending the capture.
    /// Used by controlled diagnostics/cancellation clients; no work when
    /// no capture is active, no changes to counters or rendering policy.
pub fn observed_sum(label:&str)->u64{
    RECORDER.with_borrow(|r|r.as_ref().and_then(|r|r.counts.get(label)).map_or(0,|v|v.1))
}
pub fn scope(label: &'static str) -> Scope {
    scoped(|| std::borrow::Cow::Borrowed(label))
}
pub fn scope_named(label: impl FnOnce() -> String) -> Scope {
    scoped(|| std::borrow::Cow::Owned(label()))
}
impl Drop for Scope {
    fn drop(&mut self) {
        let Some((start, label)) = self.timer.take() else {
            return;
        };
        let elapsed = start.elapsed().as_secs_f64() * 1000.;
        RECORDER.with_borrow_mut(|r| {
            let Some(r) = r.as_mut() else {
                return;
            };
            if let Some((n, total)) = r.stages.get_mut(label.as_ref()) {
                *n = n.saturating_add(1);
                *total += elapsed;
            } else if r.stages.len() < MAX_STAGES {
                r.stages.insert(label.into_owned(), (1, elapsed));
            } else {
                r.dropped = r.dropped.saturating_add(1);
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_capture_does_not_evaluate_labels_and_repeated_scopes_aggregate() {
        drop(scope_named(|| panic!("must not allocate while inactive")));
        let capture = begin();
        for _ in 0..2 {
            let _timed = scope("scene");
            std::hint::black_box(5);
        }
        let nested = begin();
        assert!(nested.finish().is_empty());
        count("triangles", 12);
        count("triangles", 4);
        let report = capture.finish_report();
        let stages = report.stages;
        assert_eq!(report.counters[0].sum, 16);
        assert_eq!(report.counters[0].max, 12);
        assert_eq!(report.counters[0].observations, 2);
        assert_eq!(stages.len(), 1);
        assert_eq!(stages[0].calls, 2);
        assert!(stages[0].elapsed_ms.is_finite() && stages[0].elapsed_ms >= 0.);
        drop(scope_named(|| panic!("disabled after finish")));
    }
}
