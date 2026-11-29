//! Owner-only files and directories, and the atomic "rename without replacing", for the
//! three crates that keep secrets or claim names on disk.
//!
//! Private objects are private from the instant they exist: on Unix the mode is given to
//! `open`/`mkdir`, on Windows the protected descriptor `D:P(A;OICI;FA;;;OW)` is given to
//! `CreateFileW`/`CreateDirectoryW`, so there is no moment with an inherited or wider access.
//! "Owner-only" means the account that owns the object. It is a protection against other
//! accounts, not against an administrator, SYSTEM, or other processes of the same user.
//! A file that must not be private (an ordinary download) is made with plain
//! [`std::fs::OpenOptions`], never with this crate.

use std::fs::File;
use std::io;
use std::path::Path;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as imp;

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as imp;

#[cfg(not(any(unix, windows)))]
compile_error!("bt-platform supports Unix and Windows only");

/// How [`open_private_file`] opens its file. Every mode opens for writing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenMode {
    /// Creates the file when missing; an existing file is opened as it is, not truncated.
    Create,
    /// Creates the file; fails with `AlreadyExists` when it exists.
    CreateNew,
    /// Like [`OpenMode::CreateNew`], and every write goes to the end of the file.
    CreateNewAppend,
    /// Creates the file or truncates an existing one.
    CreateTruncate,
}

/// Creates `path` and every missing ancestor owner-only. Only the directories this call
/// creates get the protection; an existing directory is left alone. An existing `path` is
/// success.
pub fn create_private_dir_all(path: &Path) -> io::Result<()> {
    imp::create_private_dir_all(path)
}

/// Brings the existing directory `path` to owner-only access.
pub fn ensure_private_dir(path: &Path) -> io::Result<()> {
    imp::ensure_private_dir(path)
}

/// Brings the existing file `path` to owner-only access.
pub fn ensure_private_file(path: &Path) -> io::Result<()> {
    imp::ensure_private_file(path)
}

/// Opens `path` for writing as `mode` says; a file this call creates is owner-only from the
/// instant it exists. An existing file keeps its access (see [`ensure_private_file`]).
pub fn open_private_file(path: &Path, mode: OpenMode) -> io::Result<File> {
    imp::open_private_file(path, mode)
}

/// Whether only the owner can reach `path` (Unix: no group or other bits; Windows: the DACL
/// is protected and holds exactly one allow entry, for the current user, who also owns the
/// object).
pub fn is_owner_only(path: &Path) -> io::Result<bool> {
    imp::is_owner_only(path)
}

/// Atomically renames the file `from` to `to`, failing with `AlreadyExists` when `to`
/// exists, in which case both files are unchanged. Fails with `Unsupported` when the file
/// system cannot do it (Linux: `renameat2` answered `EINVAL`, `ENOSYS` or `EOPNOTSUPP`).
#[cfg(any(target_os = "linux", windows))]
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    imp::rename_no_replace(from, to)
}

