pub mod agents;
#[cfg(all(feature = "bridge-github-host", target_os = "android"))]
compile_error!("Bridge GitHub credentials and transport must remain host-only");
#[cfg(all(
    feature = "bridge-github-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod bridge_github_host;
pub mod bridge_observation;
pub mod checkout_private_root;
pub mod collaboration;
pub mod collaboration_demo;
pub mod dashboard;
pub mod database;
#[cfg(feature = "authenticated-git")]
pub mod git_authenticated_transport;
#[cfg(feature = "authenticated-git")]
pub mod git_authenticated_write_transport;
pub mod git_checkout_journal;
pub mod git_checkout_rehearsal;
pub mod git_checkout_status;
pub mod git_fetch;
#[cfg(feature = "remote-https")]
pub mod git_fetch_transport;
pub mod git_index;
pub mod git_note_review;
pub mod git_public_snapshot;
pub mod git_receive_rehearsal;
pub mod git_remote;
pub mod git_snapshot_compare;
pub mod git_tree;
pub mod git_write_plan;
pub mod memory;
pub mod memory_context;
pub mod memory_context_receipt;
pub mod memory_export;
mod memory_git_evidence;
pub mod memory_library;
pub mod memory_note_export;
mod memory_provider;
pub mod memory_reconciliation;
#[cfg(feature = "authenticated-git")]
pub mod memory_sync_dispatch;
pub mod memory_sync_state;
pub mod note_reconciliation;
pub mod preferences;
pub mod provider_catalog;
#[cfg(all(test, feature = "authenticated-git"))]
mod qa36_adversarial;
pub mod recovery;
pub mod reviewed_local_claim;
pub mod simulation;
pub mod tasks;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use thiserror::Error;

pub const SCHEMA_VERSION: u32 = 1;
const SCHEMA: u32 = SCHEMA_VERSION;
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TASKS: usize = 4096;

