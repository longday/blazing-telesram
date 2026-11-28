//! Unix half: safe `std::os::unix` extension traits; the one `unsafe` is the `renameat2`
//! call (Linux), which `std` does not offer.

use crate::OpenMode;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

const DIR_MODE: u32 = 0o700;
const FILE_MODE: u32 = 0o600;

pub(crate) fn create_private_dir_all(path: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(DIR_MODE)
        .create(path)
}

pub(crate) fn ensure_private_dir(path: &Path) -> io::Result<()> {
    ensure_mode(path, DIR_MODE)
}

pub(crate) fn ensure_private_file(path: &Path) -> io::Result<()> {
    ensure_mode(path, FILE_MODE)
}

/// Sets `mode` unless the permission bits already are exactly `mode`.
fn ensure_mode(path: &Path, mode: u32) -> io::Result<()> {
    if fs::metadata(path)?.mode() & 0o777 == mode {
        return Ok(());
    }
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

pub(crate) fn open_private_file(path: &Path, mode: OpenMode) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).mode(FILE_MODE);
    match mode {
        OpenMode::Create => options.create(true).truncate(false),
        OpenMode::CreateNew => options.create_new(true),
        OpenMode::CreateNewAppend => options.append(true).create_new(true),
        OpenMode::CreateTruncate => options.create(true).truncate(true),
    };
    options.open(path)
}

pub(crate) fn is_owner_only(path: &Path) -> io::Result<bool> {
    Ok(fs::metadata(path)?.mode() & 0o077 == 0)
}

#[cfg(target_os = "linux")]
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path = |path: &Path| {
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))
    };
    let (from, to) = (c_path(from)?, c_path(to)?);
    // SAFETY: both pointers come from `CString`s that outlive the call, and the kernel only
    // reads the NUL-terminated paths. The other arguments are plain integers; `renameat2` has
    // no libc wrapper in the `libc` crate, hence the raw syscall.
    let rc = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD as libc::c_long,
            from.as_ptr(),
            libc::AT_FDCWD as libc::c_long,
            to.as_ptr(),
            libc::RENAME_NOREPLACE as libc::c_long,
        )
    };
    if rc == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the file system cannot rename without replacing",
        )),
        _ => Err(error),
    }
}
