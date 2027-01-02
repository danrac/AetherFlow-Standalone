use aetherflow_headless as af;
use std::sync::{Arc,atomic::{AtomicBool,Ordering},mpsc};
use std::time::Duration;

#[test]
fn auxiliary_owner_holds_preview_gate_until_actual_work_returns_and_queued_cancel_is_safe() {
    let (doc,_)=af::primitives::add(&af::editor::blank(),"cube").unwrap();
    let doc=Arc::new(doc);
    let (entered_tx,entered_rx)=mpsc::channel();
    let (release_tx,release_rx)=mpsc::channel();
    let old=doc.clone();
    let owner=std::thread::spawn(move||af::native_render_admission::with_auxiliary_preview(&old,&||false,||{
        // Re-entrant preview wrapper on this exact same worker never waits.
        af::native_render_admission::with_auxiliary_preview(&old,&||false,||Ok(()))?;
        entered_tx.send(()).unwrap();
        release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        Ok(())
    }));
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let cancel=Arc::new(AtomicBool::new(false));
    let c=cancel.clone();let current=doc.clone();
    let (waiting_tx,waiting_rx)=mpsc::channel();
    let queued=std::thread::spawn(move||{
        // Real ordinary Viewer entry. While the auxiliary owns the gate it
        // must cancel at existing admission, before touching a GPU device.
        let once=AtomicBool::new(false);
        let result=af::render::at_time_gpu_preview_cancelable(&current,af::document::Time::new(0,1).unwrap(),1,&||{
            if !once.swap(true,Ordering::AcqRel){waiting_tx.send(()).ok();}
            c.load(Ordering::Acquire)
        });
        assert!(matches!(result,Err(e) if e.code=="RENDER_SUPERSEDED"));
    });
    waiting_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    // A short wait lets the actual queued owner reach admission.
    std::thread::sleep(Duration::from_millis(20));
    cancel.store(true,Ordering::Release);queued.join().unwrap();
    let next=doc.clone();let (next_tx,next_rx)=mpsc::channel();
    let next_worker=std::thread::spawn(move||af::native_render_admission::with_auxiliary_preview(&next,&||false,||{
        next_tx.send(()).unwrap();Ok(())
    }));
    assert!(next_rx.recv_timeout(Duration::from_millis(30)).is_err(),
        "queued cancel must never release the active auxiliary owner's permit");
    release_tx.send(()).unwrap();owner.join().unwrap().unwrap();
    next_rx.recv_timeout(Duration::from_secs(2)).unwrap();next_worker.join().unwrap().unwrap();
}
