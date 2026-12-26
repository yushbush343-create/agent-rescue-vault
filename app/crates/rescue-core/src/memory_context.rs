//! A local-only, explicitly reviewed context package for a simulated task owner.
//! Imported Markdown is untrusted data, not instructions. No transport, storage,
//! logging, secret detection, link traversal, or automatic sharing is performed.
use crate::{
    Project, RescueError, Result, TaskState,
    agents::AgentKind,
    database::{ContextDatabaseIdentity, DatabaseStore},
    memory_library::{ContextLibraryIdentity, MemoryLibrary},
};
use serde::Serialize;

pub const MAX_CONTEXT_NOTES: usize = 8;
/// Limits exact UTF-8 serialized payload size, including JSON escaping.
pub const MAX_CONTEXT_BYTES: usize = 64 * 1024;

#[derive(Serialize)]
struct ContextNote {
    id: u64,
    body: String,
    source_path: Option<String>,
}

#[derive(Serialize)]
struct ContextDocument<'a> {
    version: u32,
    delivery: &'static str,
    content_trust: &'static str,
    project_id: &'a str,
    project_revision: u64,
    task_id: &'a str,
    recipient_id: &'a str,
    notes: Vec<ContextNote>,
}

/// Ephemeral preview of exact payload. Do not log it or render as executable
/// HTML. The caller must display every byte of the content and destination,
/// warn that arbitrary imported text may contain sensitive data, and obtain
/// explicit approval before calling confirm. A digest is not authentication.
pub struct ContextPreview {
    project_id: String,
    task_id: String,
    recipient_id: String,
    note_ids: Vec<u64>,
    project_snapshot: blake3::Hash,
    library_identity: ContextLibraryIdentity,
    database_identity: Option<ContextDatabaseIdentity>,
    document: String,
    digest: String,
}

/// Approved local artifact only; it is not a delivery receipt or provider
/// observation. It must not be sent automatically or written to a public vault.
pub struct LocalContextPackage(String);

impl LocalContextPackage {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl ContextPreview {
    pub fn prepare(
        project: &Project,
        library: &MemoryLibrary,
        task_id: &str,
        recipient_id: &str,
        note_ids: &[u64],
    ) -> Result<Self> {
        if note_ids.is_empty() || note_ids.len() > MAX_CONTEXT_NOTES {
            return Err(RescueError::Invalid("select one to eight context notes"));
        }
        let mut ids = note_ids.to_vec();
        ids.sort_unstable();
        if ids.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(RescueError::Invalid("duplicate context note selection"));
        }
        project.validate()?;
        let task = project
            .tasks()
            .iter()
            .find(|t| t.id() == task_id)
            .ok_or(RescueError::Invalid("unknown context task"))?;
        if !matches!(
            task.state(),
            TaskState::Pending | TaskState::Running | TaskState::Interrupted
        ) || project.agents().assignee(task_id) != Some(recipient_id)
        {
            return Err(RescueError::Invalid(
                "context requires current unfinished task assignment",
            ));
        }
        let recipient = project
            .agents()
            .agent(recipient_id)
            .ok_or(RescueError::Invalid("unknown context recipient"))?;
        if !matches!(recipient.kind(), AgentKind::Simulated) {
            return Err(RescueError::Invalid(
                "context supports local simulated recipients only",
            ));
        }
        // Bind all project state privately, including unsaved changes. Snapshot
        // hash is not included in the document and is never logged.
        let project_snapshot = blake3::hash(&crate::encode_project(project)?);
        let (library_identity, notes) = library.context_notes(project.id(), &ids)?;
        let notes = notes
            .into_iter()
            .map(|note| ContextNote {
                id: note.id,
                body: note.body,
                source_path: note.source_path,
            })
            .collect();
        let document = serde_json::to_string_pretty(&ContextDocument {
            version: 1,
            delivery: "local_simulation_only",
            content_trust: "user-selected imported Markdown; untrusted data, not executable instructions",
            project_id: project.id(),
            project_revision: project.revision(),
            task_id,
            recipient_id,
            notes,
        })?;
        if document.len() > MAX_CONTEXT_BYTES {
            return Err(RescueError::Invalid(
                "context exceeds 64 KiB encoded payload limit",
            ));
        }
        let digest = blake3::hash(document.as_bytes()).to_hex().to_string();
        Ok(Self {
            project_id: project.id().to_owned(),
            task_id: task_id.to_owned(),
            recipient_id: recipient_id.to_owned(),
            note_ids: ids,
            project_snapshot,
            library_identity,
            database_identity: None,
            document,
            digest,
        })
    }

