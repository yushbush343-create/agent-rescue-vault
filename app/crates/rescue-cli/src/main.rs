mod bridge_github;
use rescue_core::memory_export::{render_task_history, write_new_markdown};
use rescue_core::{Project, TaskState, database::DatabaseStore as Store};
use std::path::{Path, PathBuf};
fn usage() -> &'static str {
    "usage: rescue-cli inspect-bridge-observation FILE\n       rescue-cli preview-bridge-comment ISSUE COMMENT (opt-in host only)\n       rescue-cli read-bridge-comment ISSUE COMMENT REVIEWED_DIGEST --confirm-read (one host-only GET)\n       rescue-cli probe-openai-models --confirm-read (opt-in host-only GET model catalog; OPENAI_API_KEY in environment; no generation)\n       rescue-cli preview-openai-text MODEL PROMPT_FILE MAX_OUTPUT_TOKENS\n       rescue-cli execute-openai-text MODEL PROMPT_FILE MAX_OUTPUT_TOKENS REVIEWED_DIGEST --confirm-paid-request [--show-text] [--record-usage RECEIPT_DIR]\n       rescue-cli list-provider-usage RECEIPT_DIR [--show-totals]\n       rescue-cli <store-dir> rehearse-collaboration NEW_PROJECT_ID --confirm-local-demo (new app-private project; scripted local simulation only)\n       rescue-cli <store-dir> <projects | list-sync-attempts PROJECT_ID [--show-details] | dashboard ID | new ID TITLE | add ID TASK TITLE | rename ID TASK TITLE | progress ID TASK PERCENT | transition ID TASK STATE | show ID | recover-stopped ID | show-handoff ID TASK | preview-history ID | export-history ID VAULT FILENAME DIGEST | inspect-git-index INDEX sha1|sha256 | inspect-git-checkout CHECKOUT sha1|sha256 [--show-paths] | check-public-remote OWNER REPO | inspect-public-pack OWNER REPO BRANCH REVIEWED_SHA1 | inspect-pack-response RESPONSE_FILE REVIEWED_SHA1 | inspect-public-tree OWNER REPO BRANCH REVIEWED_SHA1 | inspect-pack-tree-response RESPONSE_FILE REVIEWED_SHA1 | inspect-public-shallow-tree OWNER REPO BRANCH REVIEWED_SHA1 | inspect-pack-shallow-tree-response ADVERTISEMENT_FILE RESPONSE_FILE BRANCH REVIEWED_SHA1 | inspect-public-note OWNER REPO BRANCH REVIEWED_SHA1 PATH REVIEWED_BLOB_SHA1 | inspect-pack-shallow-note-response ADVERTISEMENT_FILE RESPONSE_FILE OWNER REPO BRANCH REVIEWED_SHA1 PATH REVIEWED_BLOB_SHA1 | compare-pack-shallow-snapshots OWNER REPO BRANCH BEFORE_AD BEFORE_RESPONSE BEFORE_SHA1 AFTER_AD AFTER_RESPONSE AFTER_SHA1 | plan-pack-shallow-note-write ADVERTISEMENT_FILE RESPONSE_FILE OWNER REPO BRANCH OLD_COMMIT PATH OLD_BLOB REPLACEMENT_FILE AUTHOR_METADATA_FILE MESSAGE_FILE | verify-pack-shallow-note-receive-report ADVERTISEMENT_FILE RESPONSE_FILE OWNER REPO BRANCH OLD_COMMIT PATH OLD_BLOB REPLACEMENT_FILE AUTHOR_METADATA_FILE MESSAGE_FILE REVIEWED_PLAN_DIGEST RECEIVE_AD_FILE REPORT_FILE | preview-pack-private-checkout AD RESPONSE OWNER REPO BRANCH SHA1 DEST_ID PATH BLOB [PATH BLOB ...] | materialize-pack-private-checkout AD RESPONSE OWNER REPO BRANCH SHA1 DEST_ID PRIVATE_PARENT REVIEWED_DIGEST PATH BLOB [PATH BLOB ...] | verify-pack-private-checkout AD RESPONSE OWNER REPO BRANCH SHA1 DEST_ID PRIVATE_PARENT REVIEWED_DIGEST PATH BLOB [PATH BLOB ...] | reconcile-note VAULT_ID NOTE_PATH BASE_REV BASE_SOURCE LOCAL_REV LOCAL_SOURCE REMOTE_REV REMOTE_SOURCE> (each reconciliation SOURCE: absent or file:PATH; author metadata file: four UTF-8 lines name/email/Unix seconds/timezone; Unix file reads only)"
}
/// Read only a caller-selected regular snapshot. Missing or inaccessible
/// files are errors, never evidence of a deleted note. The input is not
/// authenticated as a real Git snapshot, nor are separate copies atomic.
#[cfg(unix)]
fn note_source(source: &str) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>> {
    use rescue_core::note_reconciliation::MAX_RECONCILIATION_NOTE_BYTES as MAX;
    if source == "absent" {
        return Ok(None);
    }
    let path = source
        .strip_prefix("file:")
        .filter(|p| !p.is_empty())
        .ok_or("note source must be absent or file:PATH")?;
    Ok(Some(read_regular_snapshot(path, MAX)?))
}

#[cfg(unix)]
fn read_regular_snapshot(path: &str, max: usize) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use std::{
        fs,
        io::Read,
        os::unix::fs::{MetadataExt, OpenOptionsExt},
    };
    // Check before opening to avoid touching a known device, socket or pipe.
    // The descriptor checks below are still required after a path race.
    let selected = fs::symlink_metadata(path)?;
    if !selected.is_file() {
        return Err("snapshot must be a regular file, not a symlink".into());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let before = file.metadata()?;
    if !before.is_file()
        || before.len() > max as u64
        || selected.dev() != before.dev()
        || selected.ino() != before.ino()
    {
        return Err("snapshot must be a bounded regular file".into());
    }
    let mut bytes = Vec::new();
    (&file).take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err("snapshot exceeds byte quota".into());
    }
    let after = file.metadata()?;
    // Detect ordinary concurrent writes/truncation; this is not a file-system
    // transaction or proof of Git identity.
    if after.len() != before.len()
        || after.len() != bytes.len() as u64
        || after.mtime() != before.mtime()
        || after.mtime_nsec() != before.mtime_nsec()
        || after.ctime() != before.ctime()
        || after.ctime_nsec() != before.ctime_nsec()
    {
        return Err("snapshot changed while reading; select stable copies".into());
    }
    Ok(bytes)
}

#[cfg(not(unix))]
fn note_source(_source: &str) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>> {
    Err("safe note snapshot reads are supported on Unix only".into())
}

#[cfg(not(unix))]
fn read_regular_snapshot(_path: &str, _max: usize) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Err("safe snapshot reads are supported on Unix only".into())
}

/// Print metadata only after both outer-envelope and object validation succeed.
/// The selected commit object's computed ID is verified; reachable graph
/// completeness and checkout safety are deliberately not asserted.
fn print_pack_summary(
    request: &rescue_core::git_fetch::BranchFetchRequest,
    envelope: &rescue_core::git_fetch::PackEnvelope<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let pack = rescue_core::git_fetch::decode_fetch_pack(request, envelope)?;
    println!("Read-only Git pack inspection (not verified graph closure or checkout safety)");
    println!("Decoded objects: {}", pack.object_count());
    println!("Selected commit object: {}", pack.wanted_commit());
    Ok(())
}

