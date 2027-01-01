use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering},
    Arc, Condvar, Mutex,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Foreground,
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub scope_epoch: u64,
    pub foreground_epoch: u64,
}

/// Two invalidation dimensions: document/render scope and urgent frame demand.
/// Cached playhead movement does not call `new_foreground_demand`, so valid
/// passive cache work remains reusable during cached playback.
#[derive(Clone, Default)]
pub struct Epochs {
    scope: Arc<AtomicU64>,
    foreground: Arc<AtomicU64>,
    preview_jobs: Arc<PreviewJobAdmission>,
}

/// Serializes GPU preview jobs across the Timeline and Node viewer workers.
/// A canceled worker keeps its permit until its renderer actually returns.
#[derive(Default)]
pub struct PreviewJobAdmission {
    occupied: Mutex<bool>,
    available: Condvar,
    active: AtomicUsize,
    peak: AtomicUsize,
}

pub struct PreviewJobPermit(Arc<PreviewJobAdmission>);

impl PreviewJobAdmission {
    fn acquire(self: &Arc<Self>, mut cancelled: impl FnMut() -> bool) -> Option<PreviewJobPermit> {
        let mut occupied = self.occupied.lock().ok()?;
        loop {
            if cancelled() {
                return None;
            }
            if !*occupied {
                *occupied = true;
                let active = self.active.fetch_add(1, Ordering::AcqRel) + 1;
                self.peak.fetch_max(active, Ordering::AcqRel);
                return Some(PreviewJobPermit(self.clone()));
            }
            let (next, _) = self
                .available
                .wait_timeout(occupied, Duration::from_millis(10))
                .ok()?;
            occupied = next;
        }
    }

    #[cfg(test)]
    pub fn active_jobs(&self) -> usize {
        self.active.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub fn peak_jobs(&self) -> usize {
        self.peak.load(Ordering::Acquire)
    }
}

impl Drop for PreviewJobPermit {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::AcqRel);
        if let Ok(mut occupied) = self.0.occupied.lock() {
            *occupied = false;
            self.0.available.notify_one();
        }
    }
}

/// Suppresses implicit Timeline renders while the shared composition viewer
/// displays a selected Node graph or automatically opened node Item. Explicit Timeline playback/cache requests remain
/// eligible, since they represent an active user request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimelineRouteGate {
    suppressed: bool,
    node_graph_view: bool,
}

impl TimelineRouteGate {
    /// Track the actual composition-viewer route independently from whether
    /// explicit Timeline intent currently allows Timeline work.
    pub fn update_node_graph_route(&mut self, node_graph_view: bool) -> bool {
        let left_node_graph_view = self.node_graph_view && !node_graph_view;
        self.node_graph_view = node_graph_view;
        left_node_graph_view
    }

    /// Update the viewer route and invalidate old render work only when the
    /// route newly suppresses implicit Timeline work.
    pub fn update(
        &mut self,
        hidden_timeline_route: bool,
        explicit_timeline_intent: bool,
        epochs: &Epochs,
    ) -> bool {
        let suppress = hidden_timeline_route && !explicit_timeline_intent;
        let entered_suppression = suppress && !self.suppressed;
        if entered_suppression {
            epochs.new_foreground_demand();
        }
        self.suppressed = suppress;
        entered_suppression
    }

    pub fn is_suppressed(self) -> bool {
        self.suppressed
    }
}

impl Epochs {
    pub fn acquire_preview_job(&self, cancelled: impl FnMut() -> bool) -> Option<PreviewJobPermit> {
        self.preview_jobs.acquire(cancelled)
    }

    #[cfg(test)]
    pub fn preview_job_counts(&self) -> (usize, usize) {
        (
            self.preview_jobs.active_jobs(),
            self.preview_jobs.peak_jobs(),
        )
    }

    pub fn new_scope(&self) -> u64 {
        self.foreground.fetch_add(1, Ordering::AcqRel);
        self.scope.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    }

