use std::{
    fs,
    process::{Command, Output},
};

fn run(args: &[&str]) -> Output {
    let cwd = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .current_dir(cwd.path())
        .env_remove("AGENT_RESCUE_BRIDGE_GITHUB_TOKEN")
        .args(args)
        .output()
        .unwrap();
    assert!(fs::read_dir(cwd.path()).unwrap().next().is_none());
    output
}

#[cfg(unix)]
#[test]
fn inspect_manual_copy_prints_only_metadata_without_body() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("copied.json");
    let original = br#"{"repository":"yushbush343-create/termux-agent-bridge","issue":19,"comment_id":7123456789,"created_at":"2026-12-27T23:20:31Z","updated_at":"2026-12-27T23:20:31Z","body":"AGENT_RESULT | Chat BBT | private advisory fixture"}"#;
    fs::write(&file, original).unwrap();
    let output = run(&["inspect-bridge-observation", file.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("\"label\":\"chat_bbt\""));
    assert!(text.contains("\"kind\":\"result\""));
    assert!(text.contains("\"comment_id\":7123456789"));
    assert!(!text.contains("private advisory fixture"));
    assert!(!text.contains("\"body\""));
    assert!(output.stderr.is_empty());
    assert_eq!(fs::read(&file).unwrap(), original);
}

#[test]
fn credential_or_extra_args_never_authorize_a_read() {
    for args in [
        vec!["read-bridge-comment", "18", "123"],
        vec![
            "read-bridge-comment",
            "18",
            "123",
            "bad",
            "--token",
            "secret-canary",
        ],
        vec!["preview-bridge-comment", "18", "123", "secret-canary"],
    ] {
        let result = run(&args);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("secret-canary"));
    }
}

#[cfg(all(
    feature = "bridge-github-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
#[test]
fn valid_preview_and_invalid_confirmation_never_require_network() {
    let preview = run(&["preview-bridge-comment", "18", "123"]);
    assert!(preview.status.success());
    let stdout = String::from_utf8(preview.stdout).unwrap();
    assert!(stdout.contains(
        "https://api.github.com/repos/yushbush343-create/termux-agent-bridge/issues/comments/123"
    ));
    let digest = stdout
        .lines()
        .find_map(|l| l.strip_prefix("Review digest: "))
        .unwrap();
    assert_eq!(digest.len(), 64);
    let wrong = run(&["read-bridge-comment", "19", "123", digest, "--confirm-read"]);
    assert!(!wrong.status.success());
    assert!(wrong.stdout.is_empty());
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("review digest"));
    let missing = run(&["read-bridge-comment", "18", "123", digest, "--confirm-read"]);
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("host-only bridge credential"));
}

#[cfg(not(all(
    feature = "bridge-github-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
)))]
#[test]
fn default_binary_disables_network_adapter() {
    let preview = run(&["preview-bridge-comment", "18", "123"]);
    assert!(!preview.status.success());
    assert!(preview.stdout.is_empty());
    assert!(String::from_utf8_lossy(&preview.stderr).contains("not enabled"));
}