#[derive(Debug, Error)]
pub enum RescueError {
    #[error("invalid state: {0}")]
    Invalid(&'static str),
    #[error("revision conflict: expected {expected:?}, found {actual:?}")]
    Conflict {
        expected: Option<u64>,
        actual: Option<u64>,
    },
    #[error("checkpoint checksum mismatch")]
    Integrity,
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, RescueError>;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Pending,
    Running,
    Interrupted,
    Completed,
    Failed,
    Cancelled,
}
impl TaskState {
    fn can_transition(self, next: Self) -> bool {
        use TaskState::*;
        matches!(
            (self, next),
            (Pending, Running | Cancelled)
                | (Running, Interrupted | Completed | Failed | Cancelled)
                | (Interrupted, Running | Cancelled)
                | (Failed, Pending)
        )
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    id: String,
    title: String,
    state: TaskState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reported_progress: Option<u8>,
}
impl Task {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn reported_progress(&self) -> Option<u8> {
        self.reported_progress
    }
    pub fn state(&self) -> TaskState {
        self.state
    }
}
/// Use project mutation methods, never deserialize a writable Project from external input.
/// ```compile_fail
/// let _: rescue_core::Project = serde_json::from_str("{}").unwrap();
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Project {
    schema: u32,
    id: String,
    title: String,
    revision: u64,
    tasks: Vec<Task>,
    #[serde(skip_serializing_if = "agents::AgentRegistry::is_empty")]
    agents: agents::AgentRegistry,
    #[serde(skip_serializing_if = "tasks::TaskWorkflow::is_empty")]
    workflow: tasks::TaskWorkflow,
    #[serde(skip_serializing_if = "collaboration::Collaboration::is_empty")]
    collaboration: collaboration::Collaboration,
    #[serde(skip_serializing_if = "bridge_observation::BridgeObservations::is_empty")]
    bridge_observations: bridge_observation::BridgeObservations,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProject {
    schema: u32,
    id: String,
    title: String,
    revision: u64,
    tasks: Vec<Task>,
    #[serde(default)]
    agents: agents::AgentRegistry,
    #[serde(default)]
    workflow: tasks::TaskWorkflow,
    #[serde(default)]
    collaboration: collaboration::Collaboration,
    #[serde(default)]
    bridge_observations: bridge_observation::BridgeObservations,
}
impl From<RawProject> for Project {
    fn from(p: RawProject) -> Self {
        Self {
            schema: p.schema,
            id: p.id,
            title: p.title,
            revision: p.revision,
            tasks: p.tasks,
            agents: p.agents,
            workflow: p.workflow,
            collaboration: p.collaboration,
            bridge_observations: p.bridge_observations,
        }
    }
}
fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(RescueError::Invalid("identifier"));
    }
    Ok(())
}
fn validate_title(title: &str) -> Result<()> {
    if title.trim().is_empty() || title.len() > 512 || title.chars().any(|c| c.is_control()) {
        return Err(RescueError::Invalid("title"));
    }
    Ok(())
}
impl Project {
    pub fn new(id: &str, title: &str) -> Result<Self> {
        validate_id(id)?;
        validate_title(title)?;
        Ok(Self {
            schema: SCHEMA,
            id: id.into(),
            title: title.into(),
            revision: 0,
            tasks: vec![],
            agents: Default::default(),
            workflow: Default::default(),
            collaboration: Default::default(),
            bridge_observations: Default::default(),
        })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }
    pub fn add_task(&mut self, id: &str, title: &str) -> Result<()> {
        validate_id(id)?;
        validate_title(title)?;
        if self.tasks.len() >= MAX_TASKS || self.tasks.iter().any(|t| t.id == id) {
            return Err(RescueError::Invalid("duplicate task or task limit"));
        }
        self.workflow.record_created(id)?;
        self.tasks.push(Task {
            id: id.into(),
            title: title.into(),
            state: TaskState::Pending,
            reported_progress: None,
        });
        Ok(())
    }
    /// Rename an unstarted task without changing its identity or dependencies.
    pub fn rename_task(&mut self, id: &str, title: &str) -> Result<()> {
        validate_title(title)?;
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(RescueError::Invalid("unknown task"))?;
        if task.state != TaskState::Pending {
            return Err(RescueError::Invalid("only pending tasks may be renamed"));
        }
        if task.title == title {
            return Ok(());
        }
        self.workflow.record_renamed(id)?;
        task.title = title.into();
        Ok(())
    }
    /// User-recorded estimate, not evidence of successful execution.
    pub fn record_task_progress(&mut self, id: &str, value: u8) -> Result<()> {
        if value > 100 {
            return Err(RescueError::Invalid("progress range"));
        }
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(RescueError::Invalid("unknown task"))?;
        if task.state != TaskState::Running {
            return Err(RescueError::Invalid(
                "only running task progress can change",
            ));
        }
        if task.reported_progress == Some(value) {
            return Ok(());
        }
        self.workflow.record_progress(id, value)?;
        task.reported_progress = Some(value);
        Ok(())
    }
    pub fn transition(&mut self, id: &str, next: TaskState) -> Result<()> {
        self.workflow.check_transition(&self.tasks, id, next)?;
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(RescueError::Invalid("unknown task"))?;
        if !task.state.can_transition(next) {
            return Err(RescueError::Invalid("task transition"));
        }
        if task.state == TaskState::Failed
            && next == TaskState::Pending
            && task.reported_progress.is_some()
        {
            let mut workflow = self.workflow.clone();
            workflow.record_transition(id, task.state, next)?;
            workflow.record_progress_reset(id)?;
            self.workflow = workflow;
            task.reported_progress = None;
        } else {
            self.workflow.record_transition(id, task.state, next)?;
        }
        task.state = next;
        Ok(())
    }
    pub fn workflow(&self) -> &tasks::TaskWorkflow {
        &self.workflow
    }
    pub fn set_dependencies(&mut self, id: &str, deps: &[String]) -> Result<()> {
        self.workflow.set_dependencies(&self.tasks, id, deps)
    }
    pub fn agents(&self) -> &agents::AgentRegistry {
        &self.agents
    }
    pub fn register_agent(
        &mut self,
        id: &str,
        name: &str,
        role: agents::AgentRole,
        kind: agents::AgentKind,
    ) -> Result<()> {
        self.agents.register(id, name, role, kind)
    }
    pub fn assign(&mut self, id: &str, agent: &str) -> Result<()> {
        let t = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or(RescueError::Invalid("unknown task"))?;
        let mut agents = self.agents.clone();
        agents.assign(t, agent)?;
        self.workflow
            .record_ownership(id, tasks::ActivityKind::Assigned)?;
        self.agents = agents;
        Ok(())
    }
    pub fn handoff_stopped(&mut self, id: &str, from: &str, to: &str) -> Result<()> {
        let t = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or(RescueError::Invalid("unknown task"))?;
        let mut agents = self.agents.clone();
        agents.handoff(t, from, to)?;
        self.workflow
            .record_ownership(id, tasks::ActivityKind::HandedOff)?;
        self.agents = agents;
        Ok(())
    }
    pub fn release_stopped(&mut self, id: &str, agent: &str) -> Result<()> {
        let t = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or(RescueError::Invalid("unknown task"))?;
        let mut agents = self.agents.clone();
        agents.release(t, agent)?;
        self.workflow
            .record_ownership(id, tasks::ActivityKind::Released)?;
        self.agents = agents;
        Ok(())
    }
    pub fn record_simulated_status(&mut self, id: &str, status: agents::AgentStatus) -> Result<()> {
        self.agents
            .record_status(id, status, agents::EvidenceSource::LocalSimulation)
    }
    fn validate(&self) -> Result<()> {
        if self.schema != SCHEMA || self.tasks.len() > MAX_TASKS {
            return Err(RescueError::Invalid("schema or task limit"));
        }
        validate_id(&self.id)?;
        validate_title(&self.title)?;
        let mut seen = std::collections::HashSet::new();
        for t in &self.tasks {
            validate_id(&t.id)?;
            validate_title(&t.title)?;
            if t.reported_progress.is_some_and(|value| value > 100) {
                return Err(RescueError::Invalid("progress range"));
            }
            if !seen.insert(&t.id) {
                return Err(RescueError::Invalid("duplicate task"));
            }
        }
        self.agents.validate_against(self)?;
        self.workflow.validate(&self.tasks)?;
        self.collaboration.validate_against(self)?;
        self.bridge_observations.validate()?;
        Ok(())
    }
}
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    checksum: String,
    project: Project,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEnvelope {
    checksum: String,
    project: RawProject,
}

/// Files belong in a trusted, app-private directory, not a shared/synced vault.
pub struct Store {
    root: PathBuf,
}
impl Store {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }
    fn path(&self, id: &str) -> Result<PathBuf> {
        validate_id(id)?;
        Ok(self.root.join(format!("{id}.json")))
    }
    fn lock(&self) -> Result<File> {
        fs::create_dir_all(&self.root)?;
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true).truncate(false);
        let f = open_regular(&mut opts, &self.root.join(".state.lock"))?;
        FileExt::lock_exclusive(&f)?;
        Ok(f)
    }
    fn load_unlocked(&self, id: &str) -> Result<Project> {
        let f = open_regular(OpenOptions::new().read(true), &self.path(id)?)?;
        let mut bytes = Vec::new();
        f.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(RescueError::Invalid("checkpoint exceeds limit"));
        }
        decode_project(id, &bytes)
    }
    pub fn load(&self, id: &str) -> Result<Project> {
        let _lock = self.lock()?;
        self.load_unlocked(id)
    }
    fn save_unlocked(&self, p: &Project, expected: Option<u64>) -> Result<Project> {
        p.validate()?;
        let old = match self.load_unlocked(&p.id) {
            Ok(x) => Some(x.revision),
            Err(RescueError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        if old != expected || p.revision != expected.unwrap_or(0) {
            return Err(RescueError::Conflict {
                expected,
                actual: old,
            });
        }
        let mut next = p.clone();
        next.revision = old
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(RescueError::Invalid("revision overflow"))?;
        let checksum = blake3::hash(&serde_json::to_vec(&next)?)
            .to_hex()
            .to_string();
        let raw = serde_json::to_vec(&Envelope {
            checksum,
            project: next.clone(),
        })?;
        if raw.len() as u64 > MAX_BYTES {
            return Err(RescueError::Invalid("checkpoint exceeds limit"));
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root)?;
        tmp.write_all(&raw)?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.path(&p.id)?).map_err(|e| e.error)?;
        #[cfg(unix)]
        File::open(&self.root)?.sync_all()?;
        Ok(next)
    }
    pub fn save(&self, p: &Project, expected: Option<u64>) -> Result<Project> {
        let _lock = self.lock()?;
        self.save_unlocked(p, expected)
    }
    /// Caller must first establish that active execution has stopped. Never auto-resume commands.
    pub fn recover(&self, id: &str) -> Result<Project> {
        let _lock = self.lock()?;
        let mut p = self.load_unlocked(id)?;
        let changed = interrupt_stopped(&mut p)?;
        if changed {
            self.save_unlocked(&p, Some(p.revision))
        } else {
            Ok(p)
        }
    }
}

