use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    let cwd = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .current_dir(cwd.path())
        .env_remove("OPENAI_API_KEY")
        .args(args)
        .output()
        .unwrap();
    assert!(std::fs::read_dir(cwd.path()).unwrap().next().is_none());
    output
}

#[test]
fn requires_explicit_paid_consent_without_echoing_inputs() {
    let output = run(&[
        "execute-openai-text",
        "fixture-model",
        "private-prompt",
        "32",
        "a",
    ]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let err = String::from_utf8(output.stderr).unwrap();
    assert!(err.contains("--confirm-paid-request"));
    assert!(!err.contains("private-prompt"));
}

#[test]
#[cfg(not(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
)))]
fn disabled_text_preview_fails_without_opening_file() {
    let output = run(&["preview-openai-text", "fixture-model", "missing", "32"]);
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
    fn preview(file: &str) -> String {
        let output = run(&["preview-openai-text", "fixture-model", file, "32"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(!text.contains("private prompt fixture"));
        assert!(text.contains("cost") && text.contains("OpenAI"));
        assert!(text.contains("https://api.openai.com/v1/responses"));
        assert!(text.contains("store=false") && text.contains("No project context"));
        text.lines()
            .find_map(|line| line.strip_prefix("Review digest: "))
            .unwrap()
            .to_owned()
    }
    #[test]
    fn exact_file_review_stable_then_changed_digest_refuses_before_credential() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("prompt.txt");
        std::fs::write(&file, "private prompt fixture\r\n").unwrap();
        let name = file.to_str().unwrap();
        let digest = preview(name);
        assert_eq!(digest.len(), 64);
        assert_eq!(digest, preview(name));
        let preview_with_invalid_env = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
            .env("OPENAI_API_KEY", "invalid\nsecret-fixture")
            .args(["preview-openai-text", "fixture-model", name, "32"])
            .output()
            .unwrap();
        assert!(preview_with_invalid_env.status.success());
        assert!(preview_with_invalid_env.stderr.is_empty());
        let text = String::from_utf8(preview_with_invalid_env.stdout).unwrap();
        assert!(text.contains(&digest) && !text.contains("secret-fixture"));

        let output = run(&[
            "execute-openai-text",
            "fixture-model",
            name,
            "32",
            &digest,
            "--confirm-paid-request",
        ]);
        assert!(!output.status.success());
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("OPENAI_API_KEY")
        );
        for (model, cap) in [("other-fixture-model", "32"), ("fixture-model", "64")] {
            let output = run(&[
                "execute-openai-text",
                model,
                name,
                cap,
                &digest,
                "--confirm-paid-request",
                "--show-text",
            ]);
            assert!(!output.status.success());
            let err = String::from_utf8(output.stderr).unwrap();
            assert!(err.contains("digest") && !err.contains("OPENAI_API_KEY"));
        }
        let invalid_key = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
            .env("OPENAI_API_KEY", "invalid\nsecret-fixture")
            .args([
                "execute-openai-text",
                "fixture-model",
                name,
                "32",
                &digest,
                "--confirm-paid-request",
            ])
            .output()
            .unwrap();
        assert!(!invalid_key.status.success());
        assert!(invalid_key.stdout.is_empty());
        let err = String::from_utf8(invalid_key.stderr).unwrap();
        assert!(err.contains("OPENAI_API_KEY") && !err.contains("secret-fixture"));
        std::fs::write(&file, "private prompt fixture\n").unwrap();
        assert_ne!(digest, preview(name));
        let output = run(&[
            "execute-openai-text",
            "fixture-model",
            name,
            "32",
            &digest,
            "--confirm-paid-request",
        ]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let err = String::from_utf8(output.stderr).unwrap();
        assert!(err.contains("digest") && !err.contains("OPENAI_API_KEY"));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "private prompt fixture\n"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    #[test]
    fn invalid_utf8_symlinks_and_oversize_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("prompt.txt");
        std::fs::write(&file, [255]).unwrap();
        let link = dir.path().join("alias");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        for path in [&file, &link] {
            let output = run(&[
                "preview-openai-text",
                "fixture-model",
                path.to_str().unwrap(),
                "32",
            ]);
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
        }
        std::fs::write(&file, vec![b'x'; 1024 * 1024]).unwrap();
        let output = run(&[
            "preview-openai-text",
            "fixture-model",
            file.to_str().unwrap(),
            "32",
        ]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}