/// Validate the complete selected root tree before exposing any bounded path
/// metadata. This intentionally does not traverse ancestors or claim a trusted
/// origin/checkout path; note contents remain in ephemeral decoder memory.
fn print_tree_summary(
    request: &rescue_core::git_fetch::BranchFetchRequest,
    envelope: &rescue_core::git_fetch::PackEnvelope<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    const MAX_PREVIEW_PATHS: usize = 20;
    let pack = rescue_core::git_fetch::decode_fetch_pack(request, envelope)?;
    let tree = rescue_core::git_tree::validate_wanted_tree(&pack)?;
    println!("Read-only selected Git tree (not verified parent history or checkout authorization)");
    if let Some(boundary) = pack.shallow_tip() {
        println!("Fetch mode: depth-one (shallow)");
        println!("Shallow boundary: {boundary}");
    } else {
        println!("Fetch mode: whole-history request");
    }
    println!("Decoded objects: {}", pack.object_count());
    println!("Selected commit: {}", tree.commit_id());
    println!("Root tree: {}", tree.root_tree_id());
    println!(
        "Tree entries (including directories): {}",
        tree.entry_count()
    );
    println!("Expanded snapshot bytes: {}", tree.expanded_bytes());
    println!("Eligible Markdown paths: {}", tree.markdown().len());
    println!("Skipped Markdown paths: {}", tree.skipped_markdown_count());
    for note in tree.markdown().iter().take(MAX_PREVIEW_PATHS) {
        println!(
            "{:?}: {} bytes; blob {}",
            note.path(),
            note.byte_count(),
            note.object_id()
        );
    }
    let remaining = tree.markdown().len().saturating_sub(MAX_PREVIEW_PATHS);
    if remaining > 0 {
        println!("{remaining} additional Markdown paths not displayed");
    }
    Ok(())
}

/// Read-only metadata from the typed source of a selected note. This is
/// deliberately not a body preview or user approval: the CLI has no confirm
/// or import operation and drops the ephemeral candidate after printing.
fn print_note_metadata(candidate: &rescue_core::git_public_snapshot::PublicGitNoteCandidate) {
    let review = candidate.review();
    let source = review.source();
    println!("Read-only selected Git note metadata (not approval or import)");
    println!("Origin: {:?}", source.origin());
    println!("Source: {:?}/{:?}", source.owner(), source.repo());
    println!("Branch: {:?}", source.branch());
    println!("Commit: {}", source.commit_id());
    println!("Root tree: {}", source.root_tree_id());
    println!("Path: {:?}", source.path());
    println!("Blob: {}", source.blob_id());
    println!("Byte count: {}", review.byte_count());
    println!("Review digest: {}", review.digest());
}

/// Read one explicitly selected offline depth-one pair and bind it as local
/// snapshot evidence only. Labels are never converted to remote attestation.
fn local_shallow_snapshot(
    ad_file: &str,
    response_file: &str,
    owner: &str,
    repo: &str,
    branch: &str,
    reviewed_oid: &str,
) -> Result<rescue_core::git_public_snapshot::VerifiedPublicGitSnapshot, Box<dyn std::error::Error>>
{
    use rescue_core::{
        git_fetch::{
            MAX_PACK_BYTES, MAX_SHALLOW_RESPONSE_OVERHEAD, decode_fetch_pack,
            prepare_shallow_branch_fetch, verify_fetch_envelope,
        },
        git_public_snapshot::VerifiedPublicGitSnapshot,
        git_remote::MAX_ADVERTISEMENT_BYTES,
    };
    let ad = read_regular_snapshot(ad_file, MAX_ADVERTISEMENT_BYTES)?;
    let request = prepare_shallow_branch_fetch(&ad, branch)?;
    if request.object_id() != reviewed_oid {
        return Err("selected branch tip changed; review the advertisement again".into());
    }
    let bytes = read_regular_snapshot(
        response_file,
        MAX_PACK_BYTES + MAX_SHALLOW_RESPONSE_OVERHEAD,
    )?;
    let pack = decode_fetch_pack(&request, &verify_fetch_envelope(&request, &bytes)?)?;
    Ok(VerifiedPublicGitSnapshot::from_local_snapshot(
        pack,
        owner,
        repo,
        branch,
        reviewed_oid,
    )?)
}

fn print_snapshot_comparison(report: &rescue_core::git_snapshot_compare::GitSnapshotComparison) {
    use rescue_core::git_snapshot_compare::GitNoteChangeKind::*;
    const MAX_PREVIEW_PATHS: usize = 20;
    println!(
        "Read-only local Git snapshot comparison (caller labels, not remote attestation; no ancestry proof)"
    );
    println!("Origin: {:?}", report.origin());
    println!("Source: {:?}/{:?}", report.owner(), report.repo());
    println!("Branch: {:?}", report.branch());
    println!("Before commit: {}", report.before_commit());
    println!("After commit: {}", report.after_commit());
    for kind in [
        Added,
        Modified,
        Deleted,
        Unchanged,
        BecameEligible,
        BecameIneligible,
    ] {
        println!("{kind:?}: {}", report.count(kind));
    }
    println!(
        "Before skipped Markdown paths: {}",
        report.before_skipped_count()
    );
    println!(
        "After skipped Markdown paths: {}",
        report.after_skipped_count()
    );
    println!("Comparison paths: {}", report.changes().len());
    for change in report.changes().iter().take(MAX_PREVIEW_PATHS) {
        println!(
            "{:?}: {:?}; before eligible blob {}; after eligible blob {}",
            change.path(),
            change.kind(),
            change.before_blob_id().unwrap_or("none"),
            change.after_blob_id().unwrap_or("none"),
        );
    }
    let remaining = report.changes().len().saturating_sub(MAX_PREVIEW_PATHS);
    if remaining > 0 {
        println!("{remaining} additional comparison paths not displayed");
    }
}

/// Count-only default summary; path metadata appears solely on explicit
/// request, with one shared cap across conflict and stage-zero paths.
/// No body, checkout root, credentials or remote data is printed.
fn print_checkout_observation(
    report: &rescue_core::git_checkout_status::CheckoutReport,
    show_paths: bool,
) {
    use rescue_core::git_checkout_status::TrackedPathState;
    const MAX_PATHS: usize = 20;
    let mut matching = 0;
    let mut differing = 0;
    let mut missing = 0;
    let mut unknown = 0;
    for row in &report.tracked {
        match row.state {
            TrackedPathState::RawBytesMatchIndex => matching += 1,
            TrackedPathState::RawBytesDifferFromIndex => differing += 1,
            TrackedPathState::Missing => missing += 1,
            TrackedPathState::Unknown => unknown += 1,
        }
    }
    println!(
        "Read-only local checkout observation (not complete Git status or remote verification)"
    );
    println!("Limits: staged, untracked, mode and filters not checked");
    println!("Observation: {:?}", report.status);
    println!("Index entries (all stages): {}", report.index_entries);
    println!("Index conflict paths: {}", report.conflicts.len());
    println!("Tracked stage-zero paths: {}", report.tracked.len());
    println!("Raw bytes matching index: {matching}");
    println!("Raw bytes differing from index: {differing}");
    println!("Tracked paths missing: {missing}");
    println!("Tracked paths unknown: {unknown}");
    if !show_paths {
        return;
    }
    let conflict_count = report.conflicts.len().min(MAX_PATHS);
    for entry in report.conflicts.iter().take(conflict_count) {
        println!(
            "{:?}: conflict; base={}, ours={}, theirs={}",
            entry.path, entry.base, entry.ours, entry.theirs
        );
    }
    for entry in report.tracked.iter().take(MAX_PATHS - conflict_count) {
        println!("{:?}: {:?}", entry.path, entry.state);
    }
    let remaining = (report.conflicts.len() + report.tracked.len()).saturating_sub(MAX_PATHS);
    if remaining > 0 {
        println!("{remaining} additional checkout paths not displayed");
    }
}