fn open_regular(opts: &mut OpenOptions, path: &Path) -> Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .mode(0o600);
    }
    let f = opts.open(path)?;
    if !f.metadata()?.is_file() {
        return Err(RescueError::Invalid("expected regular file"));
    }
    Ok(f)
}

fn decode_project(id: &str, bytes: &[u8]) -> Result<Project> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(RescueError::Invalid("checkpoint exceeds limit"));
    }
    let e: RawEnvelope = serde_json::from_slice(bytes)?;
    let p: Project = e.project.into();
    let raw = serde_json::to_vec(&p)?;
    if blake3::hash(&raw).to_hex().as_str() != e.checksum {
        return Err(RescueError::Integrity);
    }
    p.validate()?;
    if p.id != id || p.revision == 0 {
        return Err(RescueError::Invalid("checkpoint identity"));
    }
    Ok(p)
}
fn interrupt_stopped(p: &mut Project) -> Result<bool> {
    let mut changed = false;
    for t in &mut p.tasks {
        if t.state == TaskState::Running {
            p.workflow
                .record_transition(&t.id, t.state, TaskState::Interrupted)?;
            t.state = TaskState::Interrupted;
            changed = true;
        }
    }
    changed |= p.agents.mark_interrupted();
    Ok(changed)
}
fn encode_project(p: &Project) -> Result<Vec<u8>> {
    p.validate()?;
    let checksum = blake3::hash(&serde_json::to_vec(p)?).to_hex().to_string();
    let raw = serde_json::to_vec(&Envelope {
        checksum,
        project: p.clone(),
    })?;
    if raw.len() as u64 > MAX_BYTES {
        return Err(RescueError::Invalid("checkpoint exceeds limit"));
    }
    Ok(raw)
}

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod provider_openai_host;

