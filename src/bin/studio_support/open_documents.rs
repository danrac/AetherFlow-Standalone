//! Bridge Finder Open Document into the editor's normal, unsaved-change-aware queue.
use eframe::egui;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel, MainThreadOnly,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol,
    NSString, NSURL,
};
use std::{cell::RefCell, collections::VecDeque, path::PathBuf};
thread_local! {
    static OBSERVER: RefCell<Option<Retained<LaunchObserver>>> = const { RefCell::new(None) };
    static PATHS: RefCell<VecDeque<PathBuf>> = const { RefCell::new(VecDeque::new()) };
    static ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
    static CONTEXT: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}
// Cocoa sends this on the application main thread. The receiver remains winit's
// lifecycle delegate; adding this otherwise absent selector preserves its identity.
unsafe extern "C-unwind" fn open_urls(_: &AnyObject, _: Sel, _: &AnyObject, urls: &NSArray<NSURL>) {
    PATHS.with(|q| {
        let mut q = q.borrow_mut();
        if q.len().saturating_add(urls.len()) > 16 {
            ERROR.with(|e| *e.borrow_mut() = Some("Open at most 16 projects at a time.".into()));
            return;
        }
        for url in urls {
            if let Some(path) = url.path() {
                q.push_back(PathBuf::from(path.to_string()));
            }
        }
    });
    CONTEXT.with(|c| {
        if let Some(c) = c.borrow().as_ref() {
            c.request_repaint();
        }
    });
}
pub fn install(context: egui::Context) {
    CONTEXT.with(|c| *c.borrow_mut() = Some(context));
    install_delegate();
}
fn install_delegate() {
    // Called after winit installed its delegate, before initial Open events. Winit
    // verifies delegate identity internally, so replacing it with a proxy is unsafe.
    unsafe {
        let app: Retained<AnyObject> =
            msg_send![AnyClass::get(c"NSApplication").unwrap(), sharedApplication];
        let delegate: Retained<AnyObject> = msg_send![&*app, delegate];
        let class = delegate.class();
        let selector = sel!(application:openURLs:);
        if class.instance_method(selector).is_none() {
            let implementation: Imp = std::mem::transmute(
                open_urls
                    as unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>),
            );
            // Signature: void return, self, selector, application, URL array.
            assert!(objc2::ffi::class_addMethod(
                class as *const _ as *mut _,
                selector,
                implementation,
                c"v@:@@".as_ptr()
            )
            .as_bool());
            // Refresh AppKit's cached optional delegate selectors without changing identity.
            let _: () = msg_send![&*app, setDelegate: &*delegate];
        }
    }
}
pub fn next() -> Option<Result<PathBuf, String>> {
    ERROR
        .with(|e| e.borrow_mut().take())
        .map(Err)
        .or_else(|| PATHS.with(|q| q.borrow_mut().pop_front()).map(Ok))
}
#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSObject, NSString};
    #[test]
    fn cocoa_file_urls_preserve_unicode_and_queue_order() {
        let receiver = NSObject::new();
        let paths = ["/tmp/texture maps.afp", "/tmp/e\u{301}tude.afp"];
        let urls = NSArray::from_retained_slice(
            &paths.map(|p| NSURL::fileURLWithPath(&NSString::from_str(p))),
        );
        unsafe {
            open_urls(&receiver, sel!(application:openURLs:), &receiver, &urls);
        }
        for path in paths {
            assert_eq!(next().unwrap().unwrap(), PathBuf::from(path));
        }
        assert!(next().is_none());
        let urls = NSArray::from_retained_slice(
            &(0..17)
                .map(|_| NSURL::fileURLWithPath(&NSString::from_str("/tmp/a.afp")))
                .collect::<Vec<_>>(),
        );
        unsafe {
            open_urls(&receiver, sel!(application:openURLs:), &receiver, &urls);
        }
        assert!(next().unwrap().is_err());
        assert!(next().is_none());
    }
}

// A launch notification observer registers the missing optional selector before
// AppKit delivers cold-start documents. It does not take over lifecycle handling.
define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    struct LaunchObserver;
    unsafe impl NSObjectProtocol for LaunchObserver {}
    impl LaunchObserver {
        #[unsafe(method(willFinishLaunching:))]
        fn will_finish(&self, _: &NSNotification) { install_delegate(); }
    }
);
pub fn before_run() {
    let mtm = MainThreadMarker::new().expect("application launch is main-thread only");
    OBSERVER.with(|slot| {
        let observer: Retained<LaunchObserver> =
            unsafe { msg_send![mtm.alloc::<LaunchObserver>(), init] };
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &observer,
                sel!(willFinishLaunching:),
                Some(&NSString::from_str(
                    "NSApplicationWillFinishLaunchingNotification",
                )),
                None,
            );
        }
        *slot.borrow_mut() = Some(observer);
    });
}
