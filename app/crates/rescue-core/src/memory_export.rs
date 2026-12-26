//! Explicit, metadata-only export for a shared (possibly public) Markdown vault.
//! Free-form titles, agent names, provider names, logs, and recovery contents are
//! deliberately omitted. The identifier filter is conservative but cannot detect
//! all secrets or personal information; review the preview before exporting.
use crate::{Project, RescueError, Result, agents::EvidenceSource, tasks::ActivityKind};
use std::{
    fmt::Write as _,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

const MAX_DOCUMENT_BYTES: usize = 512 * 1024;

/// A generated preview. Inspect `as_str` before explicitly selecting a vault
/// and destination filename. This is not a claim that a human reviewed it.
#[derive(Debug, PartialEq, Eq)]
pub struct ReviewedMarkdown(String);
impl ReviewedMarkdown {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Caller-supplied recovery metadata, never the original task content. The
/// source label describes what was recorded, not whether execution succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffEvidence {
    LocalSimulation,
    LocalRecord,
    Unverified,
}
#[derive(Debug, Clone, Copy)]
pub struct HandoffMetadata<'a> {
    pub project_id: &'a str,
    pub task_id: &'a str,
    pub from_agent: &'a str,
    pub to_agent: &'a str,
    pub checkpoint_revision: u64,
    pub evidence: HandoffEvidence,
}

fn public_id(value: &str) -> Result<&str> {
    crate::validate_id(value)?;
    let lower = value.to_ascii_lowercase();
    // Reject common token prefixes anywhere, including inside an otherwise valid
    // task or project identifier. Deliberately fail closed on long opaque values.
    const PREFIXES: &[&str] = &[
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "sk-",
        "sk_",
        "xoxb-",
        "xoxp-",
        "xapp-",
        "akia",
        "asia",
        "aiza",
        "eyj",
        "pat_",
        "token_",
        "secret_",
        "password_",
        "apikey_",
        "api_key_",
    ];
    if PREFIXES.iter().any(|prefix| {
        lower
            .match_indices(prefix)
            .any(|(offset, _)| offset == 0 || matches!(lower.as_bytes()[offset - 1], b'-' | b'_'))
    }) || value.split(['-', '_']).any(|part| part.len() >= 32)
    {
        return Err(RescueError::Invalid("credential-like export identifier"));
    }
    Ok(value)
}

fn bounded(text: &str) -> Result<()> {
    if text.len() > MAX_DOCUMENT_BYTES {
        return Err(RescueError::Invalid("Markdown export exceeds limit"));
    }
    Ok(())
}

fn evidence_label(source: EvidenceSource) -> &'static str {
    match source {
        EvidenceSource::LocalSimulation => "Local simulation",
        EvidenceSource::Unverified => "Unverified",
        EvidenceSource::ProviderObservation => {
            "Provider observation recorded locally (not reverified by exporter)"
        }
    }
}

