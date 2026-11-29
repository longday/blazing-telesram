//! Per-account locations under the runtime directory, and safe names for saved files.

use crate::model::UserId;
use bt_platform::OpenMode;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// Makes `raw` safe as a single path component: everything outside `[A-Za-z0-9_-]`
/// (including `.` and `/`) becomes `%XX`, so no input can escape its directory.
pub fn escape_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn cache_path(runtime_dir: &Path, account: &UserId) -> PathBuf {
    runtime_dir
        .join("cache")
        .join(format!("{}.sqlite", escape_component(&account.0)))
}

pub fn media_dir(runtime_dir: &Path, account: &UserId) -> PathBuf {
    runtime_dir.join("media").join(escape_component(&account.0))
}

/// Name given to a download whose own name is unusable (absent, empty, only dots).
const FALLBACK_FILE_NAME: &str = "Файл";
/// Longest file name this module produces, in bytes (APFS allows 255; the room left
/// is for the ` (N)` collision suffix and the `.part` suffix).
const MAX_NAME_BYTES: usize = 200;
/// Longest extension kept when a name is shortened or numbered, dot included.
const MAX_EXT_BYTES: usize = 16;
/// Collision suffixes tried before giving up, so a broken filesystem cannot loop forever.
const MAX_ATTEMPTS: u32 = 10_000;

/// Splits `name` into stem and extension (dot included). The extension is the text from
/// the last dot when that dot is not the first byte, the text is at most
/// [`MAX_EXT_BYTES`] and holds no whitespace; otherwise it is empty (`v1.2 final` has none).
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => {
            let ext = &name[dot..];
            if ext.len() <= MAX_EXT_BYTES && !ext.contains(char::is_whitespace) {
                name.split_at(dot)
            } else {
                (name, "")
            }
        }
        _ => (name, ""),
    }
}

