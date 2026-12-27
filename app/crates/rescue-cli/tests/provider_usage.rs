use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .env_remove("OPENAI_API_KEY")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn receipt_list_requires_explicit_directory_and_rejects_extra_flags() {
    for args in [
        vec!["list-provider-usage"],
        vec!["list-provider-usage", "private-dir-fixture", "--show-text"],
    ] {
        let output = run(&args);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let err = String::from_utf8(output.stderr).unwrap();
        assert!(err.contains("list-provider-usage RECEIPT_DIR"));
        assert!(!err.contains("private-dir-fixture"));
    }
}

#[test]
#[cfg(not(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
)))]
fn default_build_does_not_read_receipt_store() {
    let output = run(&["list-provider-usage", "private-dir-fixture"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("not enabled")
    );
}

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod enabled {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn private_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    #[test]
    fn empty_owned_private_directory_lists_nothing_without_initializing_store() {
        let dir = private_dir();
        let name = dir.path().to_str().unwrap();
        let output = run(&["list-provider-usage", name]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("Receipts: 0") && text.contains("Historical"));
        assert!(text.contains("Usage unavailable") && !text.contains(name));
        let totals = run(&["list-provider-usage", name, "--show-totals"]);
        assert!(totals.status.success());
        let totals = String::from_utf8(totals.stdout).unwrap();
        assert!(totals.contains("Usage unavailable") && !totals.contains("Checked sums"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn explicit_record_preflight_does_not_initialize_or_send_without_credential() {
        let dir = private_dir();
        let prompt = dir.path().join("prompt");
        std::fs::write(&prompt, "synthetic prompt fixture").unwrap();
        let receipt_dir = dir.path().join("receipts");
        std::fs::create_dir(&receipt_dir).unwrap();
        std::fs::set_permissions(&receipt_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let name = prompt.to_str().unwrap();
        let receipt = receipt_dir.to_str().unwrap();
        let output = run(&["preview-openai-text", "fixture-model", name, "32"]);
        assert!(output.status.success());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains("No local usage receipt by default"));
        let digest = stdout
            .lines()
            .find_map(|line| line.strip_prefix("Review digest: "))
            .unwrap();
        let execute = |digest: &str, path: &str| {
            run(&[
                "execute-openai-text",
                "fixture-model",
                name,
                "32",
                digest,
                "--confirm-paid-request",
                "--record-usage",
                path,
            ])
        };
        let missing = dir.path().join("missing");
        let failed = execute(digest, missing.to_str().unwrap());
        assert!(!failed.status.success());
        assert!(failed.stdout.is_empty());
        let err = String::from_utf8(failed.stderr).unwrap();
        assert!(err.contains("before paid request") && !err.contains("OPENAI_API_KEY"));
        assert!(!missing.exists());

        let stale = execute("wrong-digest", missing.to_str().unwrap());
        assert!(!stale.status.success());
        let err = String::from_utf8(stale.stderr).unwrap();
        assert!(err.contains("digest mismatch") && !err.contains("receipt directory"));

        let same = execute(digest, dir.path().to_str().unwrap());
        assert!(!same.status.success());
        assert!(
            String::from_utf8(same.stderr)
                .unwrap()
                .contains("must be separate")
        );

        let failed = execute(digest, receipt);
        assert!(!failed.status.success());
        assert!(failed.stdout.is_empty());
        assert!(
            String::from_utf8(failed.stderr)
                .unwrap()
                .contains("OPENAI_API_KEY")
        );
        let invalid_key = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
            .env("OPENAI_API_KEY", "invalid\nsecret-fixture")
            .args([
                "execute-openai-text",
                "fixture-model",
                name,
                "32",
                digest,
                "--confirm-paid-request",
                "--show-text",
                "--record-usage",
                receipt,
            ])
            .output()
            .unwrap();
        assert!(!invalid_key.status.success());
        assert!(invalid_key.stdout.is_empty());
        let err = String::from_utf8(invalid_key.stderr).unwrap();
        assert!(err.contains("OPENAI_API_KEY") && !err.contains("secret-fixture"));
        assert_eq!(std::fs::read_dir(&receipt_dir).unwrap().count(), 0);
        assert_eq!(
            std::fs::read_to_string(&prompt).unwrap(),
            "synthetic prompt fixture"
        );
    }

    #[test]
    fn missing_shared_alias_or_corrupt_store_is_not_reported_empty() {
        let dir = private_dir();
        let missing = dir.path().join("missing");
        let actual = dir.path().join("shared");
        std::fs::create_dir(&actual).unwrap();
        std::fs::set_permissions(&actual, std::fs::Permissions::from_mode(0o755)).unwrap();
        let alias = dir.path().join("alias");
        symlink(dir.path(), &alias).unwrap();
        for path in [&missing, &actual, &alias] {
            let output = run(&["list-provider-usage", path.to_str().unwrap()]);
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            assert!(
                !String::from_utf8(output.stderr)
                    .unwrap()
                    .contains(path.to_str().unwrap())
            );
        }
        std::fs::write(dir.path().join(".provider-usage.json"), "private-fixture").unwrap();
        let output = run(&["list-provider-usage", dir.path().to_str().unwrap()]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(
            !String::from_utf8(output.stderr)
                .unwrap()
                .contains("private-fixture")
        );
        assert!(!dir.path().join(".provider-usage-key").exists());
    }
}
