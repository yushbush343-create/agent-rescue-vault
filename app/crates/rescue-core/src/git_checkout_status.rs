//! Explicit, bounded read-only observation of a normal local Git checkout.
//!
//! No Git process, config, attributes, hooks, filters, ref resolution, object
//! store, credentials or remote are opened. A raw worktree blob comparison
//! is not Git porcelain status: staged changes, untracked files, executable
//! bit differences, filters and worktree/index races may affect actual status.
//! Never report "clean" or use these observations as a checkout/write grant.

use crate::git_index::{ConflictPath, ObjectFormat};
use std::{io, path::Path};

pub const MAX_TRACKED_PATHS: usize = 4096;
pub const MAX_TRACKED_FILE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TRACKED_TOTAL_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckoutStatus {
    /// Checksum-verified index reports actual conflict stages.
    IndexConflictObserved,
    /// At least one indexed regular path differs in raw bytes or is absent.
    /// This is evidence of a possible dirty checkout, not Git status.
    TrackedDifferenceObserved,
    /// No difference was established by these limited observations. There
    /// is intentionally no clean state: staged/untracked status is unknown.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackedPathState {
    RawBytesMatchIndex,
    RawBytesDifferFromIndex,
    Missing,
    /// Unsupported mode/flags/path, access error, mutation or quota.
    Unknown,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TrackedPathObservation {
    pub path: String,
    pub state: TrackedPathState,
}

#[derive(Debug)]
pub struct CheckoutReport {
    pub status: CheckoutStatus,
    pub index_entries: usize,
    pub conflicts: Vec<ConflictPath>,
    pub tracked: Vec<TrackedPathObservation>,
}

#[cfg(not(unix))]
pub fn inspect_checkout(_root: &Path, _format: ObjectFormat) -> io::Result<CheckoutReport> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "safe descriptor-relative checkout inspection is supported on Unix only",
    ))
}

#[cfg(unix)]
mod unix {
    use super::*;
    use crate::git_index::{MAX_INDEX_BYTES, inspect_checked_index};
    use gix_index::entry::{Flags, Mode};
    use std::{
        ffi::CString,
        fs::{self, File, Metadata, OpenOptions},
        io::Read,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
    };

    fn invalid(message: &'static str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, message)
    }

    fn same_file(a: &Metadata, b: &Metadata) -> bool {
        a.dev() == b.dev() && a.ino() == b.ino()
    }

    fn stable_bytes(a: &Metadata, b: &Metadata) -> bool {
        same_file(a, b)
            && a.len() == b.len()
            && a.mtime() == b.mtime()
            && a.mtime_nsec() == b.mtime_nsec()
            && a.ctime() == b.ctime()
            && a.ctime_nsec() == b.ctime_nsec()
    }