/// Largest prefix of `s` that is at most `max` bytes and ends on a `char` boundary.
fn cut_on_boundary(s: &str, max: usize) -> &str {
    let mut end = max.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Turns the name a server announced into one safe path component: the last component
/// after `/` and `\`, control characters and `:` replaced with `_`, whitespace and leading
/// dots trimmed, at most 200 bytes (cut on a `char` boundary, the extension kept).
/// Empty, `.`, `..`, only dots and `None` give `"Файл"`. On Windows the result also goes
/// through [`windows_safe_name`]. Idempotent.
pub fn sanitize_file_name(name: Option<&str>) -> String {
    let name = sanitize_portable(name);
    if cfg!(windows) {
        windows_safe_name(&name)
    } else {
        name
    }
}

/// The part of [`sanitize_file_name`] that every platform applies.
fn sanitize_portable(name: Option<&str>) -> String {
    let last = name.unwrap_or("").rsplit(['/', '\\']).next().unwrap_or("");
    let replaced: String = last
        .chars()
        .map(|c| if c.is_control() || c == ':' { '_' } else { c })
        .collect();
    let trimmed = replaced
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_end();
    if trimmed.is_empty() {
        return FALLBACK_FILE_NAME.to_owned();
    }
    if trimmed.len() <= MAX_NAME_BYTES {
        return trimmed.to_owned();
    }
    let (stem, ext) = split_extension(trimmed);
    let stem = cut_on_boundary(stem, MAX_NAME_BYTES - ext.len()).trim_end();
    format!("{stem}{ext}")
}

/// Characters Windows refuses in a file name, besides the control characters.
const WINDOWS_FORBIDDEN: [char; 9] = ['<', '>', ':', '"', '|', '?', '*', '/', '\\'];

/// Whether `stem` (a name up to its first dot) is a DOS device name, which Windows opens as the
/// device whatever the extension and the case: `CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`,
/// `COM1` to `COM9` and `LPT1` to `LPT9` (the superscript digits `¹²³` included).
fn is_windows_device(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    let numbered = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"));
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || matches!(
        numbered,
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

/// Makes one file name acceptable to Windows: control characters and `<>:"|?*/\` become `_`,
/// trailing dots and spaces are removed (Windows drops them silently, so the file would get
/// another name), and a DOS device stem gets a leading `_` (`CON.txt` becomes `_CON.txt`). A
/// name left empty is `"Файл"`. Pure and idempotent; [`sanitize_file_name`] applies it on Windows.
pub fn windows_safe_name(name: &str) -> String {
    let mapped: String = name
        .chars()
        .map(|c| {
            if c.is_control() || WINDOWS_FORBIDDEN.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = mapped.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return FALLBACK_FILE_NAME.to_owned();
    }
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ');
    if is_windows_device(stem) {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

/// The `n`-th candidate for a taken name: `n == 0` is `name` itself, `n == 1` is
/// `report (1).pdf` for `report.pdf`, and so on. `name` is expected to be sanitized.
pub fn unique_name(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_owned();
    }
    let (stem, ext) = split_extension(name);
    format!("{stem} ({n}){ext}")
}

/// A file being downloaded, `<name>.part` inside the destination folder. Dropping it
/// removes the file unless [`commit_partial`] has moved it to its final name, so a
/// cancel, an error, an aborted task and a panic all clean up the same way.
#[derive(Debug)]
pub struct Partial {
    path: PathBuf,
    committed: bool,
    guard: Option<fn(&Path) -> io::Result<()>>,
}

impl Partial {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Makes the cleanup ask `guard` about the folder first: when it refuses (the folder was
    /// swapped for a symlink, say) the file is left alone, because removing it by name would
    /// reach through the swapped path into a place that is not ours.
    #[must_use]
    pub fn guard_cleanup(mut self, guard: fn(&Path) -> io::Result<()>) -> Self {
        self.guard = Some(guard);
        self
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        let allowed = match (self.guard, self.path.parent()) {
            (None, _) => true,
            (Some(guard), Some(dir)) => guard(dir).is_ok(),
            (Some(_), None) => false,
        };
        if allowed {
            // Best effort: the file may already be gone, and Drop cannot report.
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn no_free_name() -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, "no free file name")
}

/// Who may read a partial file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartialMode {
    /// Owner-only from the instant the file exists (`0600` on Unix, a protected ACL on
    /// Windows): the playback copy of a voice message.
    Private,
    /// The file a user asked to save: plain `create_new`, so `0666 & !umask` on Unix and the
    /// access the folder gives on Windows. Never private: other tools of the user (and a
    /// backup) must read it.
    Ordinary,
}

/// [`create_partial_with_mode`] for an ordinary download.
pub fn create_partial(dir: &Path, name: &str) -> io::Result<(File, Partial)> {
    create_partial_with_mode(dir, name, PartialMode::Ordinary)
}

/// Creates the partial file for `name` in `dir` with `create_new`, so it never opens an
/// existing file: when `<name>.part` is taken (another download of the same name) the
/// partial becomes `<stem> (1).<ext>.part`, and so on. `name` is sanitized again here, so
/// no input can leave `dir`. A [`PartialMode::Private`] file is never readable for a moment
/// with a wider access.
pub fn create_partial_with_mode(
    dir: &Path,
    name: &str,
    mode: PartialMode,
) -> io::Result<(File, Partial)> {
    let name = sanitize_file_name(Some(name));
    for n in 0..MAX_ATTEMPTS {
        let path = dir.join(format!("{}.part", unique_name(&name, n)));
        let created = match mode {
            PartialMode::Private => bt_platform::open_private_file(&path, OpenMode::CreateNew),
            PartialMode::Ordinary => OpenOptions::new().write(true).create_new(true).open(&path),
        };
        match created {
            Ok(file) => {
                return Ok((
                    file,
                    Partial {
                        path,
                        committed: false,
                        guard: None,
                    },
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(no_free_name())
}

/// Gives the file `from` the name `to` without ever replacing `to`: fails with `AlreadyExists`
/// when `to` exists. `Ok(true)` when `from` itself became `to` (a rename: the name `from` is
/// free again), `Ok(false)` when `to` is a second name of the file (a hard link: `from` still
/// has to be removed).
type Claim<'a> = &'a dyn Fn(&Path, &Path) -> io::Result<bool>;

/// The claim of this platform. macOS: `hard_link`. Linux and Windows: the atomic
/// `rename_no_replace`, and on Linux, where a file system (vfat, some NFS or FUSE) may not
/// support it, `hard_link`. Never a copy: a copy would show an empty or half-written file under
/// the final name and leave it behind when interrupted.
#[cfg(any(target_os = "linux", windows))]
fn claim_name(from: &Path, to: &Path) -> io::Result<bool> {
    claim_by(
        from,
        to,
        &|from, to| bt_platform::rename_no_replace(from, to),
        &|from, to| fs::hard_link(from, to),
    )
}

#[cfg(not(any(target_os = "linux", windows)))]
fn claim_name(from: &Path, to: &Path) -> io::Result<bool> {
    fs::hard_link(from, to).map(|()| false)
}

/// [`claim_name`] over the two operations, so tests can make either fail.
#[cfg(any(target_os = "linux", windows, test))]
fn claim_by(
    from: &Path,
    to: &Path,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<bool> {
    match rename(from, to) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::Unsupported => link(from, to).map(|()| false),
        Err(e) => Err(e),
    }
}

/// Gives a finished partial its final name in `dir` and returns the path. The name is
/// claimed by an operation that fails when the target exists (see [`claim_name`]):
/// `report.pdf` taken gives `report (1).pdf`, then `report (2).pdf`; an existing file is never
/// replaced or changed. On success the partial name is gone. On failure no final file exists and
/// the partial is removed when `partial` drops. `name` is sanitized again here.
pub fn commit_partial(partial: Partial, dir: &Path, name: &str) -> io::Result<PathBuf> {
    commit_partial_with(partial, dir, name, &claim_name)
}

fn commit_partial_with(
    mut partial: Partial,
    dir: &Path,
    name: &str,
    claim: Claim<'_>,
) -> io::Result<PathBuf> {
    let name = sanitize_file_name(Some(name));
    for n in 0..MAX_ATTEMPTS {
        let target = dir.join(unique_name(&name, n));
        match claim(&partial.path, &target) {
            Ok(renamed) => {
                // After a rename the partial name may already belong to another download, so
                // it must not be removed; after a link it is removed here, and if that fails
                // the guard stays armed and retries on drop.
                if renamed || fs::remove_file(&partial.path).is_ok() {
                    partial.committed = true;
                }
                return Ok(target);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(no_free_name())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn escapes_separators_and_dots() {
        assert_eq!(escape_component("123_a-B"), "123_a-B");
        assert_eq!(escape_component("../x/y"), "%2E%2E%2Fx%2Fy");
        assert_eq!(escape_component("0/0/guid"), "0%2F0%2Fguid");
    }

    #[test]
    fn account_paths_are_separate() {
        let root = Path::new("/r");
        let a = UserId("1".into());
        let b = UserId("2".into());
        assert_eq!(cache_path(root, &a), Path::new("/r/cache/1.sqlite"));
        assert_ne!(cache_path(root, &a), cache_path(root, &b));
        assert_eq!(media_dir(root, &b), Path::new("/r/media/2"));
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    fn s(name: &str) -> String {
        sanitize_file_name(Some(name))
    }

    #[test]
    fn sanitize_keeps_last_component_only() {
        assert_eq!(s("../../.ssh/x"), "x");
        assert_eq!(s("a/b\\c"), "c");
        assert_eq!(s("C:\\Users\\me\\report.pdf"), "report.pdf");
        assert_eq!(s("/etc/passwd"), "passwd");
        assert_eq!(s("dir/"), FALLBACK_FILE_NAME);
        assert_eq!(s("a/.."), FALLBACK_FILE_NAME);
    }

    #[test]
    fn sanitize_replaces_control_characters_and_colon() {
        assert_eq!(s("a\0b\nc\td\u{7f}e.txt"), "a_b_c_d_e.txt");
        assert_eq!(s("12:30.txt"), "12_30.txt");
    }

    #[test]
    fn sanitize_trims_leading_dots_and_whitespace() {
        assert_eq!(s(".bashrc"), "bashrc");
        assert_eq!(s("..  hidden .txt"), "hidden .txt");
        assert_eq!(s("  report.pdf  "), "report.pdf");
        assert_eq!(s("report.pdf"), "report.pdf");
    }

    #[test]
    fn sanitize_falls_back_for_unusable_names() {
        for name in [
            None,
            Some(""),
            Some("."),
            Some(".."),
            Some("..."),
            Some("  "),
            Some("\u{3000}. ."),
        ] {
            assert_eq!(sanitize_file_name(name), FALLBACK_FILE_NAME, "{name:?}");
        }
    }

    #[test]
    fn sanitize_shortens_long_names_keeping_the_extension() {
        let out = s(&format!("{}.pdf", "a".repeat(300)));
        assert_eq!(out.len(), MAX_NAME_BYTES);
        assert!(out.ends_with(".pdf"));
        assert!(out.starts_with("aaa"));
        // A long "extension" is not kept: the whole name is cut.
        let out = s(&format!("{}.{}", "a".repeat(300), "b".repeat(40)));
        assert_eq!(out.len(), MAX_NAME_BYTES);
        assert!(out.chars().all(|c| c == 'a'));
        assert_eq!(s(&"a".repeat(MAX_NAME_BYTES)).len(), MAX_NAME_BYTES);
    }

    #[test]
    fn sanitize_cuts_multibyte_names_on_char_boundaries() {
        // 3-byte characters: the 196-byte stem budget is not a multiple of 3.
        let out = s(&format!("{}.txt", "日".repeat(100)));
        assert!(out.len() <= MAX_NAME_BYTES);
        let stem = out.strip_suffix(".txt").unwrap();
        assert_eq!(stem, "日".repeat(65));
        // No extension at all.
        let out = s(&"ж".repeat(150));
        assert_eq!(out, "ж".repeat(100));
    }

    #[test]
    fn sanitize_is_idempotent() {
        let long = format!("{}.pdf", "a ".repeat(150));
        for raw in ["../x", "a\nb", &"日".repeat(120), &long, "..", ".a.b"] {
            let once = s(raw);
            assert_eq!(s(&once), once, "{raw:?}");
        }
    }

    #[test]
    fn unique_name_numbers_before_the_extension() {
        assert_eq!(unique_name("report.pdf", 0), "report.pdf");
        assert_eq!(unique_name("report.pdf", 1), "report (1).pdf");
        assert_eq!(unique_name("report.pdf", 12), "report (12).pdf");
        assert_eq!(unique_name("archive.tar.gz", 2), "archive.tar (2).gz");
        assert_eq!(unique_name("Makefile", 1), "Makefile (1)");
        assert_eq!(unique_name("v1.2 final", 1), "v1.2 final (1)");
    }

    #[test]
    fn create_partial_makes_new_files_and_never_reuses_a_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("report.pdf.part"), b"foreign").unwrap();
        let (mut a, pa) = create_partial(dir.path(), "report.pdf").unwrap();
        let (mut b, pb) = create_partial(dir.path(), "report.pdf").unwrap();
        a.write_all(b"A").unwrap();
        b.write_all(b"B").unwrap();
        assert_eq!(pa.path(), dir.path().join("report (1).pdf.part"));
        assert_eq!(pb.path(), dir.path().join("report (2).pdf.part"));
        assert_eq!(
            fs::read(dir.path().join("report.pdf.part")).unwrap(),
            b"foreign"
        );
        assert_eq!(fs::read(pa.path()).unwrap(), b"A");
        assert_eq!(fs::read(pb.path()).unwrap(), b"B");
    }

    #[test]
    fn create_partial_stays_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (_file, partial) = create_partial(dir.path(), "../../.ssh/x").unwrap();
        assert_eq!(partial.path(), dir.path().join("x.part"));
    }

    #[test]
    fn a_private_partial_is_private_from_the_moment_it_exists() {
        let dir = tempfile::tempdir().unwrap();
        let (file, partial) =
            create_partial_with_mode(dir.path(), "a.bin", PartialMode::Private).unwrap();
        assert!(bt_platform::is_owner_only(partial.path()).unwrap());
        drop(file);
        let path = commit_partial(partial, dir.path(), "a.bin").unwrap();
        assert!(bt_platform::is_owner_only(&path).unwrap());
    }

    /// `0666 & !umask`: what a plain `create_new` gives, which the reference file is made with.
    #[cfg(unix)]
    #[test]
    fn an_ordinary_partial_has_the_usual_mode_not_a_private_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let reference = dir.path().join("reference");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&reference)
            .unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let (file, partial) = create_partial(dir.path(), "a.bin").unwrap();
        assert_eq!(mode(partial.path()), mode(&reference));
        assert_eq!(mode(partial.path()) & !0o666, 0);
        drop(file);
        let path = commit_partial(partial, dir.path(), "a.bin").unwrap();
        assert_eq!(mode(&path), mode(&reference));
    }

    #[test]
    fn create_partial_reports_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        let err = create_partial(&dir.path().join("nope"), "a.txt").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn dropping_an_uncommitted_partial_removes_it() {
        let dir = tempfile::tempdir().unwrap();
        let (file, partial) = create_partial(dir.path(), "a.txt").unwrap();
        assert_eq!(names(dir.path()), ["a.txt.part"]);
        drop(partial);
        drop(file);
        assert!(names(dir.path()).is_empty());
    }

    #[test]
    fn a_guarded_partial_is_left_alone_when_its_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let refuse: fn(&Path) -> io::Result<()> =
            |_| Err(io::Error::new(io::ErrorKind::NotADirectory, "refused"));
        let accept: fn(&Path) -> io::Result<()> = |_| Ok(());
        let (file, refused) = create_partial(dir.path(), "a.txt").unwrap();
        let refused = refused.guard_cleanup(refuse);
        let (file2, accepted) = create_partial(dir.path(), "b.txt").unwrap();
        let accepted = accepted.guard_cleanup(accept);
        drop((refused, accepted, file, file2));
        assert_eq!(names(dir.path()), ["a.txt.part"]);
    }

    #[test]
    fn commit_gives_the_final_name_and_removes_the_partial() {
        let dir = tempfile::tempdir().unwrap();
        let (mut file, partial) = create_partial(dir.path(), "report.pdf").unwrap();
        file.write_all(b"body").unwrap();
        let path = commit_partial(partial, dir.path(), "report.pdf").unwrap();
        assert_eq!(path, dir.path().join("report.pdf"));
        assert_eq!(fs::read(&path).unwrap(), b"body");
        assert_eq!(names(dir.path()), ["report.pdf"]);
    }

    #[test]
    fn commit_never_changes_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let taken = dir.path().join("report.pdf");
        std::fs::write(&taken, b"old").unwrap();
        for (n, expected) in [(1, "report (1).pdf"), (2, "report (2).pdf")] {
            let (mut file, partial) = create_partial(dir.path(), "report.pdf").unwrap();
            file.write_all(format!("new{n}").as_bytes()).unwrap();
            let path = commit_partial(partial, dir.path(), "report.pdf").unwrap();
            assert_eq!(path, dir.path().join(expected));
            assert_eq!(fs::read(&path).unwrap(), format!("new{n}").as_bytes());
            assert_eq!(fs::read(&taken).unwrap(), b"old");
        }
        assert_eq!(
            names(dir.path()),
            ["report (1).pdf", "report (2).pdf", "report.pdf"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn commit_does_not_follow_a_symlink_at_the_final_name() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        std::fs::write(&victim, b"keep").unwrap();
        std::os::unix::fs::symlink(&victim, dir.path().join("report.pdf")).unwrap();
        let (mut file, partial) = create_partial(dir.path(), "report.pdf").unwrap();
        file.write_all(b"new").unwrap();
        let path = commit_partial(partial, dir.path(), "report.pdf").unwrap();
        assert_eq!(path, dir.path().join("report (1).pdf"));
        assert_eq!(fs::read(&victim).unwrap(), b"keep");
    }

    #[test]
    fn commit_failure_leaves_no_final_file_and_no_partial() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let (mut file, partial) = create_partial(src.path(), "a.txt").unwrap();
        file.write_all(b"x").unwrap();
        let missing = dst.path().join("gone");
        let err = commit_partial(partial, &missing, "a.txt").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(!missing.exists());
        assert!(names(src.path()).is_empty());
        assert!(names(dst.path()).is_empty());
    }

    #[test]
    fn two_downloads_of_one_name_commit_to_distinct_files() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, pa) = create_partial(dir.path(), "x.bin").unwrap();
        let (mut b, pb) = create_partial(dir.path(), "x.bin").unwrap();
        a.write_all(b"A").unwrap();
        b.write_all(b"B").unwrap();
        let fb = commit_partial(pb, dir.path(), "x.bin").unwrap();
        let fa = commit_partial(pa, dir.path(), "x.bin").unwrap();
        assert_eq!(fs::read(fb).unwrap(), b"B");
        assert_eq!(fs::read(fa).unwrap(), b"A");
        assert_eq!(names(dir.path()), ["x (1).bin", "x.bin"]);
    }

    #[test]
    fn windows_safe_name_maps_forbidden_characters_to_underscores() {
        for (raw, want) in [
            ("a<b>c:d\"e|f?g*h", "a_b_c_d_e_f_g_h"),
            ("a/b\\c", "a_b_c"),
            ("tab\there\0x", "tab_here_x"),
            ("report (1).pdf", "report (1).pdf"),
            ("日本語.txt", "日本語.txt"),
        ] {
            assert_eq!(windows_safe_name(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn windows_safe_name_strips_trailing_dots_and_spaces() {
        assert_eq!(windows_safe_name("report.pdf. ."), "report.pdf");
        assert_eq!(windows_safe_name("a "), "a");
        assert_eq!(windows_safe_name("a.b. "), "a.b");
        assert_eq!(windows_safe_name(".hidden"), ".hidden");
    }

    #[test]
    fn windows_safe_name_prefixes_device_names_in_any_case_with_or_without_extension() {
        for stem in [
            "CON", "con", "Prn", "AUX", "nUL", "COM1", "com9", "LPT1", "lpt9", "COM¹", "LPT³",
            "CONIN$", "conout$",
        ] {
            assert_eq!(windows_safe_name(stem), format!("_{stem}"), "{stem}");
            assert_eq!(
                windows_safe_name(&format!("{stem}.txt")),
                format!("_{stem}.txt")
            );
            assert_eq!(
                windows_safe_name(&format!("{stem}.tar.gz")),
                format!("_{stem}.tar.gz")
            );
        }
        // Trailing dots and spaces go first, then the stem is looked at.
        assert_eq!(windows_safe_name("CON."), "_CON");
        assert_eq!(windows_safe_name("CON .txt"), "_CON .txt");
        // A name that merely starts or ends like a device is not one.
        for fine in [
            "COM0",
            "COM10",
            "CONSOLE",
            "LPT",
            "CON1",
            "com",
            "console.txt",
            "xcon.txt",
            "a.con",
            "_CON",
        ] {
            assert_eq!(windows_safe_name(fine), fine);
        }
    }

    #[test]
    fn windows_safe_name_gives_the_generic_name_when_nothing_is_left() {
        for raw in ["", ".", "...", " . "] {
            assert_eq!(windows_safe_name(raw), FALLBACK_FILE_NAME, "{raw:?}");
        }
    }

    #[test]
    fn windows_safe_name_is_idempotent_and_leaves_no_forbidden_name() {
        for raw in [
            "CON", "con.txt", "a<b>", "x. ", "COM1.", "ok.txt", "nul ", "?", "...a...",
        ] {
            let once = windows_safe_name(raw);
            assert_eq!(windows_safe_name(&once), once, "{raw:?}");
            assert!(!once.ends_with(['.', ' ']), "{once:?}");
            assert!(!once.contains(WINDOWS_FORBIDDEN), "{once:?}");
        }
    }

    #[test]
    fn sanitize_file_name_applies_the_windows_rules_only_on_windows() {
        if cfg!(windows) {
            assert_eq!(s("a<b>?.txt"), "a_b__.txt");
            assert_eq!(s("NUL.txt"), "_NUL.txt");
            assert_eq!(s("name. . "), "name");
            assert_eq!(s(&s("NUL.txt")), "_NUL.txt");
        } else {
            assert_eq!(s("a<b>?.txt"), "a<b>?.txt");
            assert_eq!(s("NUL.txt"), "NUL.txt");
            assert_eq!(s("name."), "name.");
        }
    }

    /// A claim that renames the partial, as `rename_no_replace` does, and refuses a taken name.
    fn rename_claim(from: &Path, to: &Path) -> io::Result<bool> {
        if to.symlink_metadata().is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(from, to).map(|()| true)
    }

    /// A claim that links the partial, as `hard_link` does.
    fn link_claim(from: &Path, to: &Path) -> io::Result<bool> {
        fs::hard_link(from, to).map(|()| false)
    }

    fn written_partial(dir: &Path, name: &str, body: &[u8]) -> Partial {
        let (mut file, partial) = create_partial(dir, name).unwrap();
        file.write_all(body).unwrap();
        partial
    }

    #[test]
    fn a_taken_name_moves_on_to_the_next_one_with_either_kind_of_claim() {
        let claims: [(&str, Claim<'_>); 2] = [("rename", &rename_claim), ("link", &link_claim)];
        for (label, claim) in claims {
            let dir = tempfile::tempdir().unwrap();
            let taken = dir.path().join("report.pdf");
            fs::write(&taken, b"old").unwrap();
            let partial = written_partial(dir.path(), "report.pdf", b"new");
            let path = commit_partial_with(partial, dir.path(), "report.pdf", claim).unwrap();
            assert_eq!(path, dir.path().join("report (1).pdf"), "{label}");
            assert_eq!(fs::read(&path).unwrap(), b"new", "{label}");
            assert_eq!(fs::read(&taken).unwrap(), b"old", "{label}");
            // The bytes are complete and no partial is left.
            assert_eq!(
                names(dir.path()),
                ["report (1).pdf", "report.pdf"],
                "{label}"
            );
        }
    }

    #[test]
    fn after_a_rename_the_partial_name_is_not_removed_again() {
        // Another download may take the freed partial name before the guard drops.
        let dir = tempfile::tempdir().unwrap();
        let partial = written_partial(dir.path(), "a.txt", b"mine");
        let part_name = partial.path().to_path_buf();
        let claim = |from: &Path, to: &Path| {
            let claimed = rename_claim(from, to)?;
            fs::write(&part_name, b"another download")?;
            Ok(claimed)
        };
        let path = commit_partial_with(partial, dir.path(), "a.txt", &claim).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"mine");
        assert_eq!(fs::read(&part_name).unwrap(), b"another download");
    }

    #[test]
    fn an_unsupported_rename_falls_back_to_a_link_and_a_failing_link_is_the_error() {
        let unsupported =
            |_: &Path, _: &Path| -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) };

        let dir = tempfile::tempdir().unwrap();
        let partial = written_partial(dir.path(), "a.txt", b"body");
        let via_link = |from: &Path, to: &Path| {
            claim_by(from, to, &unsupported, &|from, to| fs::hard_link(from, to))
        };
        let path = commit_partial_with(partial, dir.path(), "a.txt", &via_link).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"body");
        assert_eq!(names(dir.path()), ["a.txt"]);

        let dir = tempfile::tempdir().unwrap();
        let partial = written_partial(dir.path(), "a.txt", b"body");
        let failing = |from: &Path, to: &Path| {
            claim_by(from, to, &unsupported, &|_, _| {
                Err(io::ErrorKind::PermissionDenied.into())
            })
        };
        let err = commit_partial_with(partial, dir.path(), "a.txt", &failing).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        // Nothing under the final name, no copy, and the partial is removed.
        assert!(names(dir.path()).is_empty());
    }

    #[test]
    fn claim_by_reports_a_rename_a_link_and_every_other_error() {
        let from = Path::new("from");
        let to = Path::new("to");
        let ok = |_: &Path, _: &Path| -> io::Result<()> { Ok(()) };
        let exists =
            |_: &Path, _: &Path| -> io::Result<()> { Err(io::ErrorKind::AlreadyExists.into()) };
        let unsupported =
            |_: &Path, _: &Path| -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) };
        let never = |_: &Path, _: &Path| -> io::Result<()> { panic!("no fallback expected") };
        assert!(claim_by(from, to, &ok, &never).unwrap());
        assert_eq!(
            claim_by(from, to, &exists, &never).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(!claim_by(from, to, &unsupported, &ok).unwrap());
        // A link that finds the name taken is still `AlreadyExists`, so the next name is tried.
        assert_eq!(
            claim_by(from, to, &unsupported, &exists)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
    }

    #[test]
    fn a_partial_dropped_before_the_claim_leaves_nothing_under_any_name() {
        let dir = tempfile::tempdir().unwrap();
        let partial = written_partial(dir.path(), "report.pdf", b"half of the bo");
        assert_eq!(names(dir.path()), ["report.pdf.part"]);
        drop(partial);
        assert!(names(dir.path()).is_empty());
    }
}
