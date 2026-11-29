//! Windows half: the protected descriptor `D:P(A;OICI;FA;;;OW)` (design D2): no inherited
//! entries and one allow entry for OWNER_RIGHTS, which stands for whoever owns the object at
//! the time of the check. It is given to `CreateFileW`/`CreateDirectoryW`, so a new object
//! never exists with inherited access. `unsafe` is confined to the FFI calls below, each with
//! a `SAFETY:` comment.

use crate::OpenMode;
use std::ffi::c_void;
use std::fs::{self, File};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::ptr;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
    DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation, GetSecurityDescriptorControl,
    GetSecurityDescriptorDacl, GetTokenInformation, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    CREATE_ALWAYS, CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL,
    FILE_GENERIC_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_DATA,
    MOVE_FILE_FLAGS, MoveFileExW, OPEN_ALWAYS,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, w};

/// `ACCESS_ALLOWED_ACE_TYPE` (winnt.h).
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

/// A Windows error as an `io::Error`, so `ErrorKind` (`AlreadyExists`, `NotFound`) works.
fn io_error(error: windows::core::Error) -> io::Error {
    let code = error.code().0 as u32;
    // An `HRESULT_FROM_WIN32` value carries the Win32 code in its low 16 bits.
    if code & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((code & 0xFFFF) as i32)
    } else {
        io::Error::other(error)
    }
}

fn win32(status: WIN32_ERROR) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status.0 as i32))
    }
}

/// The absolute path with its parent canonicalised, which on Windows gives the extended-length
/// (`\\?\`, `\\?\UNC\`) form: `std` makes long paths work for its own calls, the direct Win32
/// calls below fail past `MAX_PATH` without it. The last component is kept as it is, so a path
/// that is a symlink is not followed, and it need not exist yet; the parent must.
fn extended(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    match (absolute.parent(), absolute.file_name()) {
        (Some(parent), Some(name)) => Ok(fs::canonicalize(parent)?.join(name)),
        // A root: there is no parent to canonicalise.
        _ => Ok(absolute),
    }
}

/// `path` in extended-length form (see [`extended`]) as a NUL-terminated UTF-16 string.
fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let mut units: Vec<u16> = extended(path)?.as_os_str().encode_wide().collect();
    if units.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path contains a NUL character",
        ));
    }
    units.push(0);
    Ok(units)
}

/// Memory owned by the system allocator (`LocalAlloc`), freed on drop.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a function documented to allocate with `LocalAlloc`
        // (or is null, which `LocalFree` accepts) and is freed exactly once, here.
        unsafe {
            LocalFree(Some(HLOCAL(self.0)));
        }
    }
}

/// The security descriptor of every private object.
struct Descriptor {
    sd: PSECURITY_DESCRIPTOR,
    _owner: Local,
}

impl Descriptor {
    fn new() -> io::Result<Self> {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the SDDL string is a static NUL-terminated literal; `sd` is a valid out
        // pointer; the size out parameter is optional.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:P(A;OICI;FA;;;OW)"),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        }
        .map_err(io_error)?;
        Ok(Self {
            sd,
            _owner: Local(sd.0),
        })
    }

    /// For `CreateFileW`/`CreateDirectoryW`; valid while `self` lives.
    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.sd.0,
            bInheritHandle: false.into(),
        }
    }

    /// The descriptor's DACL, for `SetNamedSecurityInfoW`; valid while `self` lives.
    fn dacl(&self) -> io::Result<*mut ACL> {
        let (mut present, mut defaulted) = (false.into(), false.into());
        let mut dacl: *mut ACL = ptr::null_mut();
        // SAFETY: `sd` is a valid descriptor owned by `self`; the out pointers are valid.
        unsafe { GetSecurityDescriptorDacl(self.sd, &mut present, &mut dacl, &mut defaulted) }
            .map_err(io_error)?;
        if !bool::from(present) || dacl.is_null() {
            return Err(io::Error::other("the private descriptor has no DACL"));
        }
        Ok(dacl)
    }
}

pub(crate) fn create_private_dir_all(path: &Path) -> io::Result<()> {
    // Missing directories, deepest first.
    let mut missing = Vec::new();
    let mut current = Some(path);
    while let Some(dir) = current {
        if dir.as_os_str().is_empty() || dir.is_dir() {
            break;
        }
        missing.push(dir);
        current = dir.parent();
    }
    if missing.is_empty() {
        return Ok(());
    }
    let descriptor = Descriptor::new()?;
    let attributes = descriptor.attributes();
    for dir in missing.into_iter().rev() {
        let name = wide(dir)?;
        // SAFETY: `name` is NUL-terminated and outlives the call; `attributes` points at a
        // descriptor that `descriptor` keeps alive.
        let created = unsafe { CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&attributes)) };
        match created.map_err(io_error) {
            Ok(()) => {}
            // Created by someone else in the meantime: fine if it is a directory.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && dir.is_dir() => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(crate) fn ensure_private_dir(path: &Path) -> io::Result<()> {
    protect(path)
}

pub(crate) fn ensure_private_file(path: &Path) -> io::Result<()> {
    protect(path)
}

/// Replaces the DACL of an existing object by the protected private one.
fn protect(path: &Path) -> io::Result<()> {
    let descriptor = Descriptor::new()?;
    let dacl = descriptor.dacl()?;
    let name = wide(path)?;
    // SAFETY: `name` is NUL-terminated; `dacl` points into `descriptor`, which is alive; the
    // owner, group and SACL are not set.
    let status = unsafe {
        SetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(dacl),
            None,
        )
    };
    win32(status)
}

