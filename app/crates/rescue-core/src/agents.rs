//! Agent identity and assignment lifecycle. Connectivity is not implied by registration.
use super::{Project, RescueError, Result, Task, TaskState, validate_id, validate_title};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_AGENTS: usize = 256;
const MAX_ASSIGNMENTS: usize = 4096;

/// A registered local simulation or a named, not necessarily connected, provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AgentKind {
    Simulated,
    Provider { name: String },
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    Orchestrator,
    Developer,
    Researcher,
    Reviewer,
    Tester,
    Debugger,
    Designer,
    SecurityAuditor,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Idle,
    Working,
    Waiting,
    Blocked,
    Failed,
    Disconnected,
    Recovering,
    Completed,
}

/// Describes the source of a status, not the authority to use a provider.
/// Historical provider observations are retained for compatibility only.
/// No execution connector currently exists; this enum never grants authority.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    LocalSimulation,
    Unverified,
    ProviderObservation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    id: String,
    name: String,
    role: AgentRole,
    kind: AgentKind,
    status: AgentStatus,
    evidence: EvidenceSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    task: String,
    agent: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentRegistry {
    agents: Vec<Agent>,
    assignments: Vec<Assignment>,
}

// Conservative registration-only shape guard; not a secret scanner.
// Historical serialized labels remain readable for compatibility and must
// not be treated as authorization or exported as free-form text.
fn provider_metadata_is_credential_like(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xapp-",
        "api_key",
        "apikey",
        "token_",
        "secret_",
        "password_",
        "bearer ",
        "api key",
    ];
    value.contains('@')
        || value.contains("://")
        || PREFIXES.iter().any(|prefix| {
            lower.match_indices(prefix).any(|(offset, _)| {
                offset == 0 || !lower.as_bytes()[offset - 1].is_ascii_alphanumeric()
            })
        })
        || value
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|segment| segment.len() >= 32)
}

