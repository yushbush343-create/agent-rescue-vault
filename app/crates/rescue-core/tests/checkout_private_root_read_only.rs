#![cfg(any(target_os = "linux", target_os = "android"))]
use rescue_core::checkout_private_root::{PRIVATE_CHECKOUT_DIRECTORY, PrivateCheckoutRoot};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::Path,
};

fn private(path: &Path) {
    fs::create_dir(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn absent_existing_read_is_noncreating_and_missing_app_root_is_error() {
    let temp = tempfile::tempdir().unwrap();
    let before = fs::metadata(temp.path()).unwrap();
    assert!(
        PrivateCheckoutRoot::open_existing(temp.path())
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    assert!(!temp.path().join(PRIVATE_CHECKOUT_DIRECTORY).exists());
    let after = fs::metadata(temp.path()).unwrap();
    assert_eq!(
        (
            before.mtime(),
            before.mtime_nsec(),
            before.ctime(),
            before.ctime_nsec()
        ),
        (
            after.mtime(),
            after.mtime_nsec(),
            after.ctime(),
            after.ctime_nsec()
        )
    );
    assert!(PrivateCheckoutRoot::open_existing(&temp.path().join("missing")).is_err());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn open_existing_rejects_non_directory_dangling_link_and_permission_drift() {
    let temp = tempfile::tempdir().unwrap();
    let child = temp.path().join(PRIVATE_CHECKOUT_DIRECTORY);
    fs::write(&child, b"sentinel").unwrap();
    assert!(PrivateCheckoutRoot::open_existing(temp.path()).is_err());
    assert_eq!(fs::read(&child).unwrap(), b"sentinel");
    fs::remove_file(&child).unwrap();
    symlink(temp.path().join("missing"), &child).unwrap();
    assert!(PrivateCheckoutRoot::open_existing(temp.path()).is_err());
    assert!(
        fs::symlink_metadata(&child)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    fs::remove_file(&child).unwrap();
    private(&child);
    fs::set_permissions(&child, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(PrivateCheckoutRoot::open_existing(temp.path()).is_err());
    assert_eq!(fs::metadata(&child).unwrap().mode() & 0o777, 0o755);
    fs::set_permissions(&child, fs::Permissions::from_mode(0o700)).unwrap();
    let authority = PrivateCheckoutRoot::open_existing(temp.path())
        .unwrap()
        .unwrap();
    assert_eq!(authority.verified_path().unwrap(), child);
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o770)).unwrap();
    assert!(PrivateCheckoutRoot::open_existing(temp.path()).is_err());
    assert!(authority.verified_path().is_err());
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn reopening_existing_child_preserves_metadata_and_retained_identity_after_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    private(&app);
    let child = PrivateCheckoutRoot::prepare(&app)
        .unwrap()
        .verified_path()
        .unwrap();
    fs::write(child.join("existing"), b"keep").unwrap();
    let before = fs::metadata(&child).unwrap();
    let authority = PrivateCheckoutRoot::open_existing(&app).unwrap().unwrap();
    assert_eq!(authority.verified_path().unwrap(), child);
    let after = fs::metadata(&child).unwrap();
    assert_eq!(
        (
            before.ino(),
            before.mtime(),
            before.mtime_nsec(),
            before.ctime(),
            before.ctime_nsec()
        ),
        (
            after.ino(),
            after.mtime(),
            after.mtime_nsec(),
            after.ctime(),
            after.ctime_nsec()
        )
    );
    assert_eq!(fs::read_dir(&child).unwrap().count(), 1);
    let prior = temp.path().join("old-app");
    fs::rename(&app, &prior).unwrap();
    private(&app);
    assert!(authority.verified_path().is_err());
    assert!(PrivateCheckoutRoot::open_existing(&app).unwrap().is_none());
    assert_eq!(fs::read_dir(&app).unwrap().count(), 0);
    assert_eq!(
        fs::read(prior.join(PRIVATE_CHECKOUT_DIRECTORY).join("existing")).unwrap(),
        b"keep"
    );
}
