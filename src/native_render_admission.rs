//! Process-wide admission for competing native 3D Preview/Viewer workers.
//! Reserve no GPU bytes here: the existing resource ledger and pressure
//! retry remain authoritative. This gate covers ordinary material prep
//! (which precedes the existing scene raster/staging lock), through render
//! submission. Never wait while holding the scene, cache or GPU budget locks.
use std::{cell::Cell,collections::VecDeque,sync::{Condvar,Mutex,MutexGuard,OnceLock},time::{Duration,Instant}};
#[derive(Default)]
struct State { active:bool,next:u64,waiters:VecDeque<u64> }
struct Gate { state:Mutex<State>,changed:Condvar }
impl Default for Gate {fn default()->Self{Self{state:Mutex::new(State::default()),changed:Condvar::new()}}}
static GATE:OnceLock<Gate>=OnceLock::new();
thread_local!{static NATIVE_DEPTH:Cell<u32>=const{Cell::new(0)};}
fn gate()->&'static Gate{GATE.get_or_init(Default::default)}
fn lock(g:&Gate)->MutexGuard<'_,State>{g.state.lock().unwrap_or_else(|p|p.into_inner())}
struct Ticket {gate:&'static Gate,id:u64,queued:bool}
impl Drop for Ticket {fn drop(&mut self){if self.queued{let mut s=lock(self.gate);s.waiters.retain(|v|*v!=self.id);self.gate.changed.notify_all();}}}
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
 let native=doc.compositions.iter().any(|c|c.layers.iter().any(|l|l.visible&&l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&(l.kind!="null"||crate::mograph3d::generator(l))));
 enter_if_native(native,cancelled)
}
fn enter_if_native(native:bool,cancelled:&dyn Fn()->bool)->crate::Result<FrameAdmission>{
 crate::render::check_cancelled(cancelled)?;
 if NATIVE_DEPTH.with(|v|v.get()>0){NATIVE_DEPTH.with(|v|v.set(v.get()+1));return Ok(guard(true,false));}
 if !native{return Ok(guard(false,false));}
 let g=gate();let started=Instant::now();let mut waited=false;
 let mut ticket={
  let mut s=lock(g);let id=s.next;s.next=s.next.checked_add(1).ok_or_else(||crate::error("GPU_RENDER_BUSY","render.admission","Native frame admission ticket range exhausted"))?;
  s.waiters.push_back(id);Ticket{gate:g,id,queued:true}
 };
 loop{
  // Caller cancellation/revocation is evaluated outside the gate mutex.
  crate::render::check_cancelled(cancelled)?;
  if started.elapsed()>=Duration::from_secs(120){return Err(crate::error("GPU_RENDER_BUSY","render.admission","Native 3D preview is still waiting for prior rendering; retry or cancel the earlier render"));}
  let mut s=lock(g);
  if !s.active&&s.waiters.front()==Some(&ticket.id){
   s.waiters.pop_front();s.active=true;ticket.queued=false;drop(s);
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
 #[test]
 fn native_frame_fifo_nested_cancel_and_release(){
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
