//! App-owned authority for the fixed private historical checkout parent.
//!
//! The platform must supply its trusted application files root, never a
//! user-selected vault or arbitrary destination. The fixed child is created
//! without replacing any existing entry. This is OS-private storage, not
//! encryption or protection against a hostile same-UID process.
use std::{io, path::Path};

pub const PRIVATE_CHECKOUT_DIRECTORY: &str = ".checkout-private";

#[cfg(any(target_os = "linux", target_os = "android"))]
mod platform {
    use super::*;
    use std::{
        ffi::CString,
        fs::{self, File, Metadata, OpenOptions},
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
        path::{Component, PathBuf},
    };

    fn invalid(message: &'static str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidInput, message)
    }

    fn same(a: &Metadata, b: &Metadata) -> bool {
        a.dev() == b.dev() && a.ino() == b.ino()
    }

    fn owned_directory(meta: &Metadata) -> bool {
        meta.is_dir() && meta.uid() == unsafe { libc::geteuid() }
    }

    fn root_permissions_ok(
        mode: u32,
        uid: u32,
        gid: u32,
        euid: u32,
        egid: u32,
        android: bool,
    ) -> bool {
        if uid != euid {
            return false;
        }
        if mode & 0o022 == 0 {
            return true;
        }
        // Android 13 ContextImpl.getFilesDir creates directories in mode
        // 0771, retaining the process group. Android sandbox isolates apps
        // by UID; allow this exact case only if all IDs agree. Do not infer
        // trust from mode alone; caller must supply the app files directory.
        // Other vendor layouts fail closed. Child still requires mode 0700.
        android && mode & 0o7777 == 0o771 && uid == gid && gid == egid
    }

    fn trusted_directory(meta: &Metadata) -> bool {
        meta.is_dir()
            && root_permissions_ok(
                meta.mode(),
                meta.uid(),
                meta.gid(),
                unsafe { libc::geteuid() },
                unsafe { libc::getegid() },
                cfg!(target_os = "android"),
            )
    }

    fn private_directory(meta: &Metadata) -> bool {
        owned_directory(meta) && meta.mode() & 0o777 == 0o700
    }