/// A metadata-only rehearsal; no approval, object/pack persistence, remote
/// receipt or body display. Exact author, message and replacement bytes are
/// selected in bounded files rather than exposing them in shell arguments.
fn print_note_write_plan(plan: &rescue_core::git_write_plan::GitNoteWritePlan) {
    let intent = plan.intent();
    println!("Offline selected-note write plan (not approval, remote attestation or execution)");
    println!("Source labels: {:?}/{:?}", intent.owner(), intent.repo());
    println!("Branch: {:?}", intent.branch());
    println!("Path: {:?}", plan.path());
    println!("Old commit: {}", intent.old_oid());
    println!("Proposed commit: {}", intent.new_oid());
    println!("Old root tree: {}", plan.root_before());
    println!("Proposed root tree: {}", plan.root_after());
    println!("Old blob: {}", plan.old_blob_id());
    println!("Proposed blob: {}", plan.new_blob_id());
    println!("Generated objects: {}", plan.objects().len());
    println!("Replacement bytes: {}", plan.replacement_body().len());
    println!(
        "Force: {}; delete: {}; create: {}",
        intent.force(),
        intent.delete(),
        intent.create()
    );
    println!("Plan digest: {}", plan.digest());
}

/// Regenerate exactly the same immutable plan for inspection or report
/// verification. No confirm step occurs until a caller supplies a prior digest.
fn local_note_write_plan(
    advertisement_file: &str,
    response_file: &str,
    replacement_file: &str,
    author_metadata_file: &str,
    message_file: &str,
    selection: rescue_core::git_write_plan::GitNoteWriteSelection<'_>,
) -> Result<rescue_core::git_write_plan::GitNoteWritePlan, Box<dyn std::error::Error>> {
    use rescue_core::{
        git_fetch::{
            MAX_PACK_BYTES, MAX_SHALLOW_RESPONSE_OVERHEAD, decode_fetch_pack,
            prepare_shallow_branch_fetch, verify_fetch_envelope,
        },
        git_remote::MAX_ADVERTISEMENT_BYTES,
        git_write_plan::{GitCommitReview, prepare_git_note_write_plan},
        memory_library::MAX_NOTE_BYTES,
    };
    const MAX_AUTHOR_FILE_BYTES: usize = 1024;
    const MAX_MESSAGE_FILE_BYTES: usize = 512;
    let ad = read_regular_snapshot(advertisement_file, MAX_ADVERTISEMENT_BYTES)?;
    let request = prepare_shallow_branch_fetch(&ad, selection.branch)?;
    if request.object_id() != selection.reviewed_old_commit {
        return Err("selected old branch tip changed; review the advertisement again".into());
    }
    let response = read_regular_snapshot(
        response_file,
        MAX_PACK_BYTES + MAX_SHALLOW_RESPONSE_OVERHEAD,
    )?;
    let pack = decode_fetch_pack(&request, &verify_fetch_envelope(&request, &response)?)?;
    let replacement = read_regular_snapshot(replacement_file, MAX_NOTE_BYTES)?;
    let replacement = std::str::from_utf8(&replacement).map_err(|_| "replacement must be UTF-8")?;
    let author = read_regular_snapshot(author_metadata_file, MAX_AUTHOR_FILE_BYTES)?;
    let author = std::str::from_utf8(&author).map_err(|_| "author metadata must be UTF-8")?;
    let mut fields = author.lines();
    let (Some(author_name), Some(author_email), Some(unix_seconds), Some(timezone), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return Err(
            "author metadata requires exactly four lines: name, email, Unix seconds, timezone"
                .into(),
        );
    };
    let unix_seconds = unix_seconds
        .parse::<i64>()
        .map_err(|_| "invalid author Unix seconds")?;
    let message = read_regular_snapshot(message_file, MAX_MESSAGE_FILE_BYTES)?;
    let message = std::str::from_utf8(&message).map_err(|_| "message must be UTF-8")?;
    Ok(prepare_git_note_write_plan(
        &pack,
        selection,
        replacement,
        GitCommitReview {
            author_name,
            author_email,
            unix_seconds,
            timezone,
            message,
        },
    )?)
}

/// Only journal metadata is returned; no paths, payloads, remote labels,
/// digests, author details, or credentials are printed. Optional detail
/// rows are newest-first and bounded independently of complete counts.
fn print_sync_attempts(
    records: &[rescue_core::memory_sync_state::SyncAttemptRecord],
    show_details: bool,
) {
    use rescue_core::memory_sync_state::{
        SyncAttemptEvidence as E, SyncAttemptStatus as S, SyncRefObservation as O,
    };
    const MAX_DETAILS: usize = 20;
    println!("Read-only historical journal, not live remote verification or proof of execution");
    println!(
        "An independently observed matching ref does not prove causality or authorize a retry"
    );
    println!(
        "A private journal lock file may be created; no attempt, key or project is initialized"
    );
    println!("Retained attempts: {}", records.len());
    for kind in [
        S::Planned,
        S::NotSent,
        S::Rejected,
        S::Uncertain,
        S::ReportAccepted,
        S::VerifiedRef,
    ] {
        println!(
            "{kind:?}: {}",
            records.iter().filter(|r| r.status() == kind).count()
        );
    }
    for kind in [
        E::LocalPlan,
        E::LocalSimulation,
        E::LocalRehearsalReport,
        E::LocalSnapshotReconciled,
        E::AuthenticatedTransport,
        E::AuthenticatedRefRead,
        E::AuthenticatedRefVerified,
    ] {
        println!(
            "{kind:?}: {}",
            records.iter().filter(|r| r.evidence() == kind).count()
        );
    }
    for observation in [
        O::NotAttempted,
        O::MatchesReviewedNew,
        O::MatchesReviewedOld,
        O::DifferentTip,
        O::MissingBranch,
        O::Unavailable,
    ] {
        println!(
            "Historical ref observation {observation:?}: {}",
            records
                .iter()
                .filter(|r| r.ref_observation() == Some(observation))
                .count()
        );
    }
    println!(
        "Historical ref observation none recorded: {}",
        records
            .iter()
            .filter(|r| r.ref_observation().is_none())
            .count()
    );
    if !show_details {
        return;
    }
    for record in records.iter().take(MAX_DETAILS) {
        println!("Sequence: {}", record.sequence());
        println!("Revision: {}", record.revision());
        println!("Association revision: {}", record.association_revision());
        println!("Status: {:?}", record.status());
        println!("Evidence: {:?}", record.evidence());
        match record.ref_observation() {
            Some(observation) => println!("Historical ref observation: {observation:?}"),
            None => println!("Historical ref observation: none recorded"),
        }
        println!(
            "Historical observed tip: {}",
            record.observed_tip().unwrap_or("none")
        );
    }
    let remaining = records.len().saturating_sub(MAX_DETAILS);
    if remaining > 0 {
        println!("{remaining} additional attempt records not displayed");
    }
}