#[cfg(all(test, unix))]
mod unix_tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().mode() & 0o777
    }

    #[test]
    fn a_created_directory_and_its_created_ancestors_are_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let leaf = tmp.path().join("a/b/c");
        create_private_dir_all(&leaf).unwrap();
        assert_eq!(mode(&tmp.path().join("a")), 0o700);
        assert_eq!(mode(&tmp.path().join("a/b")), 0o700);
        assert_eq!(mode(&leaf), 0o700);
        // An existing directory is success and is left as it is.
        create_private_dir_all(&leaf).unwrap();
    }

    #[test]
    fn an_existing_ancestor_is_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let wide = tmp.path().join("wide");
        fs::DirBuilder::new().mode(0o755).create(&wide).unwrap();
        create_private_dir_all(&wide.join("new")).unwrap();
        assert_eq!(mode(&wide), 0o755);
        assert_eq!(mode(&wide.join("new")), 0o700);
    }

    #[test]
    fn ensure_private_dir_tightens_a_wide_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("d");
        fs::DirBuilder::new().mode(0o755).create(&dir).unwrap();
        assert!(!is_owner_only(&dir).unwrap());
        ensure_private_dir(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
        assert!(is_owner_only(&dir).unwrap());
        ensure_private_dir(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn ensure_private_file_tightens_a_wide_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("f");
        fs::write(&file, b"x").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        ensure_private_file(&file).unwrap();
        assert_eq!(mode(&file), 0o600);
    }

    #[test]
    fn is_owner_only_tells_private_from_shared() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("f");
        fs::write(&file, b"x").unwrap();
        for (bits, owner_only) in [
            (0o600, true),
            (0o700, true),
            (0o400, true),
            (0o640, false),
            (0o604, false),
            (0o660, false),
            (0o644, false),
            (0o777, false),
        ] {
            fs::set_permissions(&file, fs::Permissions::from_mode(bits)).unwrap();
            assert_eq!(is_owner_only(&file).unwrap(), owner_only, "{bits:o}");
        }
        assert_eq!(
            is_owner_only(&tmp.path().join("missing"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
    }

    /// Runs `body` with a permissive umask, so a file that got its mode only from the umask
    /// would be wide open; the umask is restored afterwards.
    fn with_umask_zero(body: impl FnOnce()) {
        // SAFETY: `umask` only swaps the process's file-creation mask and cannot fail.
        let previous = unsafe { libc::umask(0) };
        body();
        // SAFETY: as above.
        unsafe { libc::umask(previous) };
    }

    #[test]
    fn a_file_is_0600_from_the_moment_it_exists() {
        let tmp = tempfile::tempdir().unwrap();
        with_umask_zero(|| {
            for (n, open_mode) in [
                OpenMode::Create,
                OpenMode::CreateNew,
                OpenMode::CreateNewAppend,
                OpenMode::CreateTruncate,
            ]
            .into_iter()
            .enumerate()
            {
                let path = tmp.path().join(format!("f{n}"));
                let mut file = open_private_file(&path, open_mode).unwrap();
                assert_eq!(mode(&path), 0o600, "{open_mode:?}");
                file.write_all(b"x").unwrap();
            }
            let dir = tmp.path().join("d");
            create_private_dir_all(&dir).unwrap();
            assert_eq!(mode(&dir), 0o700);
        });
    }

    #[test]
    fn open_modes_follow_their_contract() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("f");
        let mut file = open_private_file(&path, OpenMode::CreateNew).unwrap();
        file.write_all(b"one").unwrap();
        drop(file);
        assert_eq!(
            open_private_file(&path, OpenMode::CreateNew)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            open_private_file(&path, OpenMode::CreateNewAppend)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        // Create keeps the content; the file is not truncated.
        drop(open_private_file(&path, OpenMode::Create).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"one");
        // Truncate empties it.
        drop(open_private_file(&path, OpenMode::CreateTruncate).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"");
        // Append: two handles of a new file never overwrite each other.
        let log = tmp.path().join("log");
        let mut a = open_private_file(&log, OpenMode::CreateNewAppend).unwrap();
        a.write_all(b"1").unwrap();
        let mut b = fs::OpenOptions::new().append(true).open(&log).unwrap();
        b.write_all(b"2").unwrap();
        a.write_all(b"3").unwrap();
        assert_eq!(fs::read(&log).unwrap(), b"123");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rename_no_replace_moves_onto_a_free_name() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("from");
        let to = tmp.path().join("to");
        fs::write(&from, b"body").unwrap();
        rename_no_replace(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(fs::read(&to).unwrap(), b"body");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rename_no_replace_refuses_an_existing_name_and_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("from");
        let to = tmp.path().join("to");
        fs::write(&from, b"new").unwrap();
        fs::write(&to, b"old").unwrap();
        let err = rename_no_replace(&from, &to).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&from).unwrap(), b"new");
        assert_eq!(fs::read(&to).unwrap(), b"old");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rename_no_replace_reports_a_missing_source() {
        let tmp = tempfile::tempdir().unwrap();
        let err = rename_no_replace(&tmp.path().join("nope"), &tmp.path().join("to")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
}

/// Run by the Windows hand check (tasks 8.3) and compiled by the cross-target check (1.7).
#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn created_directories_and_files_are_owner_only() {
        let tmp = tempfile::tempdir().unwrap();
        let leaf = tmp.path().join("a").join("b");
        create_private_dir_all(&leaf).unwrap();
        assert!(is_owner_only(&tmp.path().join("a")).unwrap());
        assert!(is_owner_only(&leaf).unwrap());
        let path = leaf.join("f");
        let mut file = open_private_file(&path, OpenMode::CreateNew).unwrap();
        file.write_all(b"x").unwrap();
        drop(file);
        assert!(is_owner_only(&path).unwrap());
        // The owner reads, rewrites and deletes it.
        assert_eq!(fs::read(&path).unwrap(), b"x");
        fs::remove_file(&path).unwrap();
        fs::remove_dir(&leaf).unwrap();
    }

    #[test]
    fn ensure_private_tightens_inherited_access() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("d");
        fs::create_dir(&dir).unwrap();
        let file = tmp.path().join("f");
        fs::write(&file, b"x").unwrap();
        assert!(!is_owner_only(&dir).unwrap());
        assert!(!is_owner_only(&file).unwrap());
        ensure_private_dir(&dir).unwrap();
        ensure_private_file(&file).unwrap();
        assert!(is_owner_only(&dir).unwrap());
        assert!(is_owner_only(&file).unwrap());
    }

    #[test]
    fn open_modes_follow_their_contract() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("f");
        let mut file = open_private_file(&path, OpenMode::CreateNew).unwrap();
        file.write_all(b"one").unwrap();
        drop(file);
        assert_eq!(
            open_private_file(&path, OpenMode::CreateNew)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        drop(open_private_file(&path, OpenMode::Create).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"one");
        drop(open_private_file(&path, OpenMode::CreateTruncate).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"");
    }

    #[test]
    fn rename_no_replace_moves_onto_a_free_name_and_refuses_an_existing_one() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("from");
        let to = tmp.path().join("to");
        fs::write(&from, b"new").unwrap();
        rename_no_replace(&from, &to).unwrap();
        assert!(!from.exists());
        fs::write(&from, b"other").unwrap();
        let err = rename_no_replace(&from, &to).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&from).unwrap(), b"other");
        assert_eq!(fs::read(&to).unwrap(), b"new");
    }
}

