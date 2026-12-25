//! Explicit local simulation workflow. No provider dispatch or remote execution.
use crate::{
    Project, RescueError, Result, TaskState,
    agents::{AgentKind, AgentStatus},
};

/// Work on a candidate copy; do not alter assignments, status, or activity
/// history unless the entire operation succeeds. Persistent storage remains the
/// caller's responsibility (e.g. Store::save with its revision guard).
fn transaction(p: &mut Project, f: impl FnOnce(&mut Project) -> Result<()>) -> Result<()> {
    let mut candidate = p.clone();
    f(&mut candidate)?;
    *p = candidate;
    Ok(())
}

fn simulated_status(p: &Project, agent: &str) -> Result<AgentStatus> {
    let a = p
        .agents()
        .agent(agent)
        .ok_or(RescueError::Invalid("unknown agent"))?;
    if a.kind() != &AgentKind::Simulated {
        return Err(RescueError::Invalid("operation requires a simulated agent"));
    }
    Ok(a.status())
}

fn ensure_owner(p: &Project, task: &str, agent: &str) -> Result<()> {
    if p.agents().assignee(task) != Some(agent) {
        return Err(RescueError::Invalid(
            "operation requires current assignment",
        ));
    }
    Ok(())
}

/// Explicitly start or resume a simulated task, assigning an available agent
/// if needed. Does not initiate an actual provider request or run any command.
pub fn start(p: &mut Project, task: &str, agent: &str) -> Result<()> {
    transaction(p, |q| {
        let status = simulated_status(q, agent)?;
        match q.agents().assignee(task) {
            None => {
                if status == AgentStatus::Completed {
                    q.record_simulated_status(agent, AgentStatus::Idle)?;
                }
                q.assign(task, agent)?;
            }
            Some(owner)
                if owner == agent
                    && matches!(status, AgentStatus::Idle | AgentStatus::Recovering) => {}
            _ => return Err(RescueError::Invalid("task or agent unavailable")),
        }
        q.transition(task, TaskState::Running)?;
        q.record_simulated_status(agent, AgentStatus::Working)
    })
}

/// Simulate interruption. The task remains assigned, with no work executing.
pub fn interrupt(p: &mut Project, task: &str, agent: &str) -> Result<()> {
    transaction(p, |q| {
        ensure_owner(q, task, agent)?;
        if simulated_status(q, agent)? != AgentStatus::Working {
            return Err(RescueError::Invalid("simulation is not working"));
        }
        q.transition(task, TaskState::Interrupted)?;
        q.record_simulated_status(agent, AgentStatus::Recovering)
    })
}

/// Transfer ownership of an interrupted simulation. Starting the destination
/// is a separate explicit operation, allowing context review before resumption.
pub fn reassign(p: &mut Project, task: &str, from: &str, to: &str) -> Result<()> {
    transaction(p, |q| {
        let source = simulated_status(q, from)?;
        let target = simulated_status(q, to)?;
        if source != AgentStatus::Recovering {
            return Err(RescueError::Invalid(
                "source simulation must be interrupted",
            ));
        }
        if target == AgentStatus::Completed {
            q.record_simulated_status(to, AgentStatus::Idle)?;
        }
        q.handoff_stopped(task, from, to)
    })
}