/// Snapshot of local task and event metadata only. History is bounded by the
/// underlying workflow retention policy, not an assertion of complete history.
pub fn render_task_history(project: &Project) -> Result<ReviewedMarkdown> {
    project.validate()?;
    let mut out = String::from(
        "# Agent Rescue task history\n\nMetadata only. Local records are not proof of remote execution or completed external work. Task states are local workflow records, not independently verified outcomes. Review identifiers before publishing. Recent activity may omit older events.\n\n",
    );
    writeln!(
        out,
        "Project ID: `{}`\n\nLocal revision: {}\n\n## Tasks\n",
        public_id(project.id())?,
        project.revision()
    )
    .unwrap();
    let mut tasks: Vec<_> = project.tasks().iter().collect();
    tasks.sort_unstable_by_key(|task| task.id());
    for task in tasks {
        writeln!(
            out,
            "- Task ID: `{}`; State: {:?}",
            public_id(task.id())?,
            task.state()
        )
        .unwrap();
        if let Some(percent) = task.reported_progress() {
            writeln!(
                out,
                "  - Locally reported progress: {percent}% (not independently verified)"
            )
            .unwrap();
        }
        let deps = project.workflow().dependencies(task.id());
        if !deps.is_empty() {
            out.push_str("  - Dependencies:");
            for dep in deps {
                write!(out, " `{}`", public_id(dep)?).unwrap();
            }
            out.push('\n');
        }
        if let Some(assignee) = project.agents().assignee(task.id()) {
            let agent = project
                .agents()
                .agent(assignee)
                .ok_or(RescueError::Invalid("missing assignee"))?;
            writeln!(
                out,
                "  - Assignee: `{}`; Agent state: {:?}; Evidence: {}",
                public_id(assignee)?,
                agent.status(),
                evidence_label(agent.evidence())
            )
            .unwrap();
        }
        bounded(&out)?;
    }
    out.push_str("\n## Recent local activity\n\n");
    for event in project.workflow().events() {
        write!(
            out,
            "- Sequence {}; Task ID: `{}`; ",
            event.sequence,
            public_id(&event.task_id)?
        )
        .unwrap();
        match event.kind {
            ActivityKind::Assigned => out.push_str("Assigned\n"),
            ActivityKind::Released => out.push_str("Assignment released\n"),
            ActivityKind::HandedOff => out.push_str("Recovery handoff\n"),
            ActivityKind::Created => out.push_str("Created\n"),
            ActivityKind::Renamed => out.push_str("Renamed\n"),
            ActivityKind::ProgressReset => out.push_str("Progress estimate reset on retry\n"),
            ActivityKind::ProgressReported { percent } => {
                writeln!(out, "Locally reported progress: {percent}%").unwrap()
            }
            ActivityKind::DependenciesChanged => out.push_str("Dependencies changed\n"),
            ActivityKind::Transition { from, to } => {
                writeln!(out, "State: {from:?} → {to:?}").unwrap()
            }
        }
        bounded(&out)?;
    }
    bounded(&out)?;
    Ok(ReviewedMarkdown(out))
}

/// Render a small public note about an explicitly selected handoff. The
/// checkpoint payload remains in app-private storage.
pub fn render_handoff(metadata: &HandoffMetadata<'_>) -> Result<ReviewedMarkdown> {
    if metadata.from_agent == metadata.to_agent || metadata.checkpoint_revision == 0 {
        return Err(RescueError::Invalid("handoff metadata"));
    }
    let source = match metadata.evidence {
        HandoffEvidence::LocalSimulation => "Local simulation",
        HandoffEvidence::LocalRecord => "Local record (not independently verified)",
        HandoffEvidence::Unverified => "Unverified",
    };
    let text = format!(
        "# Agent Rescue handoff\n\nMetadata only. This note is not proof of remote execution or successful restoration. Review identifiers before publishing.\n\nProject ID: `{}`\n\nTask ID: `{}`\n\nFrom agent: `{}`\n\nTo agent: `{}`\n\nCheckpoint revision: {}\n\nEvidence: {}\n",
        public_id(metadata.project_id)?,
        public_id(metadata.task_id)?,
        public_id(metadata.from_agent)?,
        public_id(metadata.to_agent)?,
        metadata.checkpoint_revision,
        source
    );
    Ok(ReviewedMarkdown(text))
}

