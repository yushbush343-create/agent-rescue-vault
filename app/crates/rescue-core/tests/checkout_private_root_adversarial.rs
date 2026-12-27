#![cfg(any(target_os = "linux", target_os = "android"))]
use rescue_core::checkout_private_root::{PRIVATE_CHECKOUT_DIRECTORY, PrivateCheckoutRoot};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
};

fn private(path: &Path) {
    fs::create_dir(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn ancestor_alias_retarget_never_rebinds_retained_authority() {
    let temp = tempfile::tempdir().unwrap();
    let one = temp.path().join("one");
    let two = temp.path().join("two");
    private(&one);
    private(&two);
    private(&one.join("app"));
    private(&two.join("app"));
    let alias = temp.path().join("alias");
    symlink(&one, &alias).unwrap();
    let supplied = alias.join("app");
    let auth = PrivateCheckoutRoot::prepare(&supplied).unwrap();
    let original = auth.verified_path().unwrap();
    fs::write(original.join("sentinel"), b"original").unwrap();
    let alternate = PrivateCheckoutRoot::prepare(&two.join("app")).unwrap();
    let other = alternate.verified_path().unwrap();
    fs::write(other.join("sentinel"), b"other").unwrap();

    fs::remove_file(&alias).unwrap();
    symlink(&two, &alias).unwrap();
    assert!(auth.verified_path().is_err());
    assert_eq!(fs::read(original.join("sentinel")).unwrap(), b"original");
    assert_eq!(fs::read(other.join("sentinel")).unwrap(), b"other");
    assert_eq!(fs::read_dir(&original).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&other).unwrap().count(), 1);
    fs::remove_file(&alias).unwrap();
    symlink(&one, &alias).unwrap();
    assert_eq!(auth.verified_path().unwrap(), original);
}

#[test]
fn replaced_child_symlink_and_writable_root_fail_without_touching_existing_subset() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("app");
    private(&root);
    let auth = PrivateCheckoutRoot::prepare(&root).unwrap();
    let child = auth.verified_path().unwrap();
    fs::write(child.join("existing"), b"keep").unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o770)).unwrap();
    assert!(auth.verified_path().is_err());
    assert!(PrivateCheckoutRoot::prepare(&root).is_err());
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(auth.verified_path().is_ok());

    let moved = root.join("previous");
    fs::rename(&child, &moved).unwrap();
    symlink(&moved, &child).unwrap();
    assert!(auth.verified_path().is_err());
    assert!(PrivateCheckoutRoot::prepare(&root).is_err());
    assert!(
        fs::symlink_metadata(&child)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(moved.join("existing")).unwrap(), b"keep");
    fs::remove_file(&child).unwrap();
    fs::rename(&moved, root.join(PRIVATE_CHECKOUT_DIRECTORY)).unwrap();
    assert_eq!(auth.verified_path().unwrap(), child);
    assert_eq!(fs::read(child.join("existing")).unwrap(), b"keep");
}
