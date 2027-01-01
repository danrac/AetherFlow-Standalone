// Native Metal queue slot admission, separate from wgpu resource lifetime.
// A queue created by Adapter::open has an explicit native capacity. Metal's
// commandBuffer can block when all native allocations are live, even before
// commit. Reserve capacity before native allocation; retain the permit until
// native completion or abandoned command-buffer destruction.
//
// External raw queues have unknown capacity and are intentionally not
// covered by this budget. Their existing validation and unsafe contract stay.
use alloc::sync::Arc;
use parking_lot::{Mutex,Condvar};
use core::time::Duration;
use core::sync::atomic::{AtomicUsize,Ordering};
use objc2::runtime::ProtocolObject;
use objc2_metal::MTLCommandBuffer;

#[derive(Clone,Copy,Debug)]
pub(super) enum Kind{Regular,Internal,Present,Idle}

#[derive(Debug,Default)]
struct Counts{live:usize,submitted:usize,peak:usize,software_waits:usize,refusals:usize}
#[derive(Debug)]
pub(super) struct NativeBudget{
    capacity:usize,
    counts:Mutex<Counts>,
    available:Condvar,
    present_rejections:AtomicUsize,
}
impl NativeBudget{
    pub(super) fn new(capacity:usize)->Arc<Self>{
        assert!(capacity>=2);
        Arc::new(Self{capacity,counts:Mutex::new(Counts::default()),available:Condvar::new(),present_rejections:AtomicUsize::new(0)})
    }
    fn limit(&self,kind:Kind)->usize{
        match kind {
            // Reserve native internal wait/signal CBs and one final
            // presentation/idle allocation. Normal work stays unrestricted
            // until near the pre-existing native Metal capacity.
            Kind::Regular=>self.capacity.saturating_sub(8).max(1),
            Kind::Internal=>self.capacity-1,
            Kind::Present|Kind::Idle=>self.capacity,
        }
    }
    pub(super) fn reserve(self:&Arc<Self>,kind:Kind,wait:Duration)->Option<Permit>{
        let limit=self.limit(kind);
        let start=std::time::Instant::now();
        let mut counts=self.counts.lock();
        let mut waited=false;
        while counts.live>=limit{
            // Never wait for unsubmitted work (especially under a core
            // command lock). Native submitted callbacks release independently
            // of Device::poll and core locks, so a short bounded software
            // wait is safe for recoverable occupancy. Present never waits.
            if counts.submitted==0{counts.refusals=counts.refusals.saturating_add(1);return None;}
            let remaining=wait.saturating_sub(start.elapsed());
            if remaining.is_zero(){counts.refusals=counts.refusals.saturating_add(1);return None;}
            if !waited{counts.software_waits=counts.software_waits.saturating_add(1);waited=true;}
            self.available.wait_for(&mut counts,remaining);
        }
        counts.live+=1;counts.peak=counts.peak.max(counts.live);
        Some(Permit{budget:self.clone(),submitted:false})
    }
    #[cfg(test)]
    pub(super) fn try_reserve(self:&Arc<Self>,kind:Kind)->Option<Permit>{self.reserve(kind,Duration::ZERO)}
    pub(super) fn live(&self)->usize{self.counts.lock().live}
    pub(super) fn note_present_rejection(&self){self.present_rejections.fetch_add(1,Ordering::Relaxed);}
    pub(super) fn present_rejections(&self)->usize{self.present_rejections.load(Ordering::Relaxed)}
    pub(super) fn stats(&self)->super::NativeCommandBufferStats{
        let c=self.counts.lock();
        super::NativeCommandBufferStats{live:c.live,submitted:c.submitted,peak:c.peak,
            software_waits:c.software_waits,admission_refusals:c.refusals,present_refusals:self.present_rejections()}
    }
}
#[derive(Debug)]
pub(super) struct Permit{budget:Arc<NativeBudget>,submitted:bool}
impl Drop for Permit{
    fn drop(&mut self){
        let mut counts=self.budget.counts.lock();
        debug_assert!(counts.live>0);counts.live-=1;
        if self.submitted{debug_assert!(counts.submitted>0);counts.submitted-=1;}
        drop(counts);self.budget.available.notify_all();
    }
}
impl Permit{
    fn mark_submitted(&mut self){
        debug_assert!(!self.submitted);self.submitted=true;
        self.budget.counts.lock().submitted+=1;
    }
    /// Native Metal completion, independent of wgpu Device::poll, releases
    /// the native slot even if wgpu retains command resources for validation.
    /// Driver errors also invoke completion. Dropping an abandoned native
    /// command and its handler releases the captured permit.
    pub(super) fn release_on_completion(mut self,raw:&ProtocolObject<dyn MTLCommandBuffer>){
        self.mark_submitted();
        let once=Mutex::new(Some(self));
        let block=block2::RcBlock::new(move|_cmd_buf|{
            once.lock().take();
        });
        unsafe{raw.addCompletedHandler(block2::RcBlock::as_ptr(&block));}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn normal_and_internal_preserve_final_present_slot(){
        let b=NativeBudget::new(16);
        let regular:alloc::vec::Vec<_>=(0..8).map(|_|b.try_reserve(Kind::Regular).unwrap()).collect();
        assert!(b.try_reserve(Kind::Regular).is_none());
        let internal:alloc::vec::Vec<_>=(0..7).map(|_|b.try_reserve(Kind::Internal).unwrap()).collect();
        assert!(b.try_reserve(Kind::Internal).is_none());assert_eq!(b.live(),15);
        let present=b.try_reserve(Kind::Present).unwrap();assert_eq!(b.live(),16);
        assert!(b.try_reserve(Kind::Present).is_none());assert!(b.try_reserve(Kind::Idle).is_none());
        drop(present);let idle=b.try_reserve(Kind::Idle).unwrap();
        drop(idle);drop(internal);drop(regular);assert_eq!(b.live(),0);
        let stats=b.stats();assert_eq!(stats.peak,16);assert_eq!(stats.admission_refusals,4);assert_eq!(stats.software_waits,0);
    }
    #[test] fn concurrent_reservations_never_cross_regular_limit(){
        let b=NativeBudget::new(32);
        std::thread::scope(|scope|{
            let barrier=Arc::new(std::sync::Barrier::new(32));
            let acquired=Arc::new(AtomicUsize::new(0));
            for _ in 0..32{
                let b=b.clone();let barrier=barrier.clone();let acquired=acquired.clone();
                scope.spawn(move||{let p=b.try_reserve(Kind::Regular);if p.is_some(){acquired.fetch_add(1,Ordering::Relaxed);}
                    barrier.wait();assert_eq!(acquired.load(Ordering::Acquire),24);assert_eq!(b.live(),24);barrier.wait();drop(p);});
            }
        });
        assert_eq!(b.live(),0);
    }