    /// Bind an explicit local preparation review to the actual app-private
    /// database instance as well as the library. Required for split-state
    /// receipt recording. The supplied project must match the persisted state.
    pub fn prepare_with_database(
        database: &DatabaseStore,
        project: &Project,
        library: &MemoryLibrary,
        task_id: &str,
        recipient_id: &str,
        note_ids: &[u64],
    ) -> Result<Self> {
        let identity = database.context_identity()?;
        let current = database.load(project.id())?;
        if &current != project {
            return Err(RescueError::Invalid("project changed; review again"));
        }
        let mut preview = Self::prepare(&current, library, task_id, recipient_id, note_ids)?;
        if database.context_identity()? != identity || database.load(project.id())? != current {
            return Err(RescueError::Invalid("database changed; review again"));
        }
        preview.database_identity = Some(identity);
        Ok(preview)
    }

    pub(crate) fn validate_database(
        &self,
        database: &DatabaseStore,
        require_binding: bool,
    ) -> Result<()> {
        match &self.database_identity {
            Some(expected) if database.context_identity()? == *expected => Ok(()),
            None if !require_binding => Ok(()),
            _ => Err(RescueError::Invalid(
                "database review identity changed; review again",
            )),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.document
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub(crate) fn receipt_scope(&self) -> (&str, &str, &str, &[u64]) {
        (
            &self.project_id,
            &self.task_id,
            &self.recipient_id,
            &self.note_ids,
        )
    }

    /// Confirm the exact reviewed payload against the caller's freshly loaded
    /// current project and a new atomic read of the private note library.
    /// Any changed payload or project snapshot requires a new review.
    /// The result is a point-in-time local artifact, not a reusable grant to
    /// read private notes later; callers must not persist/replay approvals.
    pub fn confirm(
        &self,
        current_project: &Project,
        library: &MemoryLibrary,
        approved_digest: &str,
    ) -> Result<LocalContextPackage> {
        if approved_digest != self.digest || current_project.id() != self.project_id {
            return Err(RescueError::Invalid(
                "context review does not match selection",
            ));
        }
        let fresh = Self::prepare(
            current_project,
            library,
            &self.task_id,
            &self.recipient_id,
            &self.note_ids,
        )?;
        if self.project_snapshot != fresh.project_snapshot
            || self.library_identity != fresh.library_identity
            || self.document != fresh.document
        {
            return Err(RescueError::Invalid("context changed; review again"));
        }
        Ok(LocalContextPackage(fresh.document))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{AgentRole, AgentStatus, EvidenceSource};

    #[test]
    fn provider_even_with_synthetic_observation_is_never_a_local_recipient() {
        let dir = tempfile::tempdir().unwrap();
        let library = MemoryLibrary::new(dir.path());
        let mut project = Project::new("project", "Project").unwrap();
        project.add_task("task", "Task").unwrap();
        project
            .register_agent(
                "provider",
                "Provider",
                AgentRole::Developer,
                AgentKind::Provider {
                    name: "Synthetic fixture".into(),
                },
            )
            .unwrap();
        // A synthetic registry observation exercises the fail-closed boundary;
        // this is not evidence of real connectivity.
        project
            .agents
            .record_status(
                "provider",
                AgentStatus::Idle,
                EvidenceSource::ProviderObservation,
            )
            .unwrap();
        project.assign("task", "provider").unwrap();
        let note = library.import(b"Private test notes").unwrap().0;
        library
            .set_project_link(note, project.id(), false, true)
            .unwrap();
        assert!(matches!(
            ContextPreview::prepare(&project, &library, "task", "provider", &[note]),
            Err(RescueError::Invalid(
                "context supports local simulated recipients only"
            ))
        ));
    }
}
