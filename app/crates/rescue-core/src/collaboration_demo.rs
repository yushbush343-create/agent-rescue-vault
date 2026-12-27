//! An explicit, bounded, local five-agent rehearsal. The exercise uses the same
//! durable project, task, recovery and collaboration APIs as the app.
//! There is no inference, provider dispatch, or external command execution.

use crate::{
    Project, RescueError, Result, TaskState,
    collaboration::{ChatSpeaker, MessageKind},
    database::DatabaseStore,
    recovery::RecoveryContext,
    simulation,
};

/// Readback evidence calculated from the finished, reopened local project.
/// Counts describe scripted exercise state, not real AI work or model usage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RehearsalSummary {
    pub project_id: String,
    pub revision: u64,
    pub simulated_agents: usize,
    pub completed_tasks: usize,
    pub isolated_chat_entries: usize,
    pub shared_task_messages: usize,
    pub handoff_to: String,
}

/// Rehearse the actual local state machine with fixed exercise messages.
/// Invoke only after explicit user consent in an app-private store.
/// The selected project ID must be new. Existing projects are never reset or
/// replaced. Each committed stage is retained if a later stage fails.
pub fn run(store: &DatabaseStore, id: &str) -> Result<RehearsalSummary> {
    const TASK: &str = "implementation";
    const AGENTS: [(&str, &str, &str); 5] = [
        ("team-leader", "Plan", "Scripted planning response"),
        ("team-researcher", "Research", "Scripted research response"),
        (
            "team-developer",
            "Implement",
            "Scripted development response",
        ),
        ("team-tester", "Verify", "Scripted testing response"),
        ("team-reviewer", "Review", "Scripted review response"),
    ];
    let mut p = Project::new(id, "Five-agent local collaboration rehearsal")?;
    p.create_simulated_team()?;
    for (task, title, previous) in [
        ("planning", "Plan exercise", None),
        ("research", "Record research", Some("planning")),
        (TASK, "Rehearse interrupted work", Some("research")),
        ("verification", "Verify recovered work", Some(TASK)),
        ("review", "Review exercise", Some("verification")),
    ] {
        p.add_task(task, title)?;
        if let Some(previous) = previous {
            p.set_dependencies(task, &[previous.into()])?;
        }
    }
    for (agent, prompt, response) in AGENTS {
        p.append_agent_chat(agent, ChatSpeaker::Operator, prompt)?;
        p.append_agent_chat(agent, ChatSpeaker::SimulatedAgent, response)?;
    }
    // The existing transactional CAS protects both SQLite and legacy IDs.
    let mut p = store.save(&p, None)?;

    simulation::start(&mut p, "planning", "team-leader")?;
    p.post_task_message(
        TASK,
        "team-leader",
        MessageKind::Update,
        "Follow five ordered exercise stages.",
    )?;
    simulation::complete(&mut p, "planning", "team-leader")?;

    simulation::start(&mut p, "research", "team-researcher")?;
    p.post_task_message(
        TASK,
        "team-researcher",
        MessageKind::Finding,
        "Check task identity, ownership and the saved estimate after interruption.",
    )?;
    simulation::complete(&mut p, "research", "team-researcher")?;

    simulation::start(&mut p, TASK, "team-developer")?;
    p.record_task_progress(TASK, 50)?;
    p.post_task_message(
        TASK,
        "team-developer",
        MessageKind::Update,
        "Exercise-only progress estimate: 50%.",
    )?;
    let p = store.save(&p, Some(p.revision()))?;
    let reopened = store.load(id)?;
    if reopened != p {
        return Err(RescueError::Invalid(
            "rehearsal did not preserve the running snapshot",
        ));
    }

    // Explicitly mark this known scripted simulation stopped, then record a
    // shared handoff note and the durable checkpoint at its exact revision.
    let mut stopped = store.recover_local_task(id, TASK, reopened.revision())?;
    stopped.post_task_message(
        TASK,
        "team-developer",
        MessageKind::Handoff,
        "Scripted interruption: transfer the stopped task and saved context.",
    )?;
    let stopped = store.save(&stopped, Some(stopped.revision()))?;
    let context = RecoveryContext {
        summary: "Local scripted interruption at a 50% exercise estimate.".into(),
        next_action: "Review the shared task channel and resume the local simulation.".into(),
        remaining_work: vec!["Finish the remaining simulated work.".into()],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    };
    let checkpoint =
        store.save_recovery_checkpoint(id, TASK, stopped.revision(), context.clone())?;
    let (mut resumed, handoff) = store.handoff_simulated(
        id,
        TASK,
        "team-developer",
        "team-reviewer",
        stopped.revision(),
        context,
    )?;
    if resumed.agents().assignee(TASK) != Some("team-reviewer")
        || !resumed.tasks().iter().any(|task| {
            task.id() == TASK
                && task.state() == TaskState::Interrupted
                && task.reported_progress() == Some(50)
        })
        || resumed.collaboration() != stopped.collaboration()
    {
        return Err(RescueError::Invalid(
            "rehearsal handoff did not preserve interrupted task and histories",
        ));
    }

    simulation::start(&mut resumed, TASK, "team-reviewer")?;
    resumed.record_task_progress(TASK, 100)?;
    simulation::complete(&mut resumed, TASK, "team-reviewer")?;

    simulation::start(&mut resumed, "verification", "team-tester")?;
    resumed.post_task_message(
        TASK,
        "team-tester",
        MessageKind::Finding,
        "The scripted handoff preserved the stopped task and histories.",
    )?;
    simulation::complete(&mut resumed, "verification", "team-tester")?;

    simulation::start(&mut resumed, "review", "team-reviewer")?;
    resumed.post_task_message(
        TASK,
        "team-reviewer",
        MessageKind::Review,
        "The local rehearsal has reached its review stage.",
    )?;
    simulation::complete(&mut resumed, "review", "team-reviewer")?;
    let finished = store.save(&resumed, Some(resumed.revision()))?;

    // Each load opens the app-private database again; compare real persisted
    // state and the historical checkpoint/receipt, not just in-memory data.
    let p = store.load(id)?;
    if p != finished
        || store.latest_recovery_checkpoint(id, TASK)? != Some(checkpoint)
        || store.latest_handoff_receipt(id, TASK)? != Some(handoff.clone())
    {
        return Err(RescueError::Invalid(
            "rehearsal database readback did not match committed evidence",
        ));
    }
    let chat_count: usize = AGENTS
        .iter()
        .map(|(agent, _, _)| p.collaboration().agent_chat(agent).count())
        .sum();
    Ok(RehearsalSummary {
        project_id: p.id().to_owned(),
        revision: p.revision(),
        simulated_agents: p.agents().agents().len(),
        completed_tasks: p
            .tasks()
            .iter()
            .filter(|task| task.state() == TaskState::Completed)
            .count(),
        isolated_chat_entries: chat_count,
        shared_task_messages: p.collaboration().task_messages(TASK).count(),
        handoff_to: handoff.to_agent,
    })
}