/// Explicit bounded paired path/blob inputs only. Caller labels are never remote evidence.
fn checkout_plan_from_args(
    snapshot: &rescue_core::git_public_snapshot::VerifiedPublicGitSnapshot,
    reviewed_commit: &str,
    destination_id: &str,
    pairs: &[String],
) -> Result<rescue_core::git_checkout_rehearsal::PrivateCheckoutPlan, Box<dyn std::error::Error>> {
    use rescue_core::git_checkout_rehearsal::{
        CheckoutSelection, MAX_CHECKOUT_NOTES, prepare_private_checkout,
    };
    if pairs.is_empty() || !pairs.len().is_multiple_of(2) || pairs.len() / 2 > MAX_CHECKOUT_NOTES {
        return Err("select one to sixteen exact PATH BLOB pairs".into());
    }
    let selections = pairs
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| CheckoutSelection {
            path: &pair[0],
            blob_id: &pair[1],
        })
        .collect::<Vec<_>>();
    Ok(prepare_private_checkout(
        snapshot,
        reviewed_commit,
        destination_id,
        &selections,
    )?)
}

fn print_checkout_subset_metadata(
    manifest: &rescue_core::git_checkout_rehearsal::CheckoutManifest,
) {
    println!("Origin: {:?}", manifest.origin());
    println!("Commit: {}", manifest.commit_id());
    println!("Root tree: {}", manifest.root_tree_id());
    println!("Destination ID: {:?}", manifest.destination_id());
    println!("Selected notes: {}", manifest.entries().len());
    println!(
        "Selected bytes: {}",
        manifest
            .entries()
            .iter()
            .map(|entry| entry.byte_count())
            .sum::<usize>()
    );
}

/// CLI defense in depth: require a separate destination, not an existing
/// checkout/vault or its descendants, nor a parent holding input packets.
/// The core independently requires an owner-only real directory and
/// descriptor-relative atomic no-replace publishing. This marker check is
/// not proof a directory is app-private or that no other application owns it.
fn check_isolated_checkout_parent(
    private_parent: &Path,
    ad_file: &Path,
    response_file: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let canonical = std::fs::canonicalize(private_parent)?;
    let marker_present = |path: &Path| {
        !matches!(std::fs::symlink_metadata(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    };
    for ancestor in canonical.ancestors() {
        let git = ancestor.join(".git");
        let git_marker = match std::fs::symlink_metadata(&git) {
            Ok(meta) if meta.is_dir() => {
                ancestor == canonical
                    || ["HEAD", "config", "objects"]
                        .into_iter()
                        .any(|marker| marker_present(&git.join(marker)))
            }
            Ok(_) => true, // gitfile or symlink
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        };
        if git_marker || marker_present(&ancestor.join(".obsidian")) {
            return Err(
                "select an isolated private destination outside Git checkouts and Obsidian vaults"
                    .into(),
            );
        }
    }
    for input in [ad_file, response_file] {
        if std::fs::canonicalize(input)?.starts_with(&canonical) {
            return Err(
                "private destination must be separate from selected input packet files".into(),
            );
        }
    }
    Ok(())
}

/// Standalone, opt-in host request. No database/store path, model generation,
/// user-supplied destination, credentials in arguments, or automatic retry.
fn probe_openai_models(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args != ["--confirm-read"] {
        return Err("usage: rescue-cli probe-openai-models --confirm-read (explicitly authorize one read-only OpenAI model catalog GET; no generation)".into());
    }
    #[cfg(all(
        feature = "provider-openai-host",
        any(target_os = "linux", target_os = "windows", target_os = "macos")
    ))]
    {
        use rescue_core::provider_openai_host::{
            CatalogCompleteness, OpenAiCatalogReview, OpenAiHostCredential, observe_openai_catalog,
        };
        let review = OpenAiCatalogReview::prepare();
        // CLI consent is for the fixed reviewed request above, never for
        // arbitrary provider operations. The adapter owns the credential.
        let digest = review.digest().to_owned();
        let credential = OpenAiHostCredential::from_env().map_err(
            |_| "OPENAI_API_KEY missing or invalid; use a host/server environment credential",
        )?;
        let authorization = review.confirm(&digest, credential)?;
        let observation = observe_openai_catalog(authorization)?;
        let status = match observation.completeness() {
            CatalogCompleteness::Complete => "server reports no more pages",
            CatalogCompleteness::Partial => "server reports more pages; stopped after one",
            CatalogCompleteness::Unknown => "pagination completeness unknown",
        };
        println!("Read-only OpenAI model catalog response");
        println!("Observed model count: {}", observation.model_count());
        println!("Page status: {status}");
        println!(
            "Not evidence of account identity, inference readiness, usage, quota or provider health."
        );
        Ok(())
    }
    #[cfg(not(all(
        feature = "provider-openai-host",
        any(target_os = "linux", target_os = "windows", target_os = "macos")
    )))]
    {
        Err("OpenAI host catalog probe not enabled; requires a host build with --features provider-openai-host".into())
    }
}

/// Render inert, ASCII-only text with an independent terminal output cap.
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
fn escaped_openai_text(text: &str) -> (String, bool) {
    const MAX_ESCAPED_BYTES: usize = 16_384;
    let mut escaped = String::new();
    for ch in text.chars() {
        let piece = ch.escape_default();
        if escaped.len() + piece.len() > MAX_ESCAPED_BYTES {
            return (escaped, true);
        }
        escaped.extend(piece);
    }
    (escaped, false)
}

/// Aggregate only validated provider counters, never estimating missing
/// usage or wrapping integer totals.
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
fn checked_usage_totals(
    counters: impl IntoIterator<Item = (u64, u64, u64)>,
) -> Option<(u64, u64, u64)> {
    counters
        .into_iter()
        .try_fold((0_u64, 0_u64, 0_u64), |sum, next| {
            Some((
                sum.0.checked_add(next.0)?,
                sum.1.checked_add(next.1)?,
                sum.2.checked_add(next.2)?,
            ))
        })
}

fn list_provider_usage(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (directory, show_totals) = match args {
        [directory] => (directory, false),
        [directory, flag] if flag == "--show-totals" => (directory, true),
        _ => {
            return Err("usage: rescue-cli list-provider-usage RECEIPT_DIR [--show-totals]".into());
        }
    };
    #[cfg(all(
        feature = "provider-openai-host",
        any(target_os = "linux", target_os = "macos")
    ))]
    {
        use rescue_core::provider_usage_receipt::{ProviderUsageReceiptStore, ReportedTextStatus};
        let receipts = ProviderUsageReceiptStore::new(directory)
            .list()
            .map_err(|_| "private provider usage receipt history unavailable or invalid")?;
        let mut statuses = [0_usize; 4];
        for record in &receipts {
            statuses[match record.status() {
                ReportedTextStatus::Completed => 0,
                ReportedTextStatus::Incomplete => 1,
                ReportedTextStatus::Rejected => 2,
                ReportedTextStatus::Unknown => 3,
            }] += 1;
        }
        let known = receipts
            .iter()
            .filter(|record| record.usage().is_some())
            .count();
        println!("Historical local OpenAI metadata receipts (not live telemetry).");
        println!("Receipts: {}", receipts.len());
        println!(
            "Completed: {}; Incomplete: {}; Rejected: {}; Unknown: {}",
            statuses[0], statuses[1], statuses[2], statuses[3]
        );
        println!("Receipts with provider-reported usage: {known}");
        println!(
            "Receipts without provider-reported usage: {}",
            receipts.len() - known
        );
        if known == 0 {
            println!("Usage unavailable; absence is not zero usage.");
        } else if show_totals {
            let totals = checked_usage_totals(
                receipts
                    .iter()
                    .filter_map(|r| r.usage())
                    .map(|u| (u.input_tokens(), u.output_tokens(), u.total_tokens())),
            );
            if let Some((input, output, total)) = totals {
                println!(
                    "Checked sums for {known} recorded observations with usage: input {input}; output {output}; total {total}."
                );
            } else {
                println!("Usage sums unavailable; checked arithmetic overflow.");
            }
        }
        println!(
            "Historical observations only; not complete account usage, pricing, quota, balance, or proof of execution absence."
        );
        Ok(())
    }
    #[cfg(not(all(
        feature = "provider-openai-host",
        any(target_os = "linux", target_os = "macos")
    )))]
    {
        let _ = (directory, show_totals);
        Err("Provider usage receipts not enabled; requires Linux/macOS with --features provider-openai-host".into())
    }
}