/// Finish a running simulation and release its exclusive assignment. The
/// agent's last status remains Completed until it is explicitly started again.
pub fn complete(p: &mut Project, task: &str, agent: &str) -> Result<()> {
    transaction(p, |q| {
        ensure_owner(q, task, agent)?;
        if simulated_status(q, agent)? != AgentStatus::Working {
            return Err(RescueError::Invalid("simulation is not working"));
        }
        q.transition(task, TaskState::Completed)?;
        q.record_simulated_status(agent, AgentStatus::Completed)?;
        q.release_stopped(task, agent)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Store, TaskState,
        agents::{AgentKind, AgentRole, AgentStatus, EvidenceSource},
    };

    fn fixture() -> Project {
        let mut p = Project::new("demo", "Simulation project").unwrap();
        p.add_task("work", "Implement test").unwrap();
        p.add_task("other", "Review implementation").unwrap();
        for id in ["first", "second"] {
            p.register_agent(id, id, AgentRole::Developer, AgentKind::Simulated)
                .unwrap();
        }
        p.register_agent(
            "remote",
            "Remote provider",
            AgentRole::Developer,
            AgentKind::Provider {
                name: "Example".into(),
            },
        )
        .unwrap();
        p
    }
    fn task_state(p: &Project, task: &str) -> TaskState {
        p.tasks().iter().find(|t| t.id() == task).unwrap().state()
    }
    fn status(p: &Project, id: &str) -> AgentStatus {
        p.agents().agent(id).unwrap().status()
    }

    #[test]
    fn simulated_workflow_survives_restart_and_reassignment() {
        let mut p = fixture();
        start(&mut p, "work", "first").unwrap();
        assert_eq!(task_state(&p, "work"), TaskState::Running);
        assert_eq!(status(&p, "first"), AgentStatus::Working);
        assert_eq!(p.agents().assignee("work"), Some("first"));
        assert_eq!(
            p.agents().agent("first").unwrap().evidence(),
            EvidenceSource::LocalSimulation
        );

        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        store.save(&p, None).unwrap();
        let mut restored = store.recover("demo").unwrap();
        assert_eq!(task_state(&restored, "work"), TaskState::Interrupted);
        assert_eq!(status(&restored, "first"), AgentStatus::Recovering);

        reassign(&mut restored, "work", "first", "second").unwrap();
        assert_eq!(task_state(&restored, "work"), TaskState::Interrupted);
        assert_eq!(status(&restored, "first"), AgentStatus::Idle);
        assert_eq!(status(&restored, "second"), AgentStatus::Idle);
        assert_eq!(restored.agents().assignee("work"), Some("second"));
        start(&mut restored, "work", "second").unwrap();
        complete(&mut restored, "work", "second").unwrap();
        assert_eq!(task_state(&restored, "work"), TaskState::Completed);
        assert_eq!(status(&restored, "second"), AgentStatus::Completed);
        assert_eq!(restored.agents().assignee("work"), None);

        let rev = restored.revision();
        let saved = store.save(&restored, Some(rev)).unwrap();
        assert_eq!(saved, store.load("demo").unwrap());
    }

    #[test]
    fn explicit_interruption_retains_owner_and_allows_resume() {
        let mut p = fixture();
        start(&mut p, "work", "first").unwrap();
        interrupt(&mut p, "work", "first").unwrap();
        assert_eq!(task_state(&p, "work"), TaskState::Interrupted);
        assert_eq!(status(&p, "first"), AgentStatus::Recovering);
        assert_eq!(p.agents().assignee("work"), Some("first"));
        start(&mut p, "work", "first").unwrap();
        assert_eq!(task_state(&p, "work"), TaskState::Running);
        assert_eq!(status(&p, "first"), AgentStatus::Working);
    }

    #[test]
    fn failed_dependency_leaves_no_assignment_or_status_change() {
        let mut p = fixture();
        p.set_dependencies("work", &["other".into()]).unwrap();
        let before = p.clone();
        assert!(start(&mut p, "work", "first").is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn running_task_cannot_start_twice_or_be_reassigned() {
        let mut p = fixture();
        start(&mut p, "work", "first").unwrap();
        let before = p.clone();
        assert!(start(&mut p, "work", "first").is_err());
        assert!(start(&mut p, "work", "second").is_err());
        assert!(reassign(&mut p, "work", "first", "second").is_err());
        assert!(start(&mut p, "other", "first").is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn wrong_owner_cannot_alter_running_or_interrupted_task() {
        let mut p = fixture();
        start(&mut p, "work", "first").unwrap();
        let before = p.clone();
        assert!(interrupt(&mut p, "work", "second").is_err());
        assert!(complete(&mut p, "work", "second").is_err());
        assert_eq!(p, before);
        interrupt(&mut p, "work", "first").unwrap();
        let before = p.clone();
        assert!(complete(&mut p, "work", "first").is_err());
        assert!(reassign(&mut p, "work", "second", "first").is_err());
        assert!(start(&mut p, "work", "second").is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn completed_agent_can_explicitly_start_new_task() {
        let mut p = fixture();
        start(&mut p, "work", "first").unwrap();
        complete(&mut p, "work", "first").unwrap();
        start(&mut p, "other", "first").unwrap();
        assert_eq!(task_state(&p, "work"), TaskState::Completed);
        assert_eq!(task_state(&p, "other"), TaskState::Running);
        assert_eq!(status(&p, "first"), AgentStatus::Working);
        assert_eq!(p.agents().assignee("other"), Some("first"));
    }

    #[test]
    fn handoff_to_busy_agent_rolls_back() {
        let mut p = fixture();
        start(&mut p, "work", "first").unwrap();
        interrupt(&mut p, "work", "first").unwrap();
        start(&mut p, "other", "second").unwrap();
        let before = p.clone();
        assert!(reassign(&mut p, "work", "first", "second").is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn remote_provider_cannot_be_started_or_given_simulated_handoff() {
        let mut p = fixture();
        let before = p.clone();
        assert!(start(&mut p, "work", "remote").is_err());
        assert_eq!(p, before);
        start(&mut p, "work", "first").unwrap();
        interrupt(&mut p, "work", "first").unwrap();
        let before = p.clone();
        assert!(reassign(&mut p, "work", "first", "remote").is_err());
        assert_eq!(p, before);
    }
}
