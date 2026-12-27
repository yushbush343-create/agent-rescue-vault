//! Local dashboard projection: state and user-reported estimates, not telemetry.
use crate::{
    Project, Result, TaskState,
    agents::{AgentKind, AgentStatus, EvidenceSource},
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskCounts {
    pub total: usize,
    pub pending: usize,
    pub running: usize,
    pub interrupted: usize,
    pub completed: usize,
    pub failed: usize,
    pub cancelled: usize,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusCounts {
    pub idle: usize,
    pub working: usize,
    pub waiting: usize,
    pub blocked: usize,
    pub failed: usize,
    pub disconnected: usize,
    pub recovering: usize,
    pub completed: usize,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentCounts {
    pub total: usize,
    pub simulated: usize,
    pub registered_providers: usize,
    pub unverified_providers: usize,
    /// Historical provider observations cannot establish live connectivity.
    pub observed_providers: usize,
    pub simulated_statuses: StatusCounts,
    pub last_provider_statuses: StatusCounts,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedProgress {
    pub mean_percent: u8,
    pub sample_count: usize,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DashboardSummary {
    pub tasks: TaskCounts,
    pub agents: AgentCounts,
    /// Percentage of all local task records marked completed (floor).
    /// This is lifecycle completion, not percentage of actual effort.
    pub completion_percent: Option<u8>,
    /// Mean of explicit user estimates for running/interrupted tasks only.
    /// Unreported estimates are excluded; no inferred values.
    pub reported_progress: Option<ReportedProgress>,
    pub assigned_tasks: usize,
    /// Pending/interrupted tasks with satisfied prerequisites. This does not
    /// guarantee agent availability or remote execution capability.
    pub ready_tasks: usize,
    pub latest_activity_sequence: Option<u64>,
    /// Last loaded or committed revision, not evidence all in-memory edits
    /// have been saved. None for a newly created project.
    pub saved_revision: Option<u64>,
}
impl StatusCounts {
    fn increment(&mut self, status: AgentStatus) {
        *match status {
            AgentStatus::Idle => &mut self.idle,
            AgentStatus::Working => &mut self.working,
            AgentStatus::Waiting => &mut self.waiting,
            AgentStatus::Blocked => &mut self.blocked,
            AgentStatus::Failed => &mut self.failed,
            AgentStatus::Disconnected => &mut self.disconnected,
            AgentStatus::Recovering => &mut self.recovering,
            AgentStatus::Completed => &mut self.completed,
        } += 1;
    }
}

/// Validate source state before projecting it, and never infer provider health
/// from an assignment, task state, or historical observation.
pub fn summarize(project: &Project) -> Result<DashboardSummary> {
    project.validate()?;
    let mut s = DashboardSummary::default();
    let mut estimate_sum: usize = 0;
    let mut estimate_count: usize = 0;
    for task in project.tasks() {
        s.tasks.total += 1;
        *match task.state() {
            TaskState::Pending => &mut s.tasks.pending,
            TaskState::Running => &mut s.tasks.running,
            TaskState::Interrupted => &mut s.tasks.interrupted,
            TaskState::Completed => &mut s.tasks.completed,
            TaskState::Failed => &mut s.tasks.failed,
            TaskState::Cancelled => &mut s.tasks.cancelled,
        } += 1;
        if let (TaskState::Running | TaskState::Interrupted, Some(percent)) =
            (task.state(), task.reported_progress())
        {
            estimate_sum += usize::from(percent);
            estimate_count += 1;
        }
    }
    s.completion_percent = s
        .tasks
        .completed
        .checked_mul(100)
        .and_then(|count| count.checked_div(s.tasks.total))
        .map(|p| p as u8);
    s.reported_progress = estimate_sum
        .checked_div(estimate_count)
        .map(|mean| ReportedProgress {
            mean_percent: mean as u8,
            sample_count: estimate_count,
        });
    for agent in project.agents().agents() {
        s.agents.total += 1;
        match agent.kind() {
            AgentKind::Simulated => {
                s.agents.simulated += 1;
                s.agents.simulated_statuses.increment(agent.status());
            }
            AgentKind::Provider { .. } => {
                s.agents.registered_providers += 1;
                match agent.evidence() {
                    EvidenceSource::ProviderObservation => s.agents.observed_providers += 1,
                    _ => s.agents.unverified_providers += 1,
                }
                s.agents
                    .last_provider_statuses
                    .increment(agent.historical_provider_status().unwrap_or(agent.status()));
            }
        }
    }
    s.assigned_tasks = project.agents().assignments().len();
    s.ready_tasks = project.workflow().ready_tasks(project.tasks()).len();
    s.latest_activity_sequence = project.workflow().events().back().map(|e| e.sequence);
    s.saved_revision = Some(project.revision()).filter(|&revision| revision != 0);
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Store, TaskState,
        agents::{AgentKind, AgentRole},
        simulation,
    };
    #[test]
    fn empty_project_does_not_invent_metrics() {
        let p = Project::new("empty", "Empty project").unwrap();
        assert_eq!(summarize(&p).unwrap(), DashboardSummary::default());
    }

    #[test]
    fn ready_counts_respect_dependency_graph() {
        let mut p = Project::new("work", "Work").unwrap();
        p.add_task("first", "First").unwrap();
        p.add_task("second", "Second").unwrap();
        p.set_dependencies("second", &["first".into()]).unwrap();
        let s = summarize(&p).unwrap();
        assert_eq!(s.ready_tasks, 1);
        assert_eq!(s.tasks.pending, 2);
        assert_eq!(s.completion_percent, Some(0));
        p.transition("first", TaskState::Running).unwrap();
        p.transition("first", TaskState::Completed).unwrap();
        let s = summarize(&p).unwrap();
        assert_eq!(s.ready_tasks, 1);
        assert_eq!(s.tasks.completed, 1);
        assert_eq!(s.completion_percent, Some(50));
    }

    #[test]
    fn agents_are_counted_by_evidence_not_registration_as_connectivity() {
        let mut p = Project::new("work", "Work").unwrap();
        p.add_task("first", "First").unwrap();
        p.register_agent(
            "sim",
            "Simulated",
            AgentRole::Developer,
            AgentKind::Simulated,
        )
        .unwrap();
        p.register_agent(
            "provider",
            "Provider",
            AgentRole::Developer,
            AgentKind::Provider {
                name: "Example".into(),
            },
        )
        .unwrap();
        simulation::start(&mut p, "first", "sim").unwrap();
        let s = summarize(&p).unwrap();
        assert_eq!(s.agents.total, 2);
        assert_eq!(s.agents.simulated, 1);
        assert_eq!(s.agents.simulated_statuses.working, 1);
        assert_eq!(s.agents.registered_providers, 1);
        assert_eq!(s.agents.unverified_providers, 1);
        assert_eq!(s.agents.observed_providers, 0);
        assert_eq!(s.agents.last_provider_statuses.disconnected, 1);
        assert_eq!(s.assigned_tasks, 1);
        assert_eq!(s.tasks.running, 1);
        assert_eq!(s.ready_tasks, 0);
    }

    #[test]
    fn legacy_provider_history_survives_store_reopen_without_current_availability() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut p = Project::new("legacy", "Legacy project").unwrap();
        p.add_task("task", "Task").unwrap();
        p.register_agent(
            "provider",
            "Legacy provider",
            AgentRole::Developer,
            AgentKind::Provider {
                name: "Example".into(),
            },
        )
        .unwrap();
        p.register_agent(
            "sim",
            "Local simulation",
            AgentRole::Developer,
            AgentKind::Simulated,
        )
        .unwrap();
        let mut legacy = serde_json::to_value(&p.agents).unwrap();
        legacy["agents"][0]["status"] = "working".into();
        legacy["agents"][0]["evidence"] = "provider_observation".into();
        legacy["assignments"] = serde_json::json!([{"task":"task","agent":"provider"}]);
        p.agents = serde_json::from_value(legacy).unwrap();
        p.transition("task", TaskState::Running).unwrap();
        let saved = store.save(&p, None).unwrap();
        let raw_before = serde_json::to_value(saved.agents()).unwrap();
        let reopened = store.load("legacy").unwrap();
        assert_eq!(serde_json::to_value(reopened.agents()).unwrap(), raw_before);
        let provider = reopened.agents().agent("provider").unwrap();
        assert_eq!(provider.status(), AgentStatus::Disconnected);
        assert_eq!(
            provider.historical_provider_status(),
            Some(AgentStatus::Working)
        );
        let summary = summarize(&reopened).unwrap();
        assert_eq!(summary.agents.observed_providers, 1);
        assert_eq!(summary.agents.last_provider_statuses.working, 1);
        assert_eq!(summary.agents.simulated_statuses.working, 0);
        assert_eq!(summary.assigned_tasks, 1);
        let mut recovered = store.recover("legacy").unwrap();
        assert_eq!(recovered.tasks()[0].state(), TaskState::Interrupted);
        assert_eq!(
            serde_json::to_value(recovered.agents()).unwrap(),
            raw_before
        );
        assert!(
            recovered
                .handoff_stopped("task", "provider", "sim")
                .is_err()
        );
        assert!(recovered.release_stopped("task", "provider").is_err());
        assert!(simulation::start(&mut recovered, "task", "provider").is_err());
        assert_eq!(recovered.agents().assignee("task"), Some("provider"));
    }

    #[test]
    fn user_estimates_are_separate_from_completion() {
        let mut p = Project::new("work", "Work").unwrap();
        for id in ["a", "b", "c", "d"] {
            p.add_task(id, id).unwrap();
        }
        for id in ["a", "b", "c"] {
            p.transition(id, TaskState::Running).unwrap();
        }
        p.record_task_progress("a", 80).unwrap();
        p.record_task_progress("b", 20).unwrap();
        p.record_task_progress("c", 100).unwrap();
        p.transition("a", TaskState::Interrupted).unwrap();
        p.transition("c", TaskState::Completed).unwrap();
        let s = summarize(&p).unwrap();
        assert_eq!(s.completion_percent, Some(25));
        assert_eq!(
            s.reported_progress,
            Some(ReportedProgress {
                mean_percent: 50,
                sample_count: 2
            })
        );
    }

    #[test]
    fn revision_and_activity_indicators_come_from_local_state() {
        let mut p = Project::new("work", "Work").unwrap();
        p.add_task("a", "A").unwrap();
        let before = summarize(&p).unwrap();
        assert_eq!(before.saved_revision, None);
        assert_eq!(before.latest_activity_sequence, Some(0));
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        store.save(&p, None).unwrap();
        let restored = store.load("work").unwrap();
        let after = summarize(&restored).unwrap();
        assert_eq!(after.saved_revision, Some(1));
        assert_eq!(after.latest_activity_sequence, Some(0));
        assert_eq!(after.tasks, before.tasks);
    }

    #[test]
    fn malformed_task_estimate_rejected_not_averaged() {
        let mut p = Project::new("work", "Work").unwrap();
        p.add_task("a", "A").unwrap();
        p.tasks[0].reported_progress = Some(101);
        assert!(matches!(
            summarize(&p),
            Err(crate::RescueError::Invalid("progress range"))
        ));
    }

    #[test]
    fn cancelled_failed_and_unreported_tasks_are_not_fabricated_progress() {
        let mut p = Project::new("work", "Work").unwrap();
        for id in ["a", "b", "c"] {
            p.add_task(id, id).unwrap();
        }
        p.transition("a", TaskState::Cancelled).unwrap();
        p.transition("b", TaskState::Running).unwrap();
        p.record_task_progress("b", 90).unwrap();
        p.transition("b", TaskState::Failed).unwrap();
        p.transition("c", TaskState::Running).unwrap();
        let s = summarize(&p).unwrap();
        assert_eq!(s.tasks.cancelled, 1);
        assert_eq!(s.tasks.failed, 1);
        assert_eq!(s.tasks.running, 1);
        assert_eq!(s.reported_progress, None);
        assert_eq!(s.completion_percent, Some(0));
    }
}
