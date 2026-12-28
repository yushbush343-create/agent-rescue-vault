//! Host-only reviewed bridge reads and offline inspection of selected raw
//! copied observation JSON. Commands cannot create tasks, send messages, or
//! modify any project. Output is sanitized metadata JSON only after success.

use rescue_core::bridge_observation::{BridgeObservation, MAX_BRIDGE_IMPORT_BYTES};

type CliResult = Result<(), Box<dyn std::error::Error>>;

pub(super) fn command(command: &str, args: &[String]) -> CliResult {
    if command == "inspect-bridge-observation" {
        let [file] = args else {
            return Err("usage: inspect-bridge-observation FILE".into());
        };
        // Existing exact bounded regular-file inspection; generic errors omit
        // any selected path or arbitrary content.
        let bytes = super::read_regular_snapshot(file, MAX_BRIDGE_IMPORT_BYTES)
            .map_err(|_| "could not read bounded selected observation copy")?;
        let observation = BridgeObservation::parse_json(&bytes)
            .map_err(|_| "invalid copied bridge observation")?;
        return print_metadata(&observation);
    }
    host_command(command, args)
}

fn print_metadata(observation: &BridgeObservation) -> CliResult {
    let metadata = observation
        .to_metadata_json()
        .map_err(|_| "invalid bridge observation metadata")?;
    println!("{metadata}");
    Ok(())
}

#[cfg(all(
    feature = "bridge-github-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
fn host_command(command: &str, args: &[String]) -> CliResult {
    use rescue_core::bridge_github_host::{
        BridgeCommentReview, BridgeHostCredential, BridgeReadError, read_bridge_comment,
    };

    fn canonical_id(value: &str) -> Result<u64, BridgeReadError> {
        let id = value
            .parse::<u64>()
            .map_err(|_| BridgeReadError::InvalidScope)?;
        if id.to_string() != value {
            return Err(BridgeReadError::InvalidScope);
        }
        Ok(id)
    }
    match (command, args) {
        ("preview-bridge-comment", [issue, comment]) => {
            let review = BridgeCommentReview::prepare(canonical_id(issue)?, canonical_id(comment)?)?;
            println!("Review one fixed GitHub GET (no network yet)");
            println!("Endpoint: {}", review.endpoint());
            println!("Issue: {}", review.issue());
            println!("Comment: {}", review.comment());
            println!("Review digest: {}", review.digest());
            println!("Self-reported metadata only; no agent identity or task authority");
            Ok(())
        }
        ("read-bridge-comment", [issue, comment, reviewed, confirmation])
            if confirmation == "--confirm-read" =>
        {
            let review = BridgeCommentReview::prepare(canonical_id(issue)?, canonical_id(comment)?)?;
            // Never retrieve any credential before exact scope review and
            // distinct explicit confirmation. Never print the supplied digest.
            if reviewed != review.digest() {
                return Err(BridgeReadError::ReviewMismatch.into());
            }
            let credential = BridgeHostCredential::from_env()?;
            let grant = review.confirm(reviewed, credential)?;
            let observation = read_bridge_comment(grant)?;
            print_metadata(&observation)
        }
        _ => Err("usage: preview-bridge-comment ISSUE COMMENT | read-bridge-comment ISSUE COMMENT REVIEWED_DIGEST --confirm-read".into()),
    }
}

#[cfg(not(all(
    feature = "bridge-github-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
)))]
fn host_command(_: &str, _: &[String]) -> CliResult {
    Err("Host-only GitHub bridge adapter not enabled".into())
}
