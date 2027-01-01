// macOS: bound painter native submissions while preserving pending texture
// deltas and screenshot requests. Rendering/quality is never altered.
use std::sync::{Arc,Mutex,Condvar};

#[derive(Debug)]
struct State<V> { active:u64, retry:Vec<V> }
#[derive(Debug)]
struct Gate<V> { state:Mutex<State<V>> }
impl<V:Copy+Eq> Gate<V> {
    fn new()->Self {Self{state:Mutex::new(State{active:0,retry:Vec::new()})}}
    fn admit(&self,viewport:V)->bool {
        let mut s=self.state.lock().unwrap();
        if s.active==0{return true;}
        if !s.retry.contains(&viewport){s.retry.push(viewport);}
        false
    }
    fn start(&self,id:u64){
        let mut s=self.state.lock().unwrap();
        debug_assert_eq!(s.active,0); assert_ne!(id,0);
        s.active=id;
    }
    fn current(&self,id:u64)->bool{self.state.lock().unwrap().active==id}
    fn finish(&self,id:u64)->Vec<V>{
        let mut s=self.state.lock().unwrap();
        // A late callback after an error cannot release a newer frame.
        if s.active!=id{return Vec::new();}
        s.active=0;
        core::mem::take(&mut s.retry)
    }
}
struct PollJob {id:u64,device:wgpu::Device,context:egui::Context}
#[derive(Default)]
struct PollSlot { latest:Option<PollJob>,closed:bool }

pub(crate) struct PresentationAdmission {
    gate:Arc<Gate<egui::ViewportId>>,
    next:u64,
    poll:Arc<(Mutex<PollSlot>,Condvar)>,
}
impl PresentationAdmission {
    pub(crate) fn new()->Self {
        let gate=Arc::new(Gate::<egui::ViewportId>::new());
        let worker_gate=gate.clone();
        let poll=Arc::new((Mutex::new(PollSlot::default()),Condvar::new()));
        let worker_poll=poll.clone();
        std::thread::Builder::new().name("egui-present-completion".into()).spawn(move||{
            loop {
                let job={
                    let (lock,wake)=&*worker_poll;
                    let mut s=lock.lock().unwrap();
                    while !s.closed&&s.latest.is_none(){s=wake.wait(s).unwrap();}
                    if s.closed{break;}
                    s.latest.take().unwrap()
                };
                while worker_gate.current(job.id) {
                    if worker_poll.0.lock().unwrap().closed{break;}
                    // Poll on a worker, never on AppKit input/presentation thread.
                    // Nonblocking Poll avoids taking a reader across native Wait.
                    if let Err(error)=job.device.poll(wgpu::PollType::Poll) {
                        log::error!("UI presentation completion poll failed: {error}");
                        for viewport in worker_gate.finish(job.id){job.context.request_repaint_of(viewport);}
                        break;
                    }
                    if worker_gate.current(job.id){std::thread::sleep(std::time::Duration::from_millis(2));}
                }
            }
        }).expect("UI presentation completion worker");
        Self{gate,next:1,poll}
    }
    pub(crate) fn admit(&self,viewport:egui::ViewportId)->bool{self.gate.admit(viewport)}
    pub(crate) fn submitted(&mut self,device:&wgpu::Device,queue:&wgpu::Queue,context:&egui::Context){
        let id=self.next;self.next=self.next.wrapping_add(1).max(1);
        self.gate.start(id);
        let gate=self.gate.clone();let repaint=context.clone();
        queue.on_submitted_work_done(move||{
            for viewport in gate.finish(id){repaint.request_repaint_of(viewport);}
        });
        // At most one job descriptor queued. Replacement is safe only after
        // prior gate completion, proven by the serial painter admission.
        let (lock,wake)=&*self.poll;
        lock.lock().unwrap().latest=Some(PollJob{id,device:device.clone(),context:context.clone()});
        wake.notify_one();
    }
}
impl Drop for PresentationAdmission {
    fn drop(&mut self){
        let (lock,wake)=&*self.poll;
        let mut s=lock.lock().unwrap();s.closed=true;s.latest=None;
        wake.notify_one();
    }
}
#[cfg(test)]
mod tests {
    use super::Gate;
    #[test]fn pending_single_submit_coalesces_each_viewport_and_wakes_once(){
        let g=Gate::new();assert!(g.admit(10));g.start(1);
        assert!(!g.admit(10));assert!(!g.admit(10));assert!(!g.admit(20));
        assert!(g.current(1));assert_eq!(g.finish(1),vec![10,20]);
        assert!(g.finish(1).is_empty());assert!(g.admit(10));
        g.start(2);assert!(g.finish(1).is_empty());assert!(g.current(2));
        assert!(g.finish(2).is_empty());assert!(g.admit(20));
    }
    #[test]fn no_continuous_repaint_without_pending_request(){
        let g=Gate::<u32>::new();g.start(1);assert!(g.finish(1).is_empty());assert!(g.admit(5));
    }
}