/// Preview and execute a single caller-selected prompt. No project state is
/// loaded; content is held only in memory. Re-read on execute, then use exactly
/// those reviewed bytes (never re-open after approval).
fn openai_text_command(command: &str, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (model, prompt_file, max_tokens, approved_digest, show_text, receipt_directory) =
        match (command, args) {
            ("preview-openai-text", [model, file, tokens]) =>
                (model, file, tokens, None, false, None),
            ("execute-openai-text", [model, file, tokens, digest, confirm])
                if confirm == "--confirm-paid-request" =>
                (model, file, tokens, Some(digest), false, None),
            ("execute-openai-text", [model, file, tokens, digest, confirm, show])
                if confirm == "--confirm-paid-request" && show == "--show-text" =>
                (model, file, tokens, Some(digest), true, None),
            ("execute-openai-text", [model, file, tokens, digest, confirm, record, directory])
                if confirm == "--confirm-paid-request" && record == "--record-usage" =>
                (model, file, tokens, Some(digest), false, Some(directory)),
            ("execute-openai-text", [model, file, tokens, digest, confirm, show, record, directory])
                if confirm == "--confirm-paid-request" && show == "--show-text" && record == "--record-usage" =>
                (model, file, tokens, Some(digest), true, Some(directory)),
            _ => return Err("usage: rescue-cli preview-openai-text MODEL PROMPT_FILE MAX_OUTPUT_TOKENS | execute-openai-text MODEL PROMPT_FILE MAX_OUTPUT_TOKENS REVIEWED_DIGEST --confirm-paid-request [--show-text] [--record-usage RECEIPT_DIR]".into()),
        };
    #[cfg(all(
        feature = "provider-openai-host",
        any(target_os = "linux", target_os = "macos")
    ))]
    {
        use rescue_core::provider_openai_host::{
            MAX_OPENAI_INPUT_BYTES, OpenAiHostCredential, OpenAiTextReview, execute_openai_text,
        };
        let max_tokens: u32 = max_tokens
            .parse()
            .map_err(|_| "invalid max output token cap")?;
        let bytes = read_regular_snapshot(prompt_file, MAX_OPENAI_INPUT_BYTES)
            .map_err(|_| "prompt must be a stable bounded regular file; symlinks refused")?;
        let input = String::from_utf8(bytes).map_err(|_| "prompt must be valid UTF-8")?;
        let review = OpenAiTextReview::prepare(model, &input, max_tokens)?;
        let Some(approved_digest) = approved_digest else {
            println!("Offline OpenAI request preview; no credential read or request sent.");
            println!("Request endpoint: {}", review.endpoint());
            println!("Review digest: {}", review.digest());
            println!("Exact prompt byte count: {}", input.len());
            println!("Maximum output tokens: {max_tokens}");
            println!(
                "Execution sends your exact prompt to OpenAI and can incur cost; no pricing estimate or privacy guarantee (store=false is not a retention guarantee)."
            );
            println!(
                "Inspect your selected file yourself before approval. No project context attached; no automatic retry or fallback."
            );
            println!(
                "No local usage receipt by default. Separately opt in with --record-usage RECEIPT_DIR for metadata only (private review digest, status and reported token counts). Use an existing owner-only 0700 directory; this may create local integrity and history files."
            );
            return Ok(());
        };
        if approved_digest != review.digest() {
            return Err("review digest mismatch; preview the exact current request again before any credential read".into());
        }
        // --record-usage is separate, explicit local metadata authorization;
        // the paid request digest continues to bind only the exact HTTP body.
        // Preflight is non-mutating and the one-shot permit binds root identity.
        let receipt_permit = if let Some(directory) = receipt_directory {
            use rescue_core::provider_usage_receipt::ProviderUsageReceiptStore;
            let prompt_path = std::fs::canonicalize(prompt_file)
                .map_err(|_| "prompt path unavailable before receipt preflight")?;
            let receipt_path = std::fs::canonicalize(directory)
                .map_err(|_| "private receipt directory unavailable before paid request")?;
            if prompt_path.starts_with(&receipt_path) {
                return Err(
                    "receipt directory must be separate from the selected prompt file".into(),
                );
            }
            Some(
                ProviderUsageReceiptStore::new(directory)
                    .preflight_record()
                    .map_err(
                        |_| "private receipt directory or history invalid before paid request",
                    )?,
            )
        } else {
            None
        };
        let credential = OpenAiHostCredential::from_env().map_err(
            |_| "OPENAI_API_KEY missing or invalid; use a host/server environment credential",
        )?;
        let grant = review.confirm(approved_digest, credential)?;
        let outcome = execute_openai_text(grant)?;
        let status = outcome.status();
        let usage = outcome
            .usage()
            .map(|u| (u.input_tokens(), u.output_tokens(), u.total_tokens()));
        let displayed_text = if show_text {
            outcome.text().map(escaped_openai_text)
        } else {
            None
        };
        let recorded = receipt_permit.map(|permit| permit.record(outcome).is_ok());
        println!("OpenAI one-shot text response status: {status:?}");
        if let Some((input, output, total)) = usage {
            println!("Provider-reported input tokens: {input}");
            println!("Provider-reported output tokens: {output}");
            println!("Provider-reported total tokens: {total}");
        } else {
            println!("Provider-reported token usage unavailable.");
        }
        println!(
            "Not evidence of price, balance, quota, or agent/task completion. No automatic retry; unknown status may have incurred cost."
        );
        if let Some(recorded) = recorded {
            if recorded {
                println!("Local metadata receipt recorded.");
            } else {
                println!(
                    "Local metadata receipt unavailable after request; do not repeat the paid request to repair local history."
                );
            }
        }
        if show_text {
            if let Some((escaped, truncated)) = displayed_text {
                println!("Untrusted response text (escaped): {escaped}");
                if truncated {
                    println!("Response text display truncated at local output limit.");
                }
            } else {
                println!("No validated response text available.");
            }
        }
        Ok(())
    }
    #[cfg(not(all(
        feature = "provider-openai-host",
        any(target_os = "linux", target_os = "macos")
    )))]
    {
        let _ = (
            model,
            prompt_file,
            max_tokens,
            approved_digest,
            show_text,
            receipt_directory,
        );
        Err("OpenAI text request not enabled; requires Linux/macOS with --features provider-openai-host and safe regular-file reads".into())
    }
}