    fn open_root(path: &Path) -> io::Result<(PathBuf, File)> {
        if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
            return Err(invalid(
                "trusted checkout app root must be absolute without traversal",
            ));
        }
        let normalized: PathBuf = path.components().collect();
        let selected = fs::symlink_metadata(&normalized)?;
        if !trusted_directory(&selected) {
            return Err(invalid(
                "trusted checkout app root must be an owned real directory",
            ));
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&normalized)?;
        let canonical = fs::canonicalize(&normalized)?;
        let opened = file.metadata()?;
        let canonical_meta = fs::symlink_metadata(&canonical)?;
        if !trusted_directory(&opened)
            || !trusted_directory(&canonical_meta)
            || !same(&selected, &opened)
            || !same(&selected, &canonical_meta)
        {
            return Err(invalid("trusted checkout app root identity changed"));
        }
        Ok((canonical, file))
    }

    fn child_name() -> CString {
        CString::new(PRIVATE_CHECKOUT_DIRECTORY).expect("fixed directory name")
    }

    fn open_child(root: &File) -> io::Result<File> {
        let name = child_name();
        let fd = unsafe {
            libc::openat(
                root.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        if !private_directory(&file.metadata()?) {
            return Err(invalid(
                "private checkout parent must be owned and mode 0700",
            ));
        }
        Ok(file)
    }

    fn child_is_absent(root: &File) -> io::Result<bool> {
        let name = child_name();
        let mut meta = std::mem::MaybeUninit::<libc::stat>::uninit();
        let rc = unsafe {
            libc::fstatat(
                root.as_raw_fd(),
                name.as_ptr(),
                meta.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc == 0 {
            return Ok(false);
        }
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::NotFound {
            Ok(true)
        } else {
            Err(error)
        }
    }

    /// Process-owned authority. No Clone, serialization, alternate child
    /// name, or arbitrary destination-path constructor.
    pub struct PrivateCheckoutRoot {
        supplied: PathBuf,
        canonical: PathBuf,
        root: File,
        child: File,
    }

    impl PrivateCheckoutRoot {
        /// Create the fixed checkout parent, or reopen the exact real owned
        /// private directory. Existing files/symlinks/permissive directories
        /// are not chmod'd, replaced, or removed.
        pub fn prepare(trusted_app_root: &Path) -> io::Result<Self> {
            let (canonical, root) = open_root(trusted_app_root)?;
            let name = child_name();
            let rc = unsafe { libc::mkdirat(root.as_raw_fd(), name.as_ptr(), 0o700) };
            if rc != 0 {
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::AlreadyExists {
                    return Err(err);
                }
            }
            let child = open_child(&root)?;
            let authority = Self {
                supplied: trusted_app_root.to_owned(),
                canonical,
                root,
                child,
            };
            authority.verified_parent()?;
            authority.root.sync_all()?;
            Ok(authority)
        }

        /// Open the fixed existing private checkout parent without creating,
        /// syncing, changing permissions, or writing any filesystem entry.
        /// Only observed absence of the fixed child in the same trusted root
        /// returns None; unsafe existing entries and missing app roots fail.
        pub fn open_existing(trusted_app_root: &Path) -> io::Result<Option<Self>> {
            let (canonical, root) = open_root(trusted_app_root)?;
            let child = match open_child(&root) {
                Ok(child) => child,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    let (fresh_canonical, fresh_root) = open_root(trusted_app_root)?;
                    if canonical != fresh_canonical
                        || !same(&root.metadata()?, &fresh_root.metadata()?)
                        || !child_is_absent(&root)?
                        || !child_is_absent(&fresh_root)?
                    {
                        return Err(invalid(
                            "private checkout parent changed during observation",
                        ));
                    }
                    return Ok(None);
                }
                Err(error) => return Err(error),
            };
            let authority = Self {
                supplied: trusted_app_root.to_owned(),
                canonical,
                root,
                child,
            };
            authority.verified_parent()?;
            Ok(Some(authority))
        }

        /// Recheck both live path identities before use. A path alone is not
        /// an enduring authority; native publication should consume the
        /// retained verified descriptor via the core checkout module.
        pub fn verified_path(&self) -> io::Result<PathBuf> {
            self.verified_parent().map(|(path, _)| path)
        }

        pub(crate) fn verified_parent(&self) -> io::Result<(PathBuf, File)> {
            let (canonical, root) = open_root(&self.supplied)?;
            if canonical != self.canonical || !same(&root.metadata()?, &self.root.metadata()?) {
                return Err(invalid("trusted checkout app root replaced"));
            }
            let current = open_child(&root)?;
            let held = self.child.metadata()?;
            let path = canonical.join(PRIVATE_CHECKOUT_DIRECTORY);
            if !private_directory(&held)
                || !same(&current.metadata()?, &held)
                || !same(&fs::symlink_metadata(&path)?, &held)
            {
                return Err(invalid("private checkout parent replaced"));
            }
            Ok((path, self.child.try_clone()?))
        }
    }

    #[cfg(test)]
    mod permission_tests {
        use super::root_permissions_ok;

        #[test]
        fn only_exact_android_owned_uid_group_allows_platform_0771() {
            const APP: u32 = 10123;
            assert!(root_permissions_ok(0o040700, APP, APP, APP, APP, false));
            assert!(!root_permissions_ok(0o040771, APP, APP, APP, APP, false));
            assert!(root_permissions_ok(0o040771, APP, APP, APP, APP, true));
            for mode in [0o040770, 0o040777, 0o040773, 0o042771, 0o040772] {
                assert!(!root_permissions_ok(mode, APP, APP, APP, APP, true));
            }
            assert!(!root_permissions_ok(0o040771, APP, APP + 1, APP, APP, true));
            assert!(!root_permissions_ok(0o040771, APP, APP, APP, APP + 1, true));
            assert!(!root_permissions_ok(0o040771, APP + 1, APP, APP, APP, true));
            assert!(!root_permissions_ok(0o040700, APP + 1, APP, APP, APP, true));
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub use platform::PrivateCheckoutRoot;

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub struct PrivateCheckoutRoot {
    _private: (),
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
impl PrivateCheckoutRoot {
    pub fn prepare(_trusted_app_root: &Path) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "private checkout root unsupported",
        ))
    }

    pub fn open_existing(_trusted_app_root: &Path) -> io::Result<Option<Self>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "private checkout root unsupported",
        ))
    }

    pub fn verified_path(&self) -> io::Result<std::path::PathBuf> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "private checkout root unsupported",
        ))
    }
}
