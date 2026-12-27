#![cfg(any(target_os = "linux", target_os = "android"))]
use rescue_core::checkout_private_root::{PRIVATE_CHECKOUT_DIRECTORY, PrivateCheckoutRoot};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    sync::{Arc, Barrier},
};

#[test]
fn fixed_owned_parent_is_private_and_concurrent_preparation_never_clobbers() {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().to_owned();
    let barrier = Arc::new(Barrier::new(2));
    let outcomes = std::thread::scope(|scope| {
        let root_path = &root_path;
        let one = barrier.clone();
        let a = scope.spawn(move || {
            one.wait();
            PrivateCheckoutRoot::prepare(root_path).unwrap()
        });
        let two = barrier.clone();
        let b = scope.spawn(move || {
            two.wait();
            PrivateCheckoutRoot::prepare(root_path).unwrap()
        });
        [a.join().unwrap(), b.join().unwrap()]
    });
    let expected = root
        .path()
        .canonicalize()
        .unwrap()
        .join(PRIVATE_CHECKOUT_DIRECTORY);
    for authority in &outcomes {
        assert_eq!(authority.verified_path().unwrap(), expected);
    }
    assert_eq!(
        fs::metadata(&expected).unwrap().permissions().mode() & 0o777,
        0o700
    );
    fs::write(expected.join("existing"), b"unchanged").unwrap();
    assert_eq!(
        PrivateCheckoutRoot::prepare(root.path())
            .unwrap()
            .verified_path()
            .unwrap(),
        expected
    );
    assert_eq!(fs::read(expected.join("existing")).unwrap(), b"unchanged");
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn invalid_root_or_child_never_follows_links_or_changes_existing_permissions() {
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let child = root.path().join(PRIVATE_CHECKOUT_DIRECTORY);
    fs::write(other.path().join("sentinel"), b"outside").unwrap();
    symlink(other.path(), &child).unwrap();
    assert!(PrivateCheckoutRoot::prepare(root.path()).is_err());
    assert!(
        fs::symlink_metadata(&child)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    fs::remove_file(&child).unwrap();
    fs::hard_link(other.path().join("sentinel"), &child).unwrap();
    assert!(PrivateCheckoutRoot::prepare(root.path()).is_err());
    assert_eq!(fs::read(&child).unwrap(), b"outside");
    fs::remove_file(&child).unwrap();
    fs::create_dir(&child).unwrap();
    fs::set_permissions(&child, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(PrivateCheckoutRoot::prepare(root.path()).is_err());
    assert_eq!(
        fs::metadata(&child).unwrap().permissions().mode() & 0o777,
        0o750
    );
    fs::remove_dir(&child).unwrap();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o770)).unwrap();
    assert!(PrivateCheckoutRoot::prepare(root.path()).is_err());
    assert!(!child.exists());
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let alias = other.path().join("root-link");
    symlink(root.path(), &alias).unwrap();
    let trailing = std::path::PathBuf::from(format!("{}/", alias.display()));
    assert!(PrivateCheckoutRoot::prepare(&trailing).is_err());
    assert!(PrivateCheckoutRoot::prepare(&root.path().join("../")).is_err());
    assert!(PrivateCheckoutRoot::prepare(std::path::Path::new(".")).is_err());
    assert!(!child.exists());
    assert_eq!(fs::read(other.path().join("sentinel")).unwrap(), b"outside");
}

#[test]
fn retained_authority_rejects_replaced_root_or_child_and_permission_drift() {
    let container = tempfile::tempdir().unwrap();
    let root = container.path().join("app");
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let auth = PrivateCheckoutRoot::prepare(&root).unwrap();
    let child = auth.verified_path().unwrap();
    fs::set_permissions(&child, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(auth.verified_path().is_err());
    fs::set_permissions(&child, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(auth.verified_path().is_ok());
    let previous_child = root.join("previous-child");
    fs::rename(&child, &previous_child).unwrap();
    let newer = PrivateCheckoutRoot::prepare(&root).unwrap();
    assert!(auth.verified_path().is_err());
    assert!(newer.verified_path().is_ok());
    assert!(previous_child.is_dir());
    let previous_root = container.path().join("previous-root");
    fs::rename(&root, &previous_root).unwrap();
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let newest = PrivateCheckoutRoot::prepare(&root).unwrap();
    assert!(newer.verified_path().is_err());
    assert!(newest.verified_path().is_ok());
    assert!(previous_root.join(PRIVATE_CHECKOUT_DIRECTORY).is_dir());
}