impl AgentRegistry {
    pub fn is_empty(&self) -> bool {
        self.agents.is_empty() && self.assignments.is_empty()
    }
    pub fn agents(&self) -> &[Agent] {
        &self.agents
    }
    pub fn assignments(&self) -> &[Assignment] {
        &self.assignments
    }
    pub fn register(
        &mut self,
        id: &str,
        name: &str,
        role: AgentRole,
        kind: AgentKind,
    ) -> Result<()> {
        validate_id(id)?;
        validate_title(name)?;
        if self.agents.len() >= MAX_AGENTS || self.agents.iter().any(|a| a.id == id) {
            return Err(RescueError::Invalid("duplicate agent or agent limit"));
        }
        let (status, evidence) = match &kind {
            AgentKind::Simulated => (AgentStatus::Idle, EvidenceSource::LocalSimulation),
            AgentKind::Provider { name: provider } => {
                validate_title(provider)?;
                if [id, name, provider.as_str()]
                    .iter()
                    .any(|value| provider_metadata_is_credential_like(value))
                {
                    return Err(RescueError::Invalid(
                        "provider registration requires non-secret descriptive metadata",
                    ));
                }
                (AgentStatus::Disconnected, EvidenceSource::Unverified)
            }
        };
        self.agents.push(Agent {
            id: id.into(),
            name: name.into(),
            role,
            kind,
            status,
            evidence,
        });
        Ok(())
    }
    pub fn agent(&self, id: &str) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id)
    }
    pub fn assignee(&self, task: &str) -> Option<&str> {
        self.assignments
            .iter()
            .find(|a| a.task == task)
            .map(|a| a.agent.as_str())
    }
    fn has_assignment(&self, agent: &str) -> bool {
        self.assignments.iter().any(|a| a.agent == agent)
    }
    fn ensure_available(&self, agent: &str) -> Result<()> {
        let a = self
            .agent(agent)
            .ok_or(RescueError::Invalid("unknown agent"))?;
        if !matches!(a.kind, AgentKind::Simulated)
            || a.status != AgentStatus::Idle
            || a.evidence != EvidenceSource::LocalSimulation
            || self.has_assignment(agent)
        {
            return Err(RescueError::Invalid("agent unavailable"));
        }
        Ok(())
    }
    /// Assign one stopped, unfinished task. Registration or assignment does not
    /// execute commands, start a remote agent, or imply that work has begun.
    pub fn assign(&mut self, task: &Task, agent: &str) -> Result<()> {
        if !matches!(task.state(), TaskState::Pending | TaskState::Interrupted) {
            return Err(RescueError::Invalid("task not assignable"));
        }
        if self.assignments.len() >= MAX_ASSIGNMENTS || self.assignee(task.id()).is_some() {
            return Err(RescueError::Invalid("task assigned or assignment limit"));
        }
        self.ensure_available(agent)?;
        self.assignments.push(Assignment {
            task: task.id().into(),
            agent: agent.into(),
        });
        Ok(())
    }
    /// Caller must establish that the previous execution is stopped. This is an
    /// ownership change, not a connector operation or automatic resume.
    pub fn handoff(&mut self, task: &Task, from: &str, to: &str) -> Result<()> {
        if task.state() != TaskState::Interrupted
            || self.assignee(task.id()) != Some(from)
            || from == to
        {
            return Err(RescueError::Invalid(
                "handoff requires interrupted current assignment",
            ));
        }
        let source = self
            .agent(from)
            .ok_or(RescueError::Invalid("unknown agent"))?;
        if !matches!(source.kind, AgentKind::Simulated) {
            return Err(RescueError::Invalid(
                "legacy provider assignment has no verified stopped execution",
            ));
        }
        if matches!(
            source.status,
            AgentStatus::Working | AgentStatus::Waiting | AgentStatus::Blocked
        ) {
            return Err(RescueError::Invalid("previous agent still active"));
        }
        self.ensure_available(to)?;
        let assignment = self
            .assignments
            .iter_mut()
            .find(|a| a.task == task.id())
            .ok_or(RescueError::Invalid("missing assignment"))?;
        assignment.agent = to.into();
        self.clear_active_status(from);
        Ok(())
    }
    /// Release the owner after a task is stopped; an executing task remains owned.
    pub fn release(&mut self, task: &Task, agent: &str) -> Result<()> {
        if task.state() == TaskState::Running || self.assignee(task.id()) != Some(agent) {
            return Err(RescueError::Invalid(
                "release requires stopped current assignment",
            ));
        }
        let source = self
            .agent(agent)
            .ok_or(RescueError::Invalid("unknown agent"))?;
        if !matches!(source.kind, AgentKind::Simulated) {
            return Err(RescueError::Invalid(
                "legacy provider assignment has no verified stopped execution",
            ));
        }
        if matches!(
            source.status,
            AgentStatus::Working | AgentStatus::Waiting | AgentStatus::Blocked
        ) {
            return Err(RescueError::Invalid("agent still active"));
        }
        self.assignments.retain(|a| a.task != task.id());
        self.clear_active_status(agent);
        Ok(())
    }
    fn clear_active_status(&mut self, id: &str) {
        if let Some(a) = self.agents.iter_mut().find(|a| {
            a.id == id
                && a.status == AgentStatus::Recovering
                && matches!(a.kind, AgentKind::Simulated)
        }) {
            a.status = AgentStatus::Idle;
        }
    }
    fn evidence_matches(kind: &AgentKind, status: AgentStatus, evidence: EvidenceSource) -> bool {
        match kind {
            AgentKind::Simulated => evidence == EvidenceSource::LocalSimulation,
            AgentKind::Provider { .. } => match evidence {
                EvidenceSource::LocalSimulation => false,
                EvidenceSource::Unverified => status == AgentStatus::Disconnected,
                EvidenceSource::ProviderObservation => true,
            },
        }
    }
    fn requires_assignment(status: AgentStatus) -> bool {
        matches!(
            status,
            AgentStatus::Working
                | AgentStatus::Waiting
                | AgentStatus::Blocked
                | AgentStatus::Recovering
        )
    }
    /// Record local simulated status only. No provider execution connector is
    /// implemented; a caller-supplied provider observation is never accepted.
    /// Historical provider records can be reopened but not promoted to authority.
    pub fn record_status(
        &mut self,
        agent: &str,
        status: AgentStatus,
        evidence: EvidenceSource,
    ) -> Result<()> {
        let assigned = self.has_assignment(agent);
        let a = self
            .agents
            .iter_mut()
            .find(|a| a.id == agent)
            .ok_or(RescueError::Invalid("unknown agent"))?;
        if !matches!(a.kind, AgentKind::Simulated) || evidence != EvidenceSource::LocalSimulation {
            return Err(RescueError::Invalid(
                "status evidence does not match agent kind",
            ));
        }
        if Self::requires_assignment(status) && !assigned {
            return Err(RescueError::Invalid("active agent has no assignment"));
        }
        a.status = status;
        a.evidence = evidence;
        Ok(())
    }
    /// Validate deserialized data against actual project task IDs.
    pub fn validate_against(&self, project: &Project) -> Result<()> {
        if self.agents.len() > MAX_AGENTS || self.assignments.len() > MAX_ASSIGNMENTS {
            return Err(RescueError::Invalid("agent or assignment limit"));
        }
        let mut ids = HashSet::new();
        for a in &self.agents {
            validate_id(&a.id)?;
            validate_title(&a.name)?;
            if let AgentKind::Provider { name } = &a.kind {
                validate_title(name)?;
            }
            if !ids.insert(a.id.as_str()) || !Self::evidence_matches(&a.kind, a.status, a.evidence)
            {
                return Err(RescueError::Invalid("duplicate agent or invalid evidence"));
            }
        }
        let task_ids: HashSet<_> = project.tasks().iter().map(Task::id).collect();
        let mut assigned_tasks = HashSet::new();
        let mut assigned_agents = HashSet::new();
        for a in &self.assignments {
            if !task_ids.contains(a.task.as_str())
                || !ids.contains(a.agent.as_str())
                || !assigned_tasks.insert(a.task.as_str())
                || !assigned_agents.insert(a.agent.as_str())
            {
                return Err(RescueError::Invalid("invalid or duplicate assignment"));
            }
        }
        if self.agents.iter().any(|a| {
            Self::requires_assignment(a.status) && !assigned_agents.contains(a.id.as_str())
        }) {
            return Err(RescueError::Invalid("active agent has no assignment"));
        }
        Ok(())
    }
    /// Called during explicit stopped-execution recovery. Keep ownership so a
    /// human or authorized agent can hand off; never initiate duplicate work.
    pub fn mark_interrupted(&mut self) -> bool {
        let mut changed = false;
        for a in &mut self.agents {
            let next = match &a.kind {
                // Preserve legacy evidence and ownership as history; no
                // connector exists to verify or resume remote execution.
                AgentKind::Provider { .. } => None,
                AgentKind::Simulated
                    if matches!(
                        a.status,
                        AgentStatus::Working | AgentStatus::Waiting | AgentStatus::Blocked
                    ) =>
                {
                    Some((AgentStatus::Recovering, EvidenceSource::LocalSimulation))
                }
                AgentKind::Simulated => None,
            };
            if let Some((status, evidence)) =
                next.filter(|(s, e)| *s != a.status || *e != a.evidence)
            {
                a.status = status;
                a.evidence = evidence;
                changed = true;
            }
        }
        changed
    }
}

