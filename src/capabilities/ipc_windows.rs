//! Private, session-only local MCP files. Create with a protected owner-only
//! DACL before writing any bytes. Check the opened handle, not a path snapshot.
use std::{
    ffi::{c_void, CStr},
    fs::{File, OpenOptions},
    io::{self, Read},
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Component, Path, Prefix},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{LocalFree, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
    Security::{
        Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorA, ConvertSidToStringSidA,
            ConvertStringSecurityDescriptorToSecurityDescriptorA, GetSecurityInfo, SDDL_REVISION_1,
            SE_FILE_OBJECT,
        },
        GetTokenInformation, TokenUser, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER,
    },
    Storage::FileSystem::{
        CreateDirectoryW, CreateFileW, GetDriveTypeW, GetFileInformationByHandle,
        BY_HANDLE_FILE_INFORMATION, CREATE_NEW, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ,
    },
    System::{
        Threading::{GetCurrentProcess, OpenProcessToken},
        WindowsProgramming::DRIVE_FIXED,
    },
};

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Expected a private local MCP endpoint owned by this Windows user",
    )
}

// Returned by the Windows security descriptor and SID conversion APIs.
struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn descriptor(directory: bool) -> io::Result<String> {
    #[repr(C)]
    #[derive(Default)]
    struct User {
        user: TOKEN_USER,
        sid: [u32; SECURITY_MAX_SID_SIZE as usize / 4],
    }
    let mut token = null_mut();
    let mut user = User::default();
    let mut sid = null_mut();
    // SAFETY: the aligned buffer holds TOKEN_USER and its largest possible SID.
    // Only read the SID on success and release both OS allocations on return.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = OwnedHandle::from_raw_handle(token);
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            (&raw mut user).cast(),
            size_of::<User>() as u32,
            &mut 0,
        ) == 0
            || ConvertSidToStringSidA(user.user.User.Sid, &mut sid) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let _allocation = Local(sid.cast());
        let sid = CStr::from_ptr(sid.cast()).to_str().map_err(|_| denied())?;
        // Explicit owner, protected DACL, exactly one full-access ACE. Only
        // scratch directories propagate that ACE to new files/subdirectories.
        let flags = if directory { "OICI" } else { "" };
        Ok(format!("O:{sid}D:P(A;{flags};FA;;;{sid})"))
    }
}

fn local_path(path: &Path) -> io::Result<Vec<u16>> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(denied());
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return Err(denied());
    };
    if path.components().any(|c| match c {
        Component::ParentDir => true,
        Component::Normal(s) => s.as_encoded_bytes().contains(&b':'),
        _ => false,
    }) {
        return Err(denied());
    }
    let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if !path.is_absolute()
        || wide.contains(&0)
        || unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED
    {
        return Err(denied());
    }
    wide.push(0);
    Ok(wide)
}

fn verify(file: &File, expected: &str, directory: bool) -> io::Result<()> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut security = null_mut();
    let mut text = null_mut();
    let parts = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    // SAFETY: all queries use this live handle. Each OS-allocated descriptor
    // and its null-terminated SDDL are retained until after comparison.
    unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
            || (!directory && info.nNumberOfLinks != 1)
        {
            return Err(denied());
        }
        if GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            parts,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut security,
        ) != 0
        {
            return Err(denied());
        }
        let _security = Local(security);
        if ConvertSecurityDescriptorToStringSecurityDescriptorA(
            security,
            SDDL_REVISION_1,
            parts,
            &mut text,
            null_mut(),
        ) == 0
        {
            return Err(denied());
        }
        let _text = Local(text.cast());
        if CStr::from_ptr(text.cast()).to_bytes() != expected.as_bytes() {
            return Err(denied());
        }
    }
    Ok(())
}

fn create(path: &Path, directory: bool) -> io::Result<File> {
    let wide = local_path(path)?;
    let expected = descriptor(directory)?;
    let sddl = std::ffi::CString::new(expected.as_bytes()).map_err(|_| denied())?;
    let mut security = null_mut();
    // SAFETY: both terminated strings and the security descriptor outlive
    // the create call. A successful CREATE_NEW handle is transferred to File.
    let file = unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorA(
            sddl.as_ptr().cast(),
            SDDL_REVISION_1,
            &mut security,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let _security = Local(security);
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: security,
            bInheritHandle: 0,
        };
        if directory {
            if CreateDirectoryW(wide.as_ptr(), &attributes) == 0 {
                return Err(io::Error::last_os_error());
            }
            OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)?
        } else {
            let handle = CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                &attributes,
                CREATE_NEW,
                FILE_FLAG_OPEN_REPARSE_POINT,
                null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            File::from_raw_handle(handle)
        }
    };
    verify(&file, &expected, directory)?;
    Ok(file)
}

pub fn create_private_directory(path: &Path) -> io::Result<()> {
    create(path, true).map(drop)
}

pub(super) fn create_endpoint(path: &Path) -> io::Result<File> {
    create(path, false)
}

pub(super) fn read_endpoint(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    local_path(path)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    verify(&file, &descriptor(false)?, false)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(denied());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_explicit_single_link_bounded_private_endpoints_are_accepted() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("aetherflow-acl-{}", std::process::id()));
        create_private_directory(&root).unwrap();
        assert!(create_private_directory(&root).is_err());
        let path = root.join("connection.json");
        create_endpoint(&path).unwrap().write_all(b"test").unwrap();
        assert!(create_endpoint(&path).is_err());
        assert_eq!(read_endpoint(&path, 4).unwrap(), b"test");
        assert!(local_path(&root.join("connection.json:alternate")).is_err());
        assert!(read_endpoint(&path, 3).is_err());
        let inherited = root.join("inherited.json");
        std::fs::write(&inherited, b"test").unwrap();
        assert!(read_endpoint(&inherited, 4).is_err());
        let alias = root.join("alias.json");
        std::fs::hard_link(&path, &alias).unwrap();
        assert!(read_endpoint(&path, 4).is_err());
        assert!(read_endpoint(&alias, 4).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
