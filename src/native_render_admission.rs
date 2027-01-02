//! Process-wide admission for competing native 3D Preview/Viewer workers.
//! Reserve no GPU bytes here: the existing resource ledger and pressure
//! retry remain authoritative. This gate covers ordinary material prep
//! (which precedes the existing scene raster/staging lock), through render
//! submission. Never wait while holding the scene, cache or GPU budget locks.
use std::{cell::Cell,collections::VecDeque,sync::{Condvar,Mutex,MutexGuard,OnceLock,atomic::{AtomicUsize,Ordering}},time::{Duration,Instant}};
#[derive(Default)]
struct State { active:bool,next:u64,waiters:VecDeque<(u64,Priority)> }
struct Gate { state:Mutex<State>,changed:Condvar }
impl Default for Gate {fn default()->Self{Self{state:Mutex::new(State::default()),changed:Condvar::new()}}}
static GATE:OnceLock<Gate>=OnceLock::new();
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Priority{Normal,Background,Assistant}
thread_local!{
 static NATIVE_DEPTH:Cell<u32>=const{Cell::new(0)};
 static PRIORITY:Cell<Priority>=const{Cell::new(Priority::Normal)};
}
static ASSISTANT_DEMAND:AtomicUsize=AtomicUsize::new(0);
struct PriorityScope {previous:Priority,announced:bool}
impl Drop for PriorityScope{
 fn drop(&mut self){
  PRIORITY.with(|p|p.set(self.previous));
  if self.announced{ASSISTANT_DEMAND.fetch_sub(1,Ordering::AcqRel);gate().changed.notify_all();}
 }
}
fn with_priority<T>(priority:Priority,announce:bool,work:impl FnOnce()->T)->T{
 let previous=PRIORITY.with(|p|p.replace(priority));
 let announced=announce&&previous!=Priority::Assistant;
 if announced{ASSISTANT_DEMAND.fetch_add(1,Ordering::AcqRel);gate().changed.notify_all();}
 let _scope=PriorityScope{previous,announced};work()
}
/// Authenticated scoped preview render only. No GPU reservation is made here;
/// explicit Final/RAM/foreground work keeps its existing scheduler ordering.
pub(crate) fn with_assistant_preview<T>(doc:&crate::document::Document,work:impl FnOnce()->T)->T{
 if has_native(doc){with_priority(Priority::Assistant,true,work)}else{work()}
}
/// Studio marks ONLY speculative idle Viewer fill as deferrable. The ordinary
/// current first image, interaction, RAM/export and explicit user jobs never
/// enter this scope. A parked higher-quality refinement is deferrable only
/// when the same exact scene/frame pose is already presented.
pub fn with_background_viewer<T>(enabled:bool,work:impl FnOnce()->T)->T{
 if enabled{with_priority(Priority::Background,false,work)}else{work()}
}
/// Cooperative cancellation at existing native checkpoints: no preemption or
/// early GPU resource release. The exact UI request is retired as superseded.
pub fn assistant_preview_pending()->bool{ASSISTANT_DEMAND.load(Ordering::Acquire)>0}
pub fn background_should_yield()->bool{PRIORITY.with(|p|p.get()==Priority::Background)&&assistant_preview_pending()}
fn has_native(doc:&crate::document::Document)->bool{
 doc.compositions.iter().any(|c|c.layers.iter().any(|l|l.visible&&l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&(l.kind!="null"||crate::mograph3d::generator(l))))
}
fn first_waiter(waiters:&VecDeque<(u64,Priority)>)->Option<u64>{
 // Preserve FIFO between ordinary/assistant foreground demands. Only
 // speculative background loses precedence; never jump an explicit job.
 waiters.iter().find(|(_,p)|*p!=Priority::Background).or_else(||waiters.front()).map(|(id,_)|*id)
}
fn gate()->&'static Gate{GATE.get_or_init(Default::default)}
fn lock(g:&Gate)->MutexGuard<'_,State>{g.state.lock().unwrap_or_else(|p|p.into_inner())}
struct Ticket {gate:&'static Gate,id:u64,queued:bool}
impl Drop for Ticket {fn drop(&mut self){if self.queued{let mut s=lock(self.gate);s.waiters.retain(|(id,_)|*id!=self.id);self.gate.changed.notify_all();}}}
/// Scoped, non-Send reentrancy. Nested native renders on the same worker
/// retain the outer admission and can never wait behind themselves.
pub(crate) struct FrameAdmission {entered:bool,owner:bool,_thread:std::marker::PhantomData<std::rc::Rc<()>>}
impl Drop for FrameAdmission{
 fn drop(&mut self){
  if !self.entered{return;}
  let remaining=NATIVE_DEPTH.with(|depth|{let v=depth.get();debug_assert!(v>0);depth.set(v.saturating_sub(1));depth.get()});
  if self.owner {debug_assert_eq!(remaining,0);let g=gate();let mut state=lock(g);debug_assert!(state.active);state.active=false;g.changed.notify_all();}
 }
}
fn guard(entered:bool,owner:bool)->FrameAdmission{FrameAdmission{entered,owner,_thread:std::marker::PhantomData}}
pub(crate) fn enter(doc:&crate::document::Document,cancelled:&dyn Fn()->bool)->crate::Result<FrameAdmission>{
 // Include nested compositions conservatively. Flat projects retain their
 // original concurrent path. The current view may contain a nested 3D comp.
 let native=has_native(doc);
 enter_if_native(native,cancelled)
}
/// Auxiliary Studio previews that must keep their existing exact render pass
/// use the same native admission as the Viewer and authenticated MCP preview.
/// The guard is held until the actual closure returns; cancellation while
/// queued never releases another worker's guard or touches GPU reservations.
pub fn with_auxiliary_preview<T>(doc:&crate::document::Document,cancelled:&dyn Fn()->bool,work:impl FnOnce()->crate::Result<T>)->crate::Result<T>{
 let _admission=enter(doc,cancelled)?;
 crate::render::check_cancelled(cancelled)?;
 work()
}
fn enter_if_native(native:bool,cancelled:&dyn Fn()->bool)->crate::Result<FrameAdmission>{
 crate::render::check_cancelled(cancelled)?;
 if NATIVE_DEPTH.with(|v|v.get()>0){NATIVE_DEPTH.with(|v|v.set(v.get()+1));return Ok(guard(true,false));}
 if !native{return Ok(guard(false,false));}
 let g=gate();let started=Instant::now();let mut waited=false;
 let mut ticket={
  let mut s=lock(g);let id=s.next;s.next=s.next.checked_add(1).ok_or_else(||crate::error("GPU_RENDER_BUSY","render.admission","Native frame admission ticket range exhausted"))?;
  s.waiters.push_back((id,PRIORITY.with(Cell::get)));Ticket{gate:g,id,queued:true}
 };
 loop{
  // Caller cancellation/revocation is evaluated outside the gate mutex.
  crate::render::check_cancelled(cancelled)?;
  if started.elapsed()>=Duration::from_secs(120){return Err(crate::error("GPU_RENDER_BUSY","render.admission","Native 3D preview is still waiting for prior rendering; retry or cancel the earlier render"));}
  let mut s=lock(g);
  if !s.active&&first_waiter(&s.waiters)==Some(ticket.id){
   s.waiters.retain(|(id,_)|*id!=ticket.id);s.active=true;ticket.queued=false;drop(s);
   NATIVE_DEPTH.with(|v|v.set(1));let admission=guard(true,true);
   if waited{crate::profile_capture::count("3D top-level frame admission waited",1);crate::profile_capture::count("3D top-level frame admission wait us",started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);}
   crate::profile_capture::count("3D top-level frame admission entered",1);
   crate::render::check_cancelled(cancelled)?;
   return Ok(admission)
  }
  waited=true;
  drop(match g.changed.wait_timeout(s,Duration::from_millis(5)){Ok(v)=>v,Err(p)=>p.into_inner()});
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 use std::sync::{Arc,Barrier,atomic::{AtomicBool,Ordering},mpsc};
 static PRIORITY_TEST:Mutex<()>=Mutex::new(());
 #[test]
 fn assistant_priority_only_overtakes_speculative_viewer(){
  let _test=PRIORITY_TEST.lock().unwrap();
  let queue=VecDeque::from([(1,Priority::Background),(2,Priority::Normal),(3,Priority::Assistant),(4,Priority::Background)]);
  assert_eq!(first_waiter(&queue),Some(2));
  assert_eq!(first_waiter(&VecDeque::from([(1,Priority::Background),(3,Priority::Assistant)])),Some(3));
  assert_eq!(first_waiter(&VecDeque::from([(1,Priority::Background),(4,Priority::Background)])),Some(1));
  let arrived=Arc::new(Barrier::new(2));let released=Arc::new(Barrier::new(2));
  let (a,r)=(arrived.clone(),released.clone());
  let requester=std::thread::spawn(move||with_priority(Priority::Assistant,true,||{a.wait();r.wait();}));
  arrived.wait();
  assert!(!background_should_yield());
  with_background_viewer(true,||assert!(background_should_yield()));
  released.wait();requester.join().unwrap();
  with_background_viewer(true,||assert!(!background_should_yield()));
 }
 #[test]
 fn actual_priority_gate_cooperative_background_release_and_assistant_admission(){
  let _test=PRIORITY_TEST.lock().unwrap();
  let (active_tx,active_rx)=mpsc::channel();let (release_tx,release_rx)=mpsc::channel();
  let (background_tx,background_rx)=mpsc::channel();
  let background=std::thread::spawn(move||with_background_viewer(true,||{
    let _owner=enter_if_native(true,&||false).unwrap();active_tx.send(()).unwrap();
    release_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(background_should_yield());
    // Same render checkpoint and error used by the actual Studio worker.
    let err=crate::render::check_cancelled(&background_should_yield).unwrap_err();
    assert_eq!(err.code,"RENDER_SUPERSEDED");background_tx.send(()).unwrap();
  }));
  active_rx.recv_timeout(Duration::from_secs(2)).unwrap();
  let (announced_tx,announced_rx)=mpsc::channel();let (admitted_tx,admitted_rx)=mpsc::channel();
  let assistant=std::thread::spawn(move||with_priority(Priority::Assistant,true,||{
    announced_tx.send(()).unwrap();let _owner=enter_if_native(true,&||false).unwrap();admitted_tx.send(()).unwrap();
  }));
  announced_rx.recv_timeout(Duration::from_secs(2)).unwrap();
  assert!(admitted_rx.try_recv().is_err());release_tx.send(()).unwrap();
  background_rx.recv_timeout(Duration::from_secs(2)).unwrap();
  admitted_rx.recv_timeout(Duration::from_secs(2)).unwrap();background.join().unwrap();assistant.join().unwrap();
  assert!(!assistant_preview_pending());let _again=enter_if_native(true,&||false).unwrap();
 }
 #[test]
 fn native_frame_fifo_nested_cancel_and_release(){
  let _test=PRIORITY_TEST.lock().unwrap();
  let outer=enter_if_native(true,&||false).unwrap();
  // Same-thread nested call never waits, even with an unrelated queued worker.
  let (sent,received)=mpsc::channel();let cancel=Arc::new(AtomicBool::new(false));let c=cancel.clone();
  let first=std::thread::spawn(move||{sent.send(()).unwrap();let result=enter_if_native(true,&||c.load(Ordering::Acquire));assert!(matches!(result,Err(ref e) if e.code=="RENDER_SUPERSEDED"));});
  received.recv().unwrap();std::thread::sleep(Duration::from_millis(10));
  {let nested=enter_if_native(false,&||false).unwrap();assert_eq!(NATIVE_DEPTH.with(|v|v.get()),2);drop(nested);}
  let ready=Arc::new(Barrier::new(2));let r=ready.clone();let (tx,rx)=mpsc::channel();
  let second=std::thread::spawn(move||{r.wait();let _owner=enter_if_native(true,&||false).unwrap();tx.send(()).unwrap();});
  ready.wait();cancel.store(true,Ordering::Release);first.join().unwrap();
  assert!(rx.try_recv().is_err());drop(outer);rx.recv_timeout(Duration::from_secs(2)).unwrap();second.join().unwrap();
  let _again=enter_if_native(true,&||false).unwrap();
 }
}