/// Host metadata receipts cannot be fabricated from external JSON, and
/// sealed outcomes cannot be serialized into a reusable authority.
///
/// ```compile_fail
/// use rescue_core::provider_usage_receipt::ProviderUsageReceipt;
/// let _: ProviderUsageReceipt = serde_json::from_str("{}").unwrap();
/// ```
/// ```compile_fail
/// use rescue_core::provider_openai_host::OpenAiTextOutcome;
/// fn serialize_result(outcome: &OpenAiTextOutcome) {
///     let _ = serde_json::to_string(outcome);
/// }
/// ```
/// ```compile_fail
/// use rescue_core::provider_openai_host::OpenAiTextOutcome;
/// let _: OpenAiTextOutcome = serde_json::from_str("{}").unwrap();
/// ```
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod provider_usage_receipt;

#[cfg(all(
    test,
    feature = "provider-openai-host",
    unix,
    not(target_os = "android"),
    not(target_os = "ios")
))]
mod qa31_provider_boundary_tests;

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod relay_session;

pub mod relay_protocol;

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod relay_attempt_journal;

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod relay_mock_backend;

#[cfg(feature = "relay-https-client")]
pub mod relay_https_client;
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod relay_provider_bridge;

#[cfg(all(
    feature = "provider-openai-host",
    feature = "relay-pairing",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod relay_enrollment_journal;
#[cfg(all(
    feature = "provider-openai-host",
    feature = "relay-pairing",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub mod relay_pairing;
#[cfg(feature = "relay-pairing")]
pub mod relay_pairing_protocol;