/// A path past the 260 characters of `MAX_PATH` through every entry point; on Windows the
/// direct Win32 calls need the extended-length form for it (run by the hand check 8.3,
/// compiled by the cross-target check 1.7).
#[cfg(test)]
mod long_path_tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn every_entry_point_accepts_a_path_past_260_characters() {
        let tmp = tempfile::tempdir().unwrap();
        // Three 100-character components: each is a valid name, the path is over 300 long.
        let dir = ["a", "b", "c"]
            .iter()
            .fold(tmp.path().to_path_buf(), |dir, c| dir.join(c.repeat(100)));
        let file = dir.join("f".repeat(100));
        assert!(file.as_os_str().len() > 300);

        create_private_dir_all(&dir).unwrap();
        assert!(is_owner_only(&dir).unwrap());
        assert!(is_owner_only(dir.parent().unwrap()).unwrap());
        ensure_private_dir(&dir).unwrap();

        let mut open = open_private_file(&file, OpenMode::CreateNew).unwrap();
        open.write_all(b"long").unwrap();
        drop(open);
        assert!(is_owner_only(&file).unwrap());
        ensure_private_file(&file).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"long");

        #[cfg(any(target_os = "linux", windows))]
        {
            let moved = dir.join("g".repeat(100));
            rename_no_replace(&file, &moved).unwrap();
            assert!(!file.exists());
            assert_eq!(fs::read(&moved).unwrap(), b"long");
            fs::write(&file, b"other").unwrap();
            let err = rename_no_replace(&file, &moved).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        }
    }

    #[test]
    fn a_relative_path_with_no_parent_part_still_works() {
        // `extended` must cope with a path of one component (the working directory is the
        // parent); the file is created and removed in the crate's own folder.
        let name = format!("bt-platform-relative-{}", std::process::id());
        let path = Path::new(&name);
        drop(open_private_file(path, OpenMode::CreateNew).unwrap());
        let owner_only = is_owner_only(path);
        fs::remove_file(path).unwrap();
        assert!(owner_only.unwrap());
    }
}