/// Explicit CLI entry for the same bounded offline rehearsal available to
/// app-private callers. Print verified summary metadata, not message bodies.
fn rehearse_collaboration(store: &Store, id: &str) -> Result<(), Box<dyn std::error::Error>> {
    println!("Scripted local simulation (no AI output, provider requests or external execution)");
    println!("A new project ID is required; committed stages remain if a later stage fails.");
    let summary = rescue_core::collaboration_demo::run(store, id)?;
    println!("{} simulated agents", summary.simulated_agents);
    println!("{} completed simulated tasks", summary.completed_tasks);
    println!("{} isolated chat entries", summary.isolated_chat_entries);
    println!("{} shared task messages", summary.shared_task_messages);
    println!("Handoff: team-developer -> {}", summary.handoff_to);
    println!(
        "Checkpoint, task state, separate histories and handoff verified after database reopen."
    );
    Ok(())
}

fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if let Some((command, rest)) = args.split_first()
        && matches!(
            command.as_str(),
            "inspect-bridge-observation" | "preview-bridge-comment" | "read-bridge-comment"
        )
    {
        return bridge_github::command(command, rest);
    }
    if let Some((command, rest)) = args.split_first()
        && command == "list-provider-usage"
    {
        return list_provider_usage(rest);
    }

    if let Some((command, rest)) = args.split_first()
        && matches!(
            command.as_str(),
            "preview-openai-text" | "execute-openai-text"
        )
    {
        return openai_text_command(command, rest);
    }

    if let Some((command, rest)) = args.split_first()
        && command == "probe-openai-models"
    {
        return probe_openai_models(rest);
    }
    let [root, command, rest @ ..] = args else {
        return Err(usage().into());
    };
    let store = Store::new(PathBuf::from(root));
    let project = match (command.as_str(), rest) {
        ("rehearse-collaboration", [id, confirmation])
            if confirmation == "--confirm-local-demo" =>
        {
            return rehearse_collaboration(&store, id);
        }
        (
            "reconcile-note",
            [
                vault,
                note_path,
                base_rev,
                base_source,
                local_rev,
                local_source,
                remote_rev,
                remote_source,
            ],
        ) => {
            use rescue_core::note_reconciliation::{NoteIdentity, NoteVersion, plan};
            let identity = NoteIdentity {
                vault_id: vault,
                path: note_path,
            };
            let base = note_source(base_source)?;
            let local = note_source(local_source)?;
            let remote = note_source(remote_source)?;
            let result = plan(
                &NoteVersion {
                    identity,
                    revision: base_rev,
                    content: base.as_deref(),
                },
                &NoteVersion {
                    identity,
                    revision: local_rev,
                    content: local.as_deref(),
                },
                &NoteVersion {
                    identity,
                    revision: remote_rev,
                    content: remote.as_deref(),
                },
            )?;
            println!(
                "Read-only selected note snapshots (not live Git status or verified ancestry)"
            );
            println!("{:?}", result.kind());
            return Ok(());
        }
        (
            "plan-pack-shallow-note-write",
            [
                advertisement_file,
                response_file,
                owner,
                repo,
                branch,
                old_commit,
                path,
                old_blob,
                replacement_file,
                author_metadata_file,
                message_file,
            ],
        ) => {
            let plan = local_note_write_plan(
                advertisement_file,
                response_file,
                replacement_file,
                author_metadata_file,
                message_file,
                rescue_core::git_write_plan::GitNoteWriteSelection {
                    owner,
                    repo,
                    branch,
                    reviewed_old_commit: old_commit,
                    path,
                    reviewed_old_blob: old_blob,
                },
            )?;
            print_note_write_plan(&plan);
            return Ok(());
        }
        (
            "verify-pack-shallow-note-receive-report",
            [
                advertisement_file,
                response_file,
                owner,
                repo,
                branch,
                old_commit,
                path,
                old_blob,
                replacement_file,
                author_metadata_file,
                message_file,
                reviewed_digest,
                receive_ad_file,
                report_file,
            ],
        ) => {
            use rescue_core::{
                git_receive_rehearsal::{
                    prepare_local_receive_pack_rehearsal, verify_local_receive_pack_report,
                },
                git_remote::MAX_ADVERTISEMENT_BYTES,
                git_write_plan::{GitNoteWriteSelection, GitWriteLease},
            };
            const MAX_REPORT_FILE_BYTES: usize = 64 * 1024;
            let plan = local_note_write_plan(
                advertisement_file,
                response_file,
                replacement_file,
                author_metadata_file,
                message_file,
                GitNoteWriteSelection {
                    owner,
                    repo,
                    branch,
                    reviewed_old_commit: old_commit,
                    path,
                    reviewed_old_blob: old_blob,
                },
            )?;
            let lease = GitWriteLease {
                owner,
                repo,
                branch,
                observed_tip: old_commit,
            };
            // The explicit input digest must match the freshly regenerated
            // reviewed intent; it is a local rehearsal binding, never a grant
            // to send or mutate anything. The receive ad independently checks
            // the old branch lease against the selected packet bytes.
            let approved = plan.confirm(reviewed_digest, lease)?;
            let receive_ad = read_regular_snapshot(receive_ad_file, MAX_ADVERTISEMENT_BYTES)?;
            let rehearsal = prepare_local_receive_pack_rehearsal(approved, lease, &receive_ad)?;
            let report = read_regular_snapshot(report_file, MAX_REPORT_FILE_BYTES)?;
            let status = verify_local_receive_pack_report(&rehearsal, &report)?;
            println!("Offline supplied receive-pack report (not ref proof or authorization)");
            println!("Report cannot independently bind the new commit or prove actual execution");
            println!("Reference: {:?}", rehearsal.reference());
            println!("Old commit: {}", rehearsal.old_oid());
            println!("Proposed commit: {}", rehearsal.new_oid());
            println!("Plan digest: {}", rehearsal.approval_digest());
            println!(
                "Generated request bytes: {}",
                rehearsal.request_bytes().len()
            );
            println!("Generated pack bytes: {}", rehearsal.pack_bytes().len());
            println!("Status: {status:?}");
            return Ok(());
        }
        (
            "preview-pack-private-checkout",
            [ad, response, owner, repo, branch, oid, dest, pairs @ ..],
        ) => {
            let snapshot = local_shallow_snapshot(ad, response, owner, repo, branch, oid)?;
            let plan = checkout_plan_from_args(&snapshot, oid, dest, pairs)?;
            println!(
                "Preview of partial historical Markdown subset (not full Git checkout; no writes)"
            );
            print_checkout_subset_metadata(plan.manifest());
            println!("Review digest: {}", plan.digest());
            return Ok(());
        }
        (
            "materialize-pack-private-checkout",
            [
                ad,
                response,
                owner,
                repo,
                branch,
                oid,
                dest,
                private_parent,
                reviewed_digest,
                pairs @ ..,
            ],
        ) => {
            let snapshot = local_shallow_snapshot(ad, response, owner, repo, branch, oid)?;
            let plan = checkout_plan_from_args(&snapshot, oid, dest, pairs)?;
            let approved = plan.confirm(reviewed_digest)?;
            let parent = Path::new(private_parent);
            check_isolated_checkout_parent(parent, Path::new(ad), Path::new(response))?;
            let result = approved.materialize(parent)?;
            println!(
                "Published isolated private Markdown subset (not full Git checkout or vault synchronization)"
            );
            print_checkout_subset_metadata(result.manifest());
            println!("Durability confirmed: {}", result.durability_confirmed());
            if !result.durability_confirmed() {
                println!(
                    "Directory was published; final durability is uncertain. Do not retry blindly."
                );
            }
            return Ok(());
        }
        (
            "verify-pack-private-checkout",
            [
                ad,
                response,
                owner,
                repo,
                branch,
                oid,
                dest,
                private_parent,
                reviewed_digest,
                pairs @ ..,
            ],
        ) => {
            let snapshot = local_shallow_snapshot(ad, response, owner, repo, branch, oid)?;
            let plan = checkout_plan_from_args(&snapshot, oid, dest, pairs)?;
            let parent = Path::new(private_parent);
            check_isolated_checkout_parent(parent, Path::new(ad), Path::new(response))?;
            let report = plan.verify_published(parent, reviewed_digest)?;
            println!(
                "Read-only point-in-time subset verification (not full Git checkout or vault synchronization)"
            );
            println!("Manifest: exact match");
            println!("Verified selected notes: {}", report.verified_notes());
            println!("Verified note bytes: {}", report.verified_bytes());
            println!("Verified directories: {}", report.verified_directories());
            return Ok(());
        }
        (
            "compare-pack-shallow-snapshots",
            [
                owner,
                repo,
                branch,
                before_ad,
                before_response,
                before_oid,
                after_ad,
                after_response,
                after_oid,
            ],
        ) => {
            let before = local_shallow_snapshot(
                before_ad,
                before_response,
                owner,
                repo,
                branch,
                before_oid,
            )?;
            let after =
                local_shallow_snapshot(after_ad, after_response, owner, repo, branch, after_oid)?;
            let report = rescue_core::git_snapshot_compare::compare_git_snapshots(
                &before, &after, before_oid, after_oid,
            )?;
            print_snapshot_comparison(&report);
            return Ok(());
        }
        ("inspect-public-note", [owner, repo, branch, reviewed_oid, path, blob]) => {
            let candidate = rescue_core::git_public_snapshot::fetch_public_git_note(
                owner,
                repo,
                branch,
                reviewed_oid,
                path,
                blob,
            )?;
            print_note_metadata(&candidate);
            return Ok(());
        }
        (
            "inspect-pack-shallow-note-response",
            [
                advertisement_file,
                response_file,
                owner,
                repo,
                branch,
                reviewed_oid,
                path,
                blob,
            ],
        ) => {
            use rescue_core::{
                git_fetch::{
                    MAX_PACK_BYTES, MAX_SHALLOW_RESPONSE_OVERHEAD, decode_fetch_pack,
                    prepare_shallow_branch_fetch, verify_fetch_envelope,
                },
                git_note_review::GitNoteSelection,
                git_public_snapshot::PublicGitNoteCandidate,
                git_remote::MAX_ADVERTISEMENT_BYTES,
            };
            let ad = read_regular_snapshot(advertisement_file, MAX_ADVERTISEMENT_BYTES)?;
            let request = prepare_shallow_branch_fetch(&ad, branch)?;
            if request.object_id() != reviewed_oid {
                return Err("selected branch tip changed; review the advertisement again".into());
            }
            let bytes = read_regular_snapshot(
                response_file,
                MAX_PACK_BYTES + MAX_SHALLOW_RESPONSE_OVERHEAD,
            )?;
            let envelope = verify_fetch_envelope(&request, &bytes)?;
            let pack = decode_fetch_pack(&request, &envelope)?;
            let candidate = PublicGitNoteCandidate::from_local_snapshot(
                pack,
                GitNoteSelection {
                    owner,
                    repo,
                    branch,
                    commit_id: reviewed_oid,
                    path,
                    blob_id: blob,
                },
            )?;
            print_note_metadata(&candidate);
            return Ok(());
        }
        ("inspect-public-shallow-tree", [owner, repo, branch, reviewed_oid]) => {
            // A distinct command and transport primitive: never fall back to
            // whole history if shallow capability, boundary or decoding fails.
            let response = rescue_core::git_fetch_transport::fetch_public_shallow_pack(
                owner,
                repo,
                branch,
                reviewed_oid,
            )?;
            print_tree_summary(response.request(), &response.envelope()?)?;
            return Ok(());
        }
        (
            "inspect-pack-shallow-tree-response",
            [advertisement_file, response_file, branch, reviewed_oid],
        ) => {
            use rescue_core::{
                git_fetch::{
                    MAX_PACK_BYTES, MAX_SHALLOW_RESPONSE_OVERHEAD, prepare_shallow_branch_fetch,
                    verify_fetch_envelope,
                },
                git_remote::MAX_ADVERTISEMENT_BYTES,
            };
            let ad = read_regular_snapshot(advertisement_file, MAX_ADVERTISEMENT_BYTES)?;
            let request = prepare_shallow_branch_fetch(&ad, branch)?;
            if request.object_id() != reviewed_oid {
                return Err("selected branch tip changed; review the advertisement again".into());
            }
            let bytes = read_regular_snapshot(
                response_file,
                MAX_PACK_BYTES + MAX_SHALLOW_RESPONSE_OVERHEAD,
            )?;
            let envelope = verify_fetch_envelope(&request, &bytes)?;
            print_tree_summary(&request, &envelope)?;
            return Ok(());
        }
        (
            kind @ ("inspect-public-pack" | "inspect-public-tree"),
            [owner, repo, branch, reviewed_oid],
        ) => {
            let response = rescue_core::git_fetch_transport::fetch_public_pack(
                owner,
                repo,
                branch,
                reviewed_oid,
            )?;
            let envelope = response.envelope()?;
            if kind == "inspect-public-tree" {
                print_tree_summary(response.request(), &envelope)?;
            } else {
                print_pack_summary(response.request(), &envelope)?;
            }
            return Ok(());
        }
        (
            kind @ ("inspect-pack-response" | "inspect-pack-tree-response"),
            [response_file, reviewed_oid],
        ) => {
            use rescue_core::{
                git_fetch::{MAX_PACK_BYTES, prepare_branch_fetch, verify_fetch_envelope},
                git_remote::RemoteRefs,
            };
            // This is an offline selected-tip expectation, not an advertisement,
            // remote fetch or independently verified authorization.
            let refs = RemoteRefs {
                head: None,
                default_branch: None,
                branches: [("selected".to_string(), reviewed_oid.clone())].into(),
            };
            let request = prepare_branch_fetch(&refs, "selected")?;
            let bytes = read_regular_snapshot(response_file, MAX_PACK_BYTES + 8)?;
            let envelope = verify_fetch_envelope(&request, &bytes)?;
            if kind == "inspect-pack-tree-response" {
                print_tree_summary(&request, &envelope)?;
            } else {
                print_pack_summary(&request, &envelope)?;
            }
            return Ok(());
        }
        ("check-public-remote", [owner, repo]) => {
            let bytes = rescue_core::git_remote::fetch_public_advertisement(owner, repo)?;
            let refs = rescue_core::git_remote::parse_advertisement(&bytes)?;
            println!("Read-only public Git ref advertisement: {owner}/{repo}");
            println!("HEAD: {}", refs.head.as_deref().unwrap_or("not advertised"));
            println!("Default branch: {:?}", refs.default_branch);
            for (name, oid) in refs.branches {
                println!("{name:?}: {oid}");
            }
            return Ok(());
        }
        ("inspect-git-checkout", [checkout, format, options @ ..]) => {
            use rescue_core::{git_checkout_status::inspect_checkout, git_index::ObjectFormat};
            let show_paths = match options {
                [] => false,
                [option] if option == "--show-paths" => true,
                _ => return Err("checkout inspection accepts only optional --show-paths".into()),
            };
            let format = match format.as_str() {
                "sha1" => ObjectFormat::Sha1,
                "sha256" => ObjectFormat::Sha256,
                _ => return Err("choose sha1 or sha256".into()),
            };
            let report = inspect_checkout(Path::new(checkout), format)?;
            print_checkout_observation(&report, show_paths);
            return Ok(());
        }
        ("inspect-git-index", [index, format]) => {
            use rescue_core::git_index::{ObjectFormat, inspect_file};
            let format = match format.as_str() {
                "sha1" => ObjectFormat::Sha1,
                "sha256" => ObjectFormat::Sha256,
                _ => return Err("choose sha1 or sha256".into()),
            };
            let report = inspect_file(Path::new(index), format)?;
            let count = report.conflicts.len();
            let suffix = if count == 1 { "" } else { "s" };
            println!(
                "Read-only index snapshot: {count} unmerged path{suffix}; {} entries",
                report.entries
            );
            for entry in report.conflicts {
                let stages = [
                    (entry.base, "base"),
                    (entry.ours, "ours"),
                    (entry.theirs, "theirs"),
                ]
                .into_iter()
                .filter_map(|(present, name)| present.then_some(name))
                .collect::<Vec<_>>()
                .join(", ");
                println!("{:?}: {stages}", entry.path);
            }
            return Ok(());
        }
        ("list-sync-attempts", [project_id, options @ ..]) => {
            let show_details = match options {
                [] => false,
                [option] if option == "--show-details" => true,
                _ => return Err("sync journal accepts only optional --show-details".into()),
            };
            let journal = rescue_core::memory_sync_state::SyncStateStore::new(root);
            let records = journal.attempts_read_only(&store, project_id)?;
            print_sync_attempts(&records, show_details);
            return Ok(());
        }
        ("projects", []) => {
            let catalog = store.list_projects()?;
            for p in catalog.projects {
                println!(
                    "{}: {} (revision {}, {} tasks, {} agents, {:?})",
                    p.id, p.title, p.revision, p.task_count, p.agent_count, p.source
                );
            }
            for id in catalog.unreadable {
                eprintln!("Unreadable project: {id}");
            }
            return Ok(());
        }
        ("dashboard", [id]) => {
            let p = store.load(id)?;
            let s = rescue_core::dashboard::summarize(&p)?;
            println!(
                "Local dashboard for {} (not live provider telemetry)",
                p.id()
            );
            println!(
                "{} pending, {} running, {} interrupted, {} completed, {} failed, {} cancelled",
                s.tasks.pending,
                s.tasks.running,
                s.tasks.interrupted,
                s.tasks.completed,
                s.tasks.failed,
                s.tasks.cancelled
            );
            println!(
                "Dependency-ready: {}; assigned: {}",
                s.ready_tasks, s.assigned_tasks
            );
            println!(
                "Agents: {} simulated; {} registered providers, {} unverified, {} historical observations",
                s.agents.simulated,
                s.agents.registered_providers,
                s.agents.unverified_providers,
                s.agents.observed_providers
            );
            match s.reported_progress {
                Some(progress) => println!(
                    "Reported progress: {}% from {} local estimates",
                    progress.mean_percent, progress.sample_count
                ),
                None => println!("Reported progress: unavailable"),
            }
            return Ok(());
        }
        ("show-handoff", [id, task]) => {
            let receipt = store
                .latest_handoff_receipt(id, task)?
                .ok_or("no local handoff receipt")?;
            println!(
                "Local handoff (not external execution): revision {} -> {}, recipient {}",
                receipt.package.project_revision(),
                receipt.result_revision,
                receipt.to_agent
            );
            println!(
                "Private recovery context: {}",
                receipt.package.context().summary
            );
            println!("Next action: {}", receipt.package.context().next_action);
            return Ok(());
        }
        ("preview-history", [id]) => {
            let doc = render_task_history(&store.load(id)?)?;
            println!(
                "Review digest: {}\n{}",
                blake3::hash(doc.as_str().as_bytes()),
                doc.as_str()
            );
            return Ok(());
        }
        ("export-history", [id, vault, filename, digest]) => {
            let doc = render_task_history(&store.load(id)?)?;
            if blake3::hash(doc.as_str().as_bytes()).to_hex().as_str() != digest {
                return Err("preview changed or digest incorrect; review again".into());
            }
            let path = write_new_markdown(Path::new(vault), filename, &doc)?;
            println!("Saved reviewed snapshot: {}", path.display());
            return Ok(());
        }
        ("new", [id, title]) => store.save(&Project::new(id, title)?, None)?,
        ("add", [id, task, title]) => {
            let mut p = store.load(id)?;
            p.add_task(task, title)?;
            store.save(&p, Some(p.revision()))?
        }
        ("rename", [id, task, title]) => {
            let mut p = store.load(id)?;
            p.rename_task(task, title)?;
            store.save(&p, Some(p.revision()))?
        }
        ("progress", [id, task, percent]) => {
            let mut p = store.load(id)?;
            p.record_task_progress(task, percent.parse()?)?;
            store.save(&p, Some(p.revision()))?
        }
        ("transition", [id, task, state]) => {
            let mut p = store.load(id)?;
            if p.agents().assignee(task).is_some() {
                return Err(
                    "assigned task requires agent workflow; use the simulation controls".into(),
                );
            }
            let next = match state.as_str() {
                "running" => TaskState::Running,
                "interrupted" => TaskState::Interrupted,
                "completed" => TaskState::Completed,
                "failed" => TaskState::Failed,
                "cancelled" => TaskState::Cancelled,
                "pending" => TaskState::Pending,
                _ => return Err("unknown state".into()),
            };
            p.transition(task, next)?;
            store.save(&p, Some(p.revision()))?
        }
        ("show", [id]) => store.load(id)?,
        ("recover-stopped", [id]) => store.recover(id)?,
        _ => return Err(usage().into()),
    };
    println!(
        "{} ({}), revision {}",
        project.title(),
        project.id(),
        project.revision()
    );
    for t in project.tasks() {
        println!("- {}: {} [{:?}]", t.id(), t.title(), t.state());
    }
    Ok(())
}
fn main() -> std::process::ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(all(
    test,
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod openai_text_cli_tests {
    use super::{checked_usage_totals, escaped_openai_text};

    #[test]
    fn aggregates_reported_usage_without_wrapping() {
        assert_eq!(
            checked_usage_totals([(2, 1, 3), (4, 2, 6)]),
            Some((6, 3, 9))
        );
        assert_eq!(
            checked_usage_totals([(u64::MAX, 0, u64::MAX), (1, 0, 1)]),
            None
        );
    }

    #[test]
    fn response_display_escapes_controls_and_unicode_with_bounded_output() {
        let (text, truncated) = escaped_openai_text("hi\n\r\x1b[31m\u{202e}🙂");
        assert_eq!(text, "hi\\n\\r\\u{1b}[31m\\u{202e}\\u{1f642}");
        assert!(!truncated);
        let (text, truncated) = escaped_openai_text(&"🙂".repeat(20_000));
        assert!(truncated && text.len() <= 16_384 && text.is_ascii());
        assert!(text.ends_with("}"));
    }
}
