//! Host font discovery. Paths are obtained from the operating system, not callers.
use std::path::PathBuf;

/// Return (PostScript name, original active font file) without copying fonts.
/// Other platforms retain their existing directory discovery.
#[cfg(not(target_os = "macos"))]
pub fn active_macos_font_files() -> Vec<(String, PathBuf)> {
    Vec::new()
}

#[cfg(target_os = "macos")]
pub fn active_macos_font_files() -> Vec<(String, PathBuf)> {
    mac::discover()
}

#[cfg(target_os = "macos")]
mod mac {
    use super::PathBuf;
    use std::ffi::{c_char, c_void, CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::ptr;

    type Ref = *const c_void;
    const UTF8: u32 = 0x0800_0100;
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(value: Ref);
        fn CFArrayGetCount(array: Ref) -> isize;
        fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
        fn CFStringGetCString(string: Ref, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
        fn CFGetTypeID(value: Ref) -> usize;
        fn CFURLGetTypeID() -> usize;
        fn CFURLGetFileSystemRepresentation(
            url: Ref,
            resolve_against_base: u8,
            buffer: *mut u8,
            size: isize,
        ) -> u8;
    }
    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        static kCTFontURLAttribute: Ref;
        fn CTFontManagerCopyAvailablePostScriptNames() -> Ref;
        fn CTFontDescriptorCreateWithNameAndSize(name: Ref, size: f64) -> Ref;
        fn CTFontCreateWithFontDescriptor(descriptor: Ref, size: f64, matrix: Ref) -> Ref;
        fn CTFontCopyPostScriptName(font: Ref) -> Ref;
        fn CTFontCopyAttribute(font: Ref, attribute: Ref) -> Ref;
    }
    struct Owned(Ref);
    impl Owned {
        fn new(r: Ref) -> Option<Self> {
            (!r.is_null()).then(|| Self(r))
        }
    }
    impl Drop for Owned {
        fn drop(&mut self) {
            // This wrapper is only constructed from a non-null Copy/Create result.
            unsafe { CFRelease(self.0) }
        }
    }

    pub(super) fn discover() -> Vec<(String, PathBuf)> {
        // Core Text returns a CFArray of CFString PostScript names. Each loop
        // retains its owner while borrowing the array entry. The exact name
        // check is needed because Core Text may silently substitute a default.
        unsafe {
            let Some(names) = Owned::new(CTFontManagerCopyAvailablePostScriptNames()) else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for index in 0..CFArrayGetCount(names.0).clamp(0, 8_192) {
                let name = CFArrayGetValueAtIndex(names.0, index);
                if name.is_null() {
                    continue;
                }
                let Some(desc) = Owned::new(CTFontDescriptorCreateWithNameAndSize(name, 16.))
                else {
                    continue;
                };
                let Some(font) =
                    Owned::new(CTFontCreateWithFontDescriptor(desc.0, 16., ptr::null()))
                else {
                    continue;
                };
                let Some(actual) = Owned::new(CTFontCopyPostScriptName(font.0)) else {
                    continue;
                };
                let mut expected = [0u8; 512];
                let mut resolved = [0u8; 512];
                if CFStringGetCString(name, expected.as_mut_ptr().cast(), 512, UTF8) == 0
                    || CFStringGetCString(actual.0, resolved.as_mut_ptr().cast(), 512, UTF8) == 0
                {
                    continue;
                }
                let expected = CStr::from_ptr(expected.as_ptr().cast());
                if expected != CStr::from_ptr(resolved.as_ptr().cast()) {
                    continue;
                }
                let Ok(id) = expected.to_str() else { continue };
                let Some(url) = Owned::new(CTFontCopyAttribute(font.0, kCTFontURLAttribute)) else {
                    continue;
                };
                let mut path = [0u8; 4096];
                if CFGetTypeID(url.0) != CFURLGetTypeID()
                    || CFURLGetFileSystemRepresentation(url.0, 1, path.as_mut_ptr(), 4096) == 0
                {
                    continue;
                }
                let path = OsStr::from_bytes(CStr::from_ptr(path.as_ptr().cast()).to_bytes());
                let p = PathBuf::from(path);
                if !p.is_absolute()
                    || !p.extension().is_some_and(|e| {
                        ["ttf", "otf", "ttc", "otc"]
                            .iter()
                            .any(|s| e.to_string_lossy().eq_ignore_ascii_case(s))
                    })
                {
                    continue;
                }
                if let Ok(p) = p.canonicalize() {
                    if p.is_file() {
                        out.push((id.to_owned(), p));
                    }
                }
            }
            out.sort_unstable();
            out.dedup();
            out
        }
    }
}