/// Explicit export into an existing, trusted, user-selected local directory.
/// No directory creation, overwrite, Git operation, or remote publication.
/// Caller must keep this directory under user control while exporting; this
/// path-based check is not a sandbox against concurrent hostile renames.
/// `persist_noclobber` prevents replacing an existing file or a symlink at the
/// selected destination. A same-directory temporary file avoids partial notes.
pub fn write_new_markdown(root: &Path, filename: &str, doc: &ReviewedMarkdown) -> Result<PathBuf> {
    let stem = filename
        .strip_suffix(".md")
        .ok_or(RescueError::Invalid("Markdown filename"))?;
    public_id(stem)?;
    bounded(doc.as_str())?;
    let root = fs::canonicalize(root).and_then(|canonical| {
        // Explicitly reject symlink components even if their resolved target is
        // another existing folder. Relative roots are accepted with cwd context.
        let absolute = std::path::absolute(root)?;
        if absolute != canonical || !canonical.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "unsafe export directory",
            ));
        }
        Ok(canonical)
    })?;
    let path = root.join(filename);
    let mut temporary = tempfile::NamedTempFile::new_in(&root)?;
    temporary.write_all(doc.as_str().as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary
        .persist_noclobber(&path)
        .map_err(|err| err.error)?;
    Ok(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Project, TaskState,
        agents::{AgentKind, AgentRole},
    };

    fn project() -> Project {
        let mut p = Project::new("example", "private title ghp_secret").unwrap();
        p.add_task("task-b", "private logs and personal details")
            .unwrap();
        p.add_task("task-a", "private description").unwrap();
        p.register_agent(
            "agent-a",
            "secret name",
            AgentRole::Developer,
            AgentKind::Simulated,
        )
        .unwrap();
        p.assign("task-a", "agent-a").unwrap();
        p.transition("task-a", TaskState::Running).unwrap();
        p
    }

    #[test]
    fn task_summary_is_deterministic_and_metadata_only() {
        let p = project();
        let rendered = render_task_history(&p).unwrap();
        assert_eq!(rendered, render_task_history(&p).unwrap());
        let text = rendered.as_str();
        assert!(text.contains("Local simulation"));
        assert!(text.contains("task-a"));
        assert!(text.contains("Running"));
        assert!(!text.contains("secret"));
        assert!(!text.contains("private"));
        assert!(text.find("task-a").unwrap() < text.find("task-b").unwrap());
    }

    #[test]
    fn credential_like_identifier_rejected() {
        let mut p = Project::new("project", "Project").unwrap();
        p.add_task("ghp_abcdefghijk12345", "Title").unwrap();
        assert!(render_task_history(&p).is_err());
        p = Project::new("project", "Project").unwrap();
        p.add_task("AKIAABCDEFGHIJKLM123", "Title").unwrap();
        assert!(render_task_history(&p).is_err());
    }

    #[test]
    fn handoff_reports_metadata_without_claiming_execution() {
        let h = HandoffMetadata {
            project_id: "project",
            task_id: "task-a",
            from_agent: "agent-a",
            to_agent: "agent-b",
            checkpoint_revision: 7,
            evidence: HandoffEvidence::LocalSimulation,
        };
        let doc = render_handoff(&h).unwrap();
        assert!(doc.as_str().contains("Local simulation"));
        assert!(doc.as_str().contains("Checkpoint revision: 7"));
        assert!(doc.as_str().contains("not proof of remote execution"));
        let bad = HandoffMetadata {
            to_agent: "agent-a",
            ..h
        };
        assert!(render_handoff(&bad).is_err());
    }

    #[test]
    fn explicit_target_is_no_clobber_and_path_safe() {
        let root = tempfile::tempdir().unwrap();
        let doc = render_task_history(&project()).unwrap();
        assert!(write_new_markdown(root.path(), "project-history.md", &doc).is_ok());
        let path = root.path().join("project-history.md");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), doc.as_str());
        assert!(write_new_markdown(root.path(), "project-history.md", &doc).is_err());
        for name in [
            "../escape.md",
            "/escape.md",
            "subdir/file.md",
            "subdir\\file.md",
            ".hidden.md",
            "project.json",
            "C:drive.md",
            "ghp_abc.md",
        ] {
            assert!(
                write_new_markdown(root.path(), name, &doc).is_err(),
                "{name}"
            );
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), doc.as_str());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_target_not_followed() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let doc = render_task_history(&project()).unwrap();
        let destination = root.path().join("destination.txt");
        std::fs::write(&destination, "unchanged").unwrap();
        symlink(&destination, root.path().join("history.md")).unwrap();
        assert!(write_new_markdown(root.path(), "history.md", &doc).is_err());
        assert_eq!(std::fs::read_to_string(&destination).unwrap(), "unchanged");
    }
}
