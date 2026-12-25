use std::{fs, process::Command};
fn cmd(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn preview_and_reviewed_export_are_explicit_and_no_clobber() {
    let root = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let r = root.path().to_str().unwrap();
    let v = vault.path().to_str().unwrap();
    assert!(cmd(&[r, "new", "demo", "Private title"]).status.success());
    assert!(
        cmd(&[r, "add", "demo", "task-1", "Private context"])
            .status
            .success()
    );
    let p = cmd(&[r, "preview-history", "demo"]);
    assert!(p.status.success(), "{:?}", p);
    let preview = String::from_utf8(p.stdout).unwrap();
    assert!(!preview.contains("Private title") && !preview.contains("Private context"));
    let digest = preview
        .lines()
        .next()
        .unwrap()
        .strip_prefix("Review digest: ")
        .unwrap();
    assert!(
        !cmd(&[r, "export-history", "demo", v, "Report.md", "bad"])
            .status
            .success()
    );
    assert!(!vault.path().join("Report.md").exists());
    assert!(
        cmd(&[r, "export-history", "demo", v, "Report.md", digest])
            .status
            .success()
    );
    assert!(
        fs::read_to_string(vault.path().join("Report.md"))
            .unwrap()
            .contains("task-1")
    );
    assert!(
        !cmd(&[r, "export-history", "demo", v, "Report.md", digest])
            .status
            .success()
    );
    assert!(
        cmd(&[r, "add", "demo", "task-2", "New private context"])
            .status
            .success()
    );
    assert!(
        !cmd(&[r, "export-history", "demo", v, "Stale.md", digest])
            .status
            .success()
    );
    assert!(!vault.path().join("Stale.md").exists());
}