    #[test]fn bounded_software_wait_recovers_submitted_only_pressure(){
        let b=NativeBudget::new(2);
        let mut p=b.try_reserve(Kind::Regular).unwrap();p.mark_submitted();
        std::thread::scope(|scope|{
            scope.spawn(move||{std::thread::sleep(Duration::from_millis(20));drop(p);});
            let resumed=b.reserve(Kind::Regular,Duration::from_millis(250)).expect("recoverable completion pressure");
            drop(resumed);
        });
        let mut p=b.try_reserve(Kind::Regular).unwrap();p.mark_submitted();
        let start=std::time::Instant::now();
        assert!(b.reserve(Kind::Regular,Duration::from_millis(10)).is_none());
        assert!(start.elapsed()<Duration::from_secs(1));
        drop(p);
        let p=b.try_reserve(Kind::Regular).unwrap();
        let start=std::time::Instant::now();
        assert!(b.reserve(Kind::Regular,Duration::from_secs(1)).is_none());
        assert!(start.elapsed()<Duration::from_millis(100),"unsubmitted pressure must not wait");
        drop(p);assert_eq!(b.live(),0);
        let stats=b.stats();assert_eq!(stats.software_waits,2);assert_eq!(stats.admission_refusals,2);
    }
    #[test]
    #[ignore="actual isolated native Metal queue fixture; explicit GPU lease"]
    fn native_low_capacity_reserve_commit_and_abandon(){
        use super::super::QueueShared;
        use objc2::rc::autoreleasepool;
        use objc2_metal::{MTLCreateSystemDefaultDevice,MTLDevice,MTLCommandQueue,MTLCommandBufferStatus,MTLSharedEvent};
        use core::sync::atomic::AtomicUsize;
        use std::sync::OnceLock;
        autoreleasepool(|_|{
            let d=MTLCreateSystemDefaultDevice().expect("native Metal");
            let q=d.newCommandQueueWithMaxCommandBufferCount(4).expect("low-capacity native queue");
            let b=NativeBudget::new(4);
            let shared=QueueShared{raw:q,command_buffer_created_not_submitted:AtomicUsize::new(0),
                native_budget:Some(b.clone()),pending_waits:Mutex::new(alloc::vec::Vec::new()),
                pending_signals:Mutex::new(alloc::vec::Vec::new()),relay:OnceLock::new()};
            let allocate=|kind:Kind|{
                let permit=shared.reserve_native(kind).unwrap();
                let raw=shared.raw.commandBuffer().expect("admitted native allocation");
                (raw,permit)
            };
            let (regular,regular_permit)=allocate(Kind::Regular);
            assert!(shared.reserve_native(Kind::Regular).is_err());
            let (wait,wait_permit)=allocate(Kind::Internal);
            let (signal,signal_permit)=allocate(Kind::Internal);
            assert_eq!(b.live(),3);
            assert!(shared.reserve_native(Kind::Internal).is_err());
            let start=std::time::Instant::now();
            let present_permit=shared.reserve_present().unwrap();
            let present=shared.raw.commandBuffer().expect("reserved native present slot");
            let elapsed=start.elapsed();
            assert!(elapsed<std::time::Duration::from_millis(250),"reserved native slot {elapsed:?}");
            assert_eq!(b.live(),4);assert!(shared.reserve_native(Kind::Idle).is_err());
            // Actual presentation pressure refuses before native allocation
            // and exposes a retry signal, rather than losing the device.
            assert!(matches!(shared.reserve_present(),Err(crate::SurfaceError::Timeout)));
            assert_eq!(b.present_rejections(),1);
            shared.commit_native(&regular,regular_permit);
            shared.commit_native(&wait,wait_permit);
            shared.commit_native(&signal,signal_permit);
            shared.commit_native(&present,present_permit);
            for raw in [&regular,&wait,&signal,&present]{
                raw.waitUntilCompleted();assert_eq!(raw.status(),MTLCommandBufferStatus::Completed);
            }
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(2);
            while b.live()!=0&&std::time::Instant::now()<deadline{std::thread::sleep(std::time::Duration::from_millis(1));}
            assert_eq!(b.live(),0,"completed native callbacks release while raw buffers retained");
            // Test native abandoned object lifetime separately. Once the
            // native object is gone, drop its permit and admit new work.
            let abandoned=shared.reserve_native(Kind::Regular).unwrap();
            autoreleasepool(|_|{let raw=shared.raw.commandBuffer().unwrap();drop(raw);});
            drop(abandoned);assert_eq!(b.live(),0);
            let (idle,idle_permit)=allocate(Kind::Idle);
            shared.commit_native(&idle,idle_permit);idle.waitUntilCompleted();
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(2);
            while b.live()!=0&&std::time::Instant::now()<deadline{std::thread::sleep(std::time::Duration::from_millis(1));}
            assert_eq!(b.live(),0);
            // Force ordinary recoverable submitted pressure using an actual
            // native shared event that a CPU sibling signals after 20ms.
            // This proves the bounded software wait releases independently
            // of wgpu Device::poll or command-index locks.
            let event=d.newSharedEvent().expect("native Metal shared event");
            let (delayed,delayed_permit)=allocate(Kind::Regular);
            delayed.encodeWaitForEvent_value(event.as_ref(),1);
            shared.commit_native(&delayed,delayed_permit);
            let start=std::time::Instant::now();
            let next_permit=std::thread::scope(|scope|{
                scope.spawn(move||{std::thread::sleep(Duration::from_millis(20));event.setSignaledValue(1);});
                shared.reserve_native(Kind::Regular).expect("actual native submitted pressure recovered")
            });
            let wait_elapsed=start.elapsed();
            assert!(wait_elapsed>=Duration::from_millis(15)&&wait_elapsed<Duration::from_millis(250),"native callback wait {wait_elapsed:?}");
            delayed.waitUntilCompleted();
            let next=shared.raw.commandBuffer().expect("resumed native slot");
            shared.commit_native(&next,next_permit);next.waitUntilCompleted();
            let deadline=std::time::Instant::now()+Duration::from_secs(2);
            while b.live()!=0&&std::time::Instant::now()<deadline{std::thread::sleep(Duration::from_millis(1));}
            assert_eq!(b.live(),0);assert_eq!(b.stats().software_waits,1);
            std::println!("PASS exact HAL native capacity4 admission, reserved allocation {:?}, completion and abandonment, native delayed recovery {:?}",elapsed,wait_elapsed);
        });
    }
}
