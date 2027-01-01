use std::path::Path;
#[cfg(target_os="macos")]
pub fn matches(pid:i32,bundle:&Path,executable:&Path,pin:&str,pinned:impl FnOnce(&Path,&str)->bool)->bool {
    unsafe extern "C" {fn proc_pidpath(pid:i32,buffer:*mut std::ffi::c_void,size:u32)->i32;}
    if pid<=1 || pin.len()!=64 || !pin.bytes().all(|b|b.is_ascii_hexdigit()) {return false;}
    let verify_path=|| {
        let mut raw=[0u8;4096];
        if unsafe{proc_pidpath(pid,raw.as_mut_ptr().cast(),raw.len() as u32)}<=0 {return false;}
        let Ok(c)=std::ffi::CStr::from_bytes_until_nul(&raw) else{return false;};
        use std::os::unix::ffi::OsStrExt;
        c.to_bytes()==executable.as_os_str().as_bytes()
    };
    let codesign=|arg:&std::ffi::OsStr|std::process::Command::new("/usr/bin/codesign")
        .args(["--verify","--strict"]).arg(arg)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()).status().is_ok_and(|s|s.success());
    let pid_label=pid.to_string();
    let pid_arg=std::ffi::OsStr::new(&pid_label);
    let cdhash=|arg:&std::ffi::OsStr|->Option<String>{
        let out=std::process::Command::new("/usr/bin/codesign").args(["--display","--verbose=4"]).arg(arg)
            .stdin(std::process::Stdio::null()).output().ok()?;
        if !out.status.success() || out.stderr.len()>16384 {return None;}
        let diagnostics=std::str::from_utf8(&out.stderr).ok()?;
        let part=diagnostics.lines().find_map(|line|line.strip_prefix("CDHash="))?;
        (part.len()==40 && part.bytes().all(|v|v.is_ascii_hexdigit())).then(||part.to_owned())
    };
    verify_path() && pinned(executable,pin) && codesign(bundle.as_os_str()) && codesign(pid_arg)
        && cdhash(pid_arg).is_some_and(|live|cdhash(executable.as_os_str()).as_ref()==Some(&live))
        && framework_matches(pid,bundle) && verify_path()
}

fn framework_matches(pid:i32,bundle:&Path)->bool {
    use std::{ffi::c_void,os::unix::ffi::OsStrExt,ptr::{null,null_mut}};
    type Obj=*const c_void;
    #[link(name="Security",kind="framework")]
    unsafe extern "C" {
        static kSecGuestAttributePid:Obj; static kSecCodeInfoUnique:Obj;
        fn SecCodeCopyGuestWithAttributes(host:Obj,attr:Obj,flags:u32,output:*mut Obj)->i32;
        fn SecCodeCheckValidity(code:Obj,flags:u32,requirement:Obj)->i32;
        fn SecStaticCodeCreateWithPath(url:Obj,flags:u32,output:*mut Obj)->i32;
        fn SecStaticCodeCheckValidity(code:Obj,flags:u32,requirement:Obj)->i32;
        fn SecCodeCopySigningInformation(code:Obj,flags:u32,output:*mut Obj)->i32;
    }
    #[link(name="CoreFoundation",kind="framework")]
    unsafe extern "C" {
        fn CFRelease(o:Obj);
        fn CFEqual(a:Obj,b:Obj)->u8;
        fn CFNumberCreate(a:Obj,kind:isize,v:*const i32)->Obj;
        fn CFDictionaryCreate(a:Obj,k:*const Obj,v:*const Obj,n:isize,kc:Obj,vc:Obj)->Obj;
        fn CFDictionaryGetValue(d:Obj,k:Obj)->Obj;
        fn CFURLCreateFromFileSystemRepresentation(a:Obj,p:*const u8,n:isize,dir:u8)->Obj;
    }
    struct Owned(Obj);
    impl Drop for Owned {fn drop(&mut self){if !self.0.is_null(){unsafe{CFRelease(self.0)}}}}
    let mut live=Owned(null_mut());
    let mut fixed=Owned(null_mut());
    let mut li=Owned(null_mut());
    let mut fi=Owned(null_mut());
    let path=bundle.as_os_str().as_bytes();
    unsafe {
        const CF_NUMBER_SINT32:isize=3;
        const SEC_STRICT:u32=1<<4;
        const SEC_SIGNING_INFO:u32=1<<1;
        let pn=Owned(CFNumberCreate(null(),CF_NUMBER_SINT32,&pid));
        if pn.0.is_null(){return false;}
        let attrs=Owned(CFDictionaryCreate(null(),&raw const kSecGuestAttributePid,&pn.0,1,null(),null()));
        let url=Owned(CFURLCreateFromFileSystemRepresentation(null(),path.as_ptr(),path.len() as isize,1));
        if attrs.0.is_null() || url.0.is_null(){return false;}
        if SecCodeCopyGuestWithAttributes(null(),attrs.0,0,&mut live.0)!=0 || live.0.is_null()
            || SecCodeCheckValidity(live.0,0,null())!=0
            || SecStaticCodeCreateWithPath(url.0,0,&mut fixed.0)!=0 || fixed.0.is_null()
            || SecStaticCodeCheckValidity(fixed.0,SEC_STRICT,null())!=0
            || SecCodeCopySigningInformation(live.0,SEC_SIGNING_INFO,&mut li.0)!=0 || li.0.is_null()
            || SecCodeCopySigningInformation(fixed.0,SEC_SIGNING_INFO,&mut fi.0)!=0 || fi.0.is_null() {return false;}
        let l=CFDictionaryGetValue(li.0,kSecCodeInfoUnique);
        let f=CFDictionaryGetValue(fi.0,kSecCodeInfoUnique);
        !l.is_null() && !f.is_null() && CFEqual(l,f)!=0
    }
}