    fn selected_root(path: &Path) -> io::Result<File> {
        let selected = fs::symlink_metadata(path)?;
        if !selected.is_dir() {
            return Err(invalid("select a real checkout directory"));
        }
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)?;
        if !same_file(&selected, &dir.metadata()?) {
            return Err(invalid("checkout directory changed"));
        }
        Ok(dir)
    }

    /// One literal component relative to an already-open directory. Preflight
    /// non-following stat avoids known special files; final no-follow/nonblock
    /// open and inode checks also defend against ordinary path races.
    fn open_child(dir: &File, name: &str, directory: bool) -> io::Result<File> {
        let component = CString::new(name).map_err(|_| invalid("invalid path component"))?;
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        let result = unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                component.as_ptr(),
                stat.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: fstatat returned success and initialized the structure.
        let selected = unsafe { stat.assume_init() };
        let expected_type = if directory {
            libc::S_IFDIR
        } else {
            libc::S_IFREG
        };
        if selected.st_mode & libc::S_IFMT != expected_type {
            return Err(invalid("unsupported checkout path type"));
        }
        let mut flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
        if directory {
            flags |= libc::O_DIRECTORY;
        }
        // SAFETY: the descriptor belongs to a live File and component is a
        // NUL-terminated name; no O_CREAT or write flags.
        let fd = unsafe { libc::openat(dir.as_raw_fd(), component.as_ptr(), flags) };
        if fd < 0 {
            return Err(invalid(
                "checkout path unavailable or changed after preflight",
            ));
        }
        // SAFETY: openat returned a new owned descriptor.
        let file = unsafe { File::from_raw_fd(fd) };
        let opened = file.metadata()?;
        #[allow(clippy::unnecessary_cast)]
        if (directory && !opened.is_dir())
            || (!directory && (!opened.is_file() || opened.nlink() != 1))
            || selected.st_dev as u64 != opened.dev()
            || selected.st_ino as u64 != opened.ino()
        {
            return Err(invalid("checkout path changed while opening"));
        }
        Ok(file)
    }

    fn read_child(dir: &File, name: &str, max: usize) -> io::Result<Vec<u8>> {
        let file = open_child(dir, name, false)?;
        let before = file.metadata()?;
        if before.len() > max as u64 {
            return Err(invalid("checkout file exceeds byte quota"));
        }
        let mut bytes = Vec::new();
        (&file).take(max as u64 + 1).read_to_end(&mut bytes)?;
        let after = file.metadata()?;
        let current = open_child(dir, name, false)
            .map_err(|_| invalid("checkout file changed during bounded read"))?
            .metadata()?;
        if bytes.len() > max
            || bytes.len() as u64 != before.len()
            || !stable_bytes(&before, &after)
            || !stable_bytes(&after, &current)
        {
            return Err(invalid("checkout file changed during bounded read"));
        }
        Ok(bytes)
    }

    fn valid_path(raw: &[u8]) -> io::Result<&str> {
        let path = std::str::from_utf8(raw).map_err(|_| invalid("non-UTF-8 index path"))?;
        let mut parts = 0;
        for part in path.split('/') {
            parts += 1;
            if parts > 32
                || part.is_empty()
                || part.len() > 255
                || matches!(part, "." | "..")
                || part.eq_ignore_ascii_case(".git")
                || part.chars().any(|c| {
                    c.is_control()
                        || matches!(c, '\\' | ':' | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
            {
                return Err(invalid("unsafe index path for checkout observation"));
            }
        }
        Ok(path)
    }

    fn read_tracked(root: &File, path: &str, max: usize) -> io::Result<Vec<u8>> {
        let mut current = root.try_clone()?;
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return read_child(&current, part, max);
            }
            current = open_child(&current, part, true)?;
        }
        Err(invalid("invalid empty tracked path"))
    }

    fn observe(
        root: &File,
        path: &str,
        entry: &gix_index::Entry,
        kind: gix_hash::Kind,
        budget: &mut usize,
    ) -> TrackedPathState {
        use TrackedPathState::*;
        if !matches!(entry.mode, Mode::FILE | Mode::FILE_EXECUTABLE)
            || entry
                .flags
                .intersects(Flags::SKIP_WORKTREE | Flags::INTENT_TO_ADD | Flags::ASSUME_VALID)
            || *budget == 0
        {
            return Unknown;
        }
        let max = (*budget).min(MAX_TRACKED_FILE_BYTES);
        let bytes = match read_tracked(root, path, max) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Missing,
            Err(_) => {
                // Conservatively charge the full attempted allowance on a
                // failure; a racing source could have consumed it before error.
                *budget -= max;
                return Unknown;
            }
        };
        *budget -= bytes.len();
        let mut hasher = gix_hash::hasher(kind);
        hasher.update(format!("blob {}\0", bytes.len()).as_bytes());
        hasher.update(&bytes);
        match hasher.try_finalize() {
            Ok(id) if id.as_slice() == entry.id.as_slice() => RawBytesMatchIndex,
            Ok(_) => RawBytesDifferFromIndex,
            Err(_) => Unknown,
        }
    }

    pub(super) fn inspect(root_path: &Path, format: ObjectFormat) -> io::Result<CheckoutReport> {
        let root = selected_root(root_path)?;
        // Explicitly reject .git files (linked worktrees) and symlinked Git
        // directories. No discovery through parent repositories or Git config.
        let git = open_child(&root, ".git", true)?;
        let index = read_child(&git, "index", MAX_INDEX_BYTES)?;
        let (report, state) = inspect_checked_index(&index, format)?;
        if report.entries > MAX_TRACKED_PATHS {
            return Err(invalid("checkout index entry limit exceeded"));
        }
        let kind = match format {
            ObjectFormat::Sha1 => gix_hash::Kind::Sha1,
            ObjectFormat::Sha256 => gix_hash::Kind::Sha256,
        };
        let mut budget = MAX_TRACKED_TOTAL_BYTES;
        let mut tracked = Vec::new();
        for entry in state.entries() {
            let path = valid_path(entry.path(&state).as_ref())?;
            if entry.stage_raw() == 0 {
                tracked.push(TrackedPathObservation {
                    path: path.to_owned(),
                    state: observe(&root, path, entry, kind, &mut budget),
                });
            }
        }
        // Refuse a changed index/root rather than attributing observations to
        // another repository generation. This does not make all worktree
        // observations atomic; callers still may not infer checkout grants.
        if read_child(&git, "index", MAX_INDEX_BYTES)? != index
            || !same_file(
                &git.metadata()?,
                &open_child(&root, ".git", true)?.metadata()?,
            )
            || !same_file(&root.metadata()?, &selected_root(root_path)?.metadata()?)
        {
            return Err(invalid("checkout changed during inspection"));
        }
        let status = if !report.conflicts.is_empty() {
            CheckoutStatus::IndexConflictObserved
        } else if tracked.iter().any(|row| {
            matches!(
                row.state,
                TrackedPathState::Missing | TrackedPathState::RawBytesDifferFromIndex
            )
        }) {
            CheckoutStatus::TrackedDifferenceObserved
        } else {
            CheckoutStatus::Unknown
        };
        Ok(CheckoutReport {
            status,
            index_entries: report.entries,
            conflicts: report.conflicts,
            tracked,
        })
    }
}

/// Inspect exactly one caller-selected directory with a local .git/index.
/// Supported ordinary index v2–v4 SHA-1/SHA-256; unsupported layout, invalid
/// index or unstable checkout fails rather than supplying a clean report.
#[cfg(unix)]
pub fn inspect_checkout(root: &Path, format: ObjectFormat) -> io::Result<CheckoutReport> {
    unix::inspect(root, format)
}