pub(crate) fn open_private_file(path: &Path, mode: OpenMode) -> io::Result<File> {
    let (access, disposition) = match mode {
        OpenMode::Create => (FILE_GENERIC_WRITE.0, OPEN_ALWAYS),
        OpenMode::CreateNew => (FILE_GENERIC_WRITE.0, CREATE_NEW),
        // Append: no right to write at an arbitrary offset, as `std` does it.
        OpenMode::CreateNewAppend => (FILE_GENERIC_WRITE.0 & !FILE_WRITE_DATA.0, CREATE_NEW),
        OpenMode::CreateTruncate => (FILE_GENERIC_WRITE.0, CREATE_ALWAYS),
    };
    let descriptor = Descriptor::new()?;
    let attributes = descriptor.attributes();
    let name = wide(path)?;
    // SAFETY: `name` is NUL-terminated and outlives the call; `attributes` points at a
    // descriptor that `descriptor` keeps alive; there is no template file.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            Some(&attributes),
            disposition,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(io_error)?;
    // SAFETY: `handle` is a valid file handle that nothing else owns; the `File` takes it.
    Ok(unsafe { File::from_raw_handle(handle.0) })
}

pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide(from)?, wide(to)?);
    // SAFETY: both strings are NUL-terminated and outlive the call. Without
    // `MOVEFILE_REPLACE_EXISTING` an existing target is refused with a "file exists" error,
    // and without `MOVEFILE_COPY_ALLOWED` the move is one atomic rename on one volume.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
    }
    .map_err(io_error)
}

/// The access token's user, kept with the buffer its SID points into.
struct CurrentUser {
    buffer: Vec<u64>,
}

impl CurrentUser {
    fn query() -> io::Result<Self> {
        let mut token = HANDLE::default();
        // SAFETY: the pseudo handle of the current process needs no closing; `token` is a
        // valid out pointer.
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
            .map_err(io_error)?;
        let result = Self::query_token(token);
        // SAFETY: `token` was opened above and is closed once.
        unsafe {
            let _ = CloseHandle(token);
        }
        result
    }

    fn query_token(token: HANDLE) -> io::Result<Self> {
        let mut needed = 0u32;
        // SAFETY: a size query: no buffer, zero length, valid out pointer. It fails with
        // "insufficient buffer" and reports the size.
        let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
        if needed == 0 {
            return Err(io::Error::last_os_error());
        }
        // `u64` elements give the buffer the alignment `TOKEN_USER` needs.
        let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
        // SAFETY: the buffer is writable for `needed` bytes (rounded up) and `needed` is valid.
        unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buffer.as_mut_ptr().cast()),
                needed,
                &mut needed,
            )
        }
        .map_err(io_error)?;
        Ok(Self { buffer })
    }

    fn sid(&self) -> PSID {
        // SAFETY: `query_token` filled the buffer with a `TOKEN_USER`, correctly aligned.
        unsafe { (*self.buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

fn same_sid(a: PSID, b: PSID) -> bool {
    // SAFETY: both are valid SIDs that outlive the call.
    unsafe { EqualSid(a, b) }.is_ok()
}

pub(crate) fn is_owner_only(path: &Path) -> io::Result<bool> {
    let name = wide(path)?;
    let mut owner = PSID::default();
    let mut dacl: *mut ACL = ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `name` is NUL-terminated; the out pointers are valid. On success `owner` and
    // `dacl` point into the descriptor `sd`, which is freed by `_free` after their last use.
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut dacl),
            None,
            &mut sd,
        )
    };
    win32(status)?;
    let _free = Local(sd.0);

    let mut control = 0u16;
    let mut revision = 0u32;
    // SAFETY: `sd` is the valid descriptor returned above; the out pointers are valid.
    unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut revision) }.map_err(io_error)?;
    // Inherited entries would still apply; a missing DACL grants everyone everything.
    if control & SE_DACL_PROTECTED.0 == 0 || dacl.is_null() {
        return Ok(false);
    }

    let mut size = ACL_SIZE_INFORMATION::default();
    // SAFETY: `dacl` is a valid ACL; `size` is writable for the length given.
    unsafe {
        GetAclInformation(
            dacl,
            ptr::from_mut(&mut size).cast(),
            size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    }
    .map_err(io_error)?;
    if size.AceCount != 1 {
        return Ok(false);
    }
    let mut ace: *mut c_void = ptr::null_mut();
    // SAFETY: the ACL has one entry, index 0; the out pointer is valid.
    unsafe { GetAce(dacl, 0, &mut ace) }.map_err(io_error)?;
    // SAFETY: `GetAce` returned a pointer to the ACE inside `dacl`; every ACE starts with an
    // `ACE_HEADER`.
    if unsafe { (*ace.cast::<ACE_HEADER>()).AceType } != ACCESS_ALLOWED_ACE_TYPE {
        return Ok(false);
    }
    // SAFETY: the ACE is an `ACCESS_ALLOWED_ACE`, whose SID starts at `SidStart`.
    let ace_sid =
        PSID(unsafe { ptr::addr_of_mut!((*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart) }.cast());

    // The owner must be the current user, and the one entry must name the owner
    // (OWNER_RIGHTS) or that user: not the Administrators group an elevated process may own.
    let user = CurrentUser::query()?;
    if !same_sid(owner, user.sid()) {
        return Ok(false);
    }
    let mut owner_rights = PSID::default();
    // SAFETY: a static NUL-terminated string and a valid out pointer; the SID is freed by
    // `_owner_rights`.
    unsafe { ConvertStringSidToSidW(w!("S-1-3-4"), &mut owner_rights) }.map_err(io_error)?;
    let _owner_rights = Local(owner_rights.0);
    Ok(same_sid(ace_sid, owner_rights) || same_sid(ace_sid, user.sid()))
}