impl Agent {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn role(&self) -> AgentRole {
        self.role
    }
    pub fn kind(&self) -> &AgentKind {
        &self.kind
    }
    /// Effective execution status. Catalog registration and historical
    /// records cannot prove provider connectivity or availability.
    pub fn status(&self) -> AgentStatus {
        match self.kind {
            AgentKind::Simulated => self.status,
            AgentKind::Provider { .. } => AgentStatus::Disconnected,
        }
    }
    /// Legacy stored observation only, never a current status or capability.
    pub fn historical_provider_status(&self) -> Option<AgentStatus> {
        (matches!(self.kind, AgentKind::Provider { .. })
            && self.evidence == EvidenceSource::ProviderObservation)
            .then_some(self.status)
    }
    pub fn evidence(&self) -> EvidenceSource {
        self.evidence
    }
}

impl Assignment {
    pub fn task(&self) -> &str {
        &self.task
    }
    pub fn agent(&self) -> &str {
        &self.agent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Project, AgentRegistry) {
        let mut p = Project::new("proj", "Fixture").unwrap();
        p.add_task("t1", "First").unwrap();
        p.add_task("t2", "Second").unwrap();
        let mut r = AgentRegistry::default();
        r.register("a1", "Sim one", AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
        r.register("a2", "Sim two", AgentRole::Reviewer, AgentKind::Simulated)
            .unwrap();
        r.register(
            "p1",
            "External provider",
            AgentRole::Developer,
            AgentKind::Provider {
                name: "Provider".into(),
            },
        )
        .unwrap();
        (p, r)
    }

    #[test]
    fn registration_is_explicitly_simulated_or_unverified() {
        let (_p, r) = fixture();
        assert_eq!(r.agents[0].status(), AgentStatus::Idle);
        assert_eq!(r.agents[0].evidence(), EvidenceSource::LocalSimulation);
        assert_eq!(r.agents[2].status(), AgentStatus::Disconnected);
        assert_eq!(r.agents[2].evidence(), EvidenceSource::Unverified);
    }

    #[test]
    fn validates_duplicate_and_unsafe_registration() {
        let (_p, mut r) = fixture();
        assert!(
            r.register("a1", "Duplicate", AgentRole::Tester, AgentKind::Simulated)
                .is_err()
        );
        assert!(
            r.register(
                "../unsafe",
                "Unsafe",
                AgentRole::Tester,
                AgentKind::Simulated
            )
            .is_err()
        );
        assert!(
            r.register(
                "new",
                "Name",
                AgentRole::Tester,
                AgentKind::Provider { name: " ".into() }
            )
            .is_err()
        );
        assert_eq!(r.agents().len(), 3);
    }

    #[test]
    fn provider_registration_rejects_credential_like_ids_labels_and_provider_names() {
        let (_p, mut r) = fixture();
        let before = serde_json::to_vec(&r).unwrap();
        for (id, label, provider) in [
            ("ghs_fixture", "Description", "Example"),
            ("agent-sk-fixture", "Description", "Example"),
            ("new", "Label ghU_fixture", "Example"),
            ("new", "Label", "Example github_pat_fixture"),
            ("new", "Label", "https://example.invalid"),
            ("new", "user@example.invalid", "Example"),
            ("new", "Label", "Bearer fixture"),
            ("new", "01234567890123456789012345678901", "Example"),
        ] {
            let error = r
                .register(
                    id,
                    label,
                    AgentRole::Developer,
                    AgentKind::Provider {
                        name: provider.into(),
                    },
                )
                .unwrap_err();
            assert_eq!(
                error.to_string(),
                "invalid state: provider registration requires non-secret descriptive metadata"
            );
            assert_eq!(serde_json::to_vec(&r).unwrap(), before);
        }
        r.register(
            "new",
            "Review José",
            AgentRole::Developer,
            AgentKind::Provider {
                name: "Example AI".into(),
            },
        )
        .unwrap();
        assert_eq!(r.agent("new").unwrap().status(), AgentStatus::Disconnected);
    }

    #[test]
    fn assignments_are_exclusive_and_do_not_fabricate_activity() {
        let (p, mut r) = fixture();
        r.assign(&p.tasks()[0], "a1").unwrap();
        assert!(r.assign(&p.tasks()[0], "a2").is_err());
        assert!(r.assign(&p.tasks()[1], "a1").is_err());
        assert!(r.assign(&p.tasks()[1], "p1").is_err());
        assert_eq!(r.assignments()[0].agent(), "a1");
        assert_eq!(r.agents()[0].status(), AgentStatus::Idle);
        r.validate_against(&p).unwrap();
    }

    #[test]
    fn handoff_requires_interruption_and_current_assignment() {
        let (mut p, mut r) = fixture();
        r.assign(&p.tasks()[0], "a1").unwrap();
        p.transition("t1", TaskState::Running).unwrap();
        assert!(r.handoff(&p.tasks()[0], "a1", "a2").is_err());
        p.transition("t1", TaskState::Interrupted).unwrap();
        assert!(r.handoff(&p.tasks()[0], "a2", "a1").is_err());
        r.handoff(&p.tasks()[0], "a1", "a2").unwrap();
        assert_eq!(r.assignments()[0].agent(), "a2");
        assert_eq!(r.agents()[1].status(), AgentStatus::Idle);
    }

    #[test]
    fn provider_and_simulation_status_evidence_cannot_be_confused() {
        let (p, mut r) = fixture();
        assert!(
            r.record_status("p1", AgentStatus::Working, EvidenceSource::LocalSimulation)
                .is_err()
        );
        assert!(
            r.record_status(
                "a1",
                AgentStatus::Working,
                EvidenceSource::ProviderObservation
            )
            .is_err()
        );
        assert!(
            r.record_status("p1", AgentStatus::Working, EvidenceSource::Unverified)
                .is_err()
        );
        assert!(
            r.record_status("a1", AgentStatus::Working, EvidenceSource::LocalSimulation)
                .is_err()
        );
        r.assign(&p.tasks()[0], "a1").unwrap();
        r.record_status("a1", AgentStatus::Working, EvidenceSource::LocalSimulation)
            .unwrap();
        for status in [
            AgentStatus::Idle,
            AgentStatus::Working,
            AgentStatus::Waiting,
            AgentStatus::Blocked,
            AgentStatus::Failed,
            AgentStatus::Disconnected,
            AgentStatus::Recovering,
            AgentStatus::Completed,
        ] {
            assert!(
                r.record_status("p1", status, EvidenceSource::ProviderObservation)
                    .is_err()
            );
        }
        assert!(
            r.record_status("p1", AgentStatus::Disconnected, EvidenceSource::Unverified)
                .is_err()
        );
        assert!(r.assign(&p.tasks()[1], "p1").is_err());
        assert_eq!(r.agents()[2].status(), AgentStatus::Disconnected);
        assert_eq!(r.agents()[2].evidence(), EvidenceSource::Unverified);
    }

    #[test]
    fn legacy_observations_and_assignments_reopen_as_history_without_authority() {
        let (mut p, mut r) = fixture();
        r.assign(&p.tasks()[0], "a1").unwrap();
        r.record_status("a1", AgentStatus::Working, EvidenceSource::LocalSimulation)
            .unwrap();
        p.transition("t1", TaskState::Running).unwrap();
        // Simulate existing persisted pre-connector observations without
        // using today's denied public status recording path.
        r.agents[2].status = AgentStatus::Idle;
        r.agents[2].evidence = EvidenceSource::ProviderObservation;
        let bytes = serde_json::to_vec(&r).unwrap();
        let mut restored: AgentRegistry = serde_json::from_slice(&bytes).unwrap();
        restored.validate_against(&p).unwrap();
        assert_eq!(serde_json::to_vec(&restored).unwrap(), bytes);
        assert_eq!(restored.agents[2].status(), AgentStatus::Disconnected);
        assert_eq!(
            restored.agents[2].historical_provider_status(),
            Some(AgentStatus::Idle)
        );
        assert!(restored.assign(&p.tasks()[1], "p1").is_err());
        p.transition("t1", TaskState::Interrupted).unwrap();
        assert!(restored.handoff(&p.tasks()[0], "a1", "p1").is_err());

        // Already persisted ownership is not silently discarded or treated
        // as stopped: retain history but require future trusted stopped proof.
        restored.agents[2].status = AgentStatus::Working;
        restored.assignments.push(Assignment {
            task: "t2".into(),
            agent: "p1".into(),
        });
        restored.validate_against(&p).unwrap();
        assert!(restored.mark_interrupted());
        assert_eq!(restored.agents[0].status(), AgentStatus::Recovering);
        assert_eq!(restored.agents[2].status(), AgentStatus::Disconnected);
        assert_eq!(
            restored.agents[2].historical_provider_status(),
            Some(AgentStatus::Working)
        );
        assert_eq!(
            restored.agents[2].evidence(),
            EvidenceSource::ProviderObservation
        );
        assert!(!restored.mark_interrupted());
        assert_eq!(restored.assignments().len(), 2);
        p.transition("t2", TaskState::Running).unwrap();
        p.transition("t2", TaskState::Interrupted).unwrap();
        assert!(restored.release(&p.tasks()[1], "p1").is_err());
        assert!(restored.handoff(&p.tasks()[1], "p1", "a2").is_err());
        assert_eq!(restored.assignee("t2"), Some("p1"));
        restored.validate_against(&p).unwrap();
    }

    #[test]
    fn releases_only_stopped_tasks() {
        let (mut p, mut r) = fixture();
        r.assign(&p.tasks()[0], "a1").unwrap();
        p.transition("t1", TaskState::Running).unwrap();
        assert!(r.release(&p.tasks()[0], "a1").is_err());
        p.transition("t1", TaskState::Completed).unwrap();
        r.release(&p.tasks()[0], "a1").unwrap();
        assert!(r.assignments().is_empty());
    }

    #[test]
    fn rejects_forged_registry_structure() {
        let (p, mut r) = fixture();
        r.assign(&p.tasks()[0], "a1").unwrap();
        r.assignments[0].task = "missing".into();
        assert!(r.validate_against(&p).is_err());
        r.assignments[0].task = "t1".into();
        r.agents[0].evidence = EvidenceSource::ProviderObservation;
        assert!(r.validate_against(&p).is_err());
    }

    #[test]
    fn registry_round_trip_preserves_assignment_and_evidence() {
        let (p, mut r) = fixture();
        r.assign(&p.tasks()[0], "a1").unwrap();
        let bytes = serde_json::to_vec(&r).unwrap();
        let restored: AgentRegistry = serde_json::from_slice(&bytes).unwrap();
        restored.validate_against(&p).unwrap();
        assert_eq!(restored, r);
    }
}