    pub fn new_foreground_demand(&self) -> u64 {
        self.foreground
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    pub fn ticket(&self) -> Ticket {
        Ticket {
            scope_epoch: self.scope.load(Ordering::Acquire),
            foreground_epoch: self.foreground.load(Ordering::Acquire),
        }
    }

    pub fn is_scope_current(&self, ticket: Ticket) -> bool {
        self.scope.load(Ordering::Acquire) == ticket.scope_epoch
    }

    /// Check at renderer scheduling points. Both urgent work and warm work
    /// from an older uncached foreground demand may stop; finished in-scope
    /// output can still be cached even if its demand epoch later changed.
    pub fn is_work_current(&self, ticket: Ticket) -> bool {
        self.is_scope_current(ticket)
            && self.foreground.load(Ordering::Acquire) == ticket.foreground_epoch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::thread;

    #[test]
    fn cached_playhead_does_not_invalidate_warm_work_but_new_demand_does() {
        let epochs = Epochs::default();
        epochs.new_scope();
        let warm = epochs.ticket();
        assert!(epochs.is_work_current(warm));

        // A cache hit advances no epoch, preserving the current warm ticket.
        assert!(epochs.is_work_current(warm));
        epochs.new_foreground_demand();
        assert!(epochs.is_scope_current(warm));
        assert!(!epochs.is_work_current(warm));
    }

    #[test]
    fn scope_change_invalidates_every_kind_of_work() {
        let epochs = Epochs::default();
        epochs.new_scope();
        let foreground = epochs.ticket();
        let background = epochs.ticket();
        epochs.new_scope();
        assert!(!epochs.is_scope_current(foreground));
        assert!(!epochs.is_scope_current(background));
        assert!(!epochs.is_work_current(foreground));
        assert!(!epochs.is_work_current(background));
    }

    #[test]
    fn completed_in_scope_work_remains_cacheable_after_demand_changes() {
        let epochs = Epochs::default();
        epochs.new_scope();
        let completed = epochs.ticket();
        epochs.new_foreground_demand();
        // Scope validation controls caching; demand validation only controls
        // whether continued computation is still worth doing.
        assert!(epochs.is_scope_current(completed));
        assert!(!epochs.is_work_current(completed));
    }

    #[test]
    fn node_route_invalidates_implicit_work_once_and_explicit_timeline_intent_bypasses_gate() {
        let epochs = Epochs::default();
        epochs.new_scope();
        let mut gate = TimelineRouteGate::default();
        let in_flight = epochs.ticket();

        assert!(gate.update(true, false, &epochs));
        assert!(gate.is_suppressed());
        assert!(!epochs.is_work_current(in_flight));
        let suppressed_ticket = epochs.ticket();
        assert!(!gate.update(true, false, &epochs));
        assert_eq!(epochs.ticket(), suppressed_ticket);

        assert!(!gate.update(true, true, &epochs));
        assert!(!gate.is_suppressed());
        assert!(epochs.is_work_current(epochs.ticket()));

        assert!(gate.update(true, false, &epochs));
        assert!(gate.is_suppressed());
        assert!(!gate.update(false, false, &epochs));
        assert!(!gate.is_suppressed());
    }

    #[test]
    fn node_route_exit_is_reported_once_even_when_timeline_intent_keeps_gate_open() {
        let mut gate = TimelineRouteGate::default();
        assert!(!gate.update_node_graph_route(true));
        assert!(!gate.update_node_graph_route(true));
        assert!(gate.update_node_graph_route(false));
        assert!(!gate.update_node_graph_route(false));
    }

    #[test]
    fn preview_job_admission_serializes_workers_and_cancellation_releases_waiters() {
        let epochs = Epochs::default();
        let first = epochs.acquire_preview_job(|| false).unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let worker_epochs = epochs.clone();
        let worker_cancelled = cancelled.clone();
        let waiting = thread::spawn(move || {
            let mut first_check = true;
            worker_epochs.acquire_preview_job(|| {
                if first_check {
                    first_check = false;
                    let _ = entered_tx.send(());
                }
                worker_cancelled.load(Ordering::Acquire)
            })
        });
        entered_rx.recv().unwrap();
        assert_eq!(epochs.preview_job_counts().0, 1);
        cancelled.store(true, Ordering::Release);
        assert!(waiting.join().unwrap().is_none());
        assert_eq!(epochs.preview_job_counts(), (1, 1));
        drop(first);
        assert_eq!(epochs.preview_job_counts().0, 0);

        let second = epochs.acquire_preview_job(|| false).unwrap();
        assert_eq!(epochs.preview_job_counts(), (1, 1));
        drop(second);
        assert_eq!(epochs.preview_job_counts().0, 0);
    }
}
