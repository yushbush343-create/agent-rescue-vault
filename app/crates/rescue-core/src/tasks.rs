//! Dependency and activity model. No execution, clock or provider assumptions.
use super::{RescueError, Result, Task, TaskState, validate_id};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const MAX_DEPENDENCIES: usize = 128;
pub const MAX_ACTIVITY_EVENTS: usize = 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskWorkflow {
    dependencies: BTreeMap<String, Vec<String>>,
    activity: VecDeque<ActivityEvent>,
    next_sequence: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityEvent {
    pub sequence: u64,
    pub task_id: String,
    pub kind: ActivityKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActivityKind {
    Created,
    Transition { from: TaskState, to: TaskState },
    DependenciesChanged,
    Renamed,
    ProgressReported { percent: u8 },
    ProgressReset,
    Assigned,
    Released,
    HandedOff,
}

impl TaskWorkflow {
    pub fn is_empty(&self) -> bool {
        self.dependencies.is_empty() && self.activity.is_empty() && self.next_sequence == 0
    }

    pub fn dependencies(&self, id: &str) -> &[String] {
        self.dependencies
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn events(&self) -> &VecDeque<ActivityEvent> {
        &self.activity
    }

    pub fn ready_tasks<'a>(&self, tasks: &'a [Task]) -> Vec<&'a Task> {
        let completed: BTreeSet<_> = tasks
            .iter()
            .filter(|t| t.state() == TaskState::Completed)
            .map(|t| t.id())
            .collect();
        tasks
            .iter()
            .filter(|t| {
                matches!(t.state(), TaskState::Pending | TaskState::Interrupted)
                    && self
                        .dependencies(t.id())
                        .iter()
                        .all(|p| completed.contains(p.as_str()))
            })
            .collect()
    }

    /// Replace the complete prerequisite list of a pending task, atomically.
    /// A failed edit does not change dependencies or history.
    pub fn set_dependencies(
        &mut self,
        tasks: &[Task],
        id: &str,
        prerequisites: &[String],
    ) -> Result<()> {
        validate_id(id)?;
        let task = tasks
            .iter()
            .find(|t| t.id() == id)
            .ok_or(RescueError::Invalid("unknown task"))?;
        if task.state() != TaskState::Pending {
            return Err(RescueError::Invalid(
                "dependencies can only change while pending",
            ));
        }
        if prerequisites.len() > MAX_DEPENDENCIES {
            return Err(RescueError::Invalid("dependency limit"));
        }
        let mut canonical = prerequisites.to_vec();
        canonical.sort_unstable();
        if canonical.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(RescueError::Invalid("duplicate dependency"));
        }
        if canonical == self.dependencies(id) {
            return Ok(());
        }
        let mut candidate = self.clone();
        if canonical.is_empty() {
            candidate.dependencies.remove(id);
        } else {
            candidate.dependencies.insert(id.to_owned(), canonical);
        }
        candidate.record(id, ActivityKind::DependenciesChanged)?;
        candidate.validate(tasks)?;
        *self = candidate;
        Ok(())
    }

    /// Check a proposed transition without modifying any state. A task cannot start
    /// or resume while prerequisites are incomplete, missing, cancelled or failed.
    pub fn check_transition(&self, tasks: &[Task], id: &str, next: TaskState) -> Result<()> {
        let task = tasks
            .iter()
            .find(|t| t.id() == id)
            .ok_or(RescueError::Invalid("unknown task"))?;
        if !task.state().can_transition(next) {
            return Err(RescueError::Invalid("task transition"));
        }
        if next == TaskState::Running
            && !self.dependencies(id).iter().all(|dep| {
                tasks
                    .iter()
                    .any(|t| t.id() == dep && t.state() == TaskState::Completed)
            })
        {
            return Err(RescueError::Invalid("unfinished prerequisite"));
        }
        Ok(())
    }

    pub fn record_created(&mut self, id: &str) -> Result<()> {
        self.record(id, ActivityKind::Created)
    }

    pub(crate) fn record_renamed(&mut self, id: &str) -> Result<()> {
        self.record(id, ActivityKind::Renamed)
    }

    pub(crate) fn record_progress(&mut self, id: &str, percent: u8) -> Result<()> {
        self.record(id, ActivityKind::ProgressReported { percent })
    }

    pub(crate) fn record_ownership(&mut self, id: &str, kind: ActivityKind) -> Result<()> {
        self.record(id, kind)
    }

    pub(crate) fn record_progress_reset(&mut self, id: &str) -> Result<()> {
        self.record(id, ActivityKind::ProgressReset)
    }

    pub fn record_transition(&mut self, id: &str, from: TaskState, to: TaskState) -> Result<()> {
        if !from.can_transition(to) {
            return Err(RescueError::Invalid("activity transition"));
        }
        self.record(id, ActivityKind::Transition { from, to })
    }

    fn record(&mut self, id: &str, kind: ActivityKind) -> Result<()> {
        validate_id(id)?;
        let next = self
            .next_sequence
            .checked_add(1)
            .ok_or(RescueError::Invalid("activity sequence overflow"))?;
        if self.activity.len() >= MAX_ACTIVITY_EVENTS {
            self.activity.pop_front();
        }
        self.activity.push_back(ActivityEvent {
            sequence: self.next_sequence,
            task_id: id.into(),
            kind,
        });
        self.next_sequence = next;
        Ok(())
    }

    /// Validate deserialized input; do not treat an imported log as verified
    /// external execution. Use Kahn's algorithm to avoid recursive stack growth
    /// even for an adversarial long dependency chain.
    pub fn validate(&self, tasks: &[Task]) -> Result<()> {
        let by_id: BTreeMap<_, _> = tasks.iter().map(|t| (t.id(), t.state())).collect();
        if by_id.len() != tasks.len() || self.dependencies.len() > tasks.len() {
            return Err(RescueError::Invalid("dependency graph size"));
        }
        let mut indegree: BTreeMap<&str, usize> = by_id.keys().map(|id| (*id, 0)).collect();
        let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, prerequisites) in &self.dependencies {
            let &state = by_id
                .get(id.as_str())
                .ok_or(RescueError::Invalid("unknown task"))?;
            if prerequisites.is_empty()
                || prerequisites.len() > MAX_DEPENDENCIES
                || prerequisites.windows(2).any(|p| p[0] >= p[1])
            {
                return Err(RescueError::Invalid("invalid dependency list"));
            }
            indegree.insert(id, prerequisites.len());
            for dep in prerequisites {
                if dep == id {
                    return Err(RescueError::Invalid("self dependency"));
                }
                let &dep_state = by_id
                    .get(dep.as_str())
                    .ok_or(RescueError::Invalid("unknown dependency"))?;
                if matches!(
                    state,
                    TaskState::Running | TaskState::Completed | TaskState::Interrupted
                ) && dep_state != TaskState::Completed
                {
                    return Err(RescueError::Invalid(
                        "unfinished prerequisite of started task",
                    ));
                }
                dependents.entry(dep).or_default().push(id);
            }
        }
        let mut queue: VecDeque<_> = indegree
            .iter()
            .filter_map(|(&id, &n)| (n == 0).then_some(id))
            .collect();
        let mut visited = 0;
        while let Some(id) = queue.pop_front() {
            visited += 1;
            if let Some(children) = dependents.get(id) {
                for child in children {
                    let n = indegree
                        .get_mut(child)
                        .ok_or(RescueError::Invalid("unknown dependent"))?;
                    *n -= 1;
                    if *n == 0 {
                        queue.push_back(child);
                    }
                }
            }
        }
        if visited != tasks.len() {
            return Err(RescueError::Invalid("dependency cycle"));
        }

        let len = self.activity.len() as u64;
        if len > MAX_ACTIVITY_EVENTS as u64
            || (len == 0 && self.next_sequence != 0)
            || self.next_sequence < len
            || self.next_sequence > len && len < MAX_ACTIVITY_EVENTS as u64
        {
            return Err(RescueError::Invalid("activity bounds"));
        }
        let first = self.next_sequence - len;
        let mut historical_states: BTreeMap<&str, TaskState> = BTreeMap::new();
        let mut seen_events = BTreeSet::new();
        let mut progress = BTreeMap::new();
        for (i, event) in self.activity.iter().enumerate() {
            if event.sequence != first + i as u64 || !by_id.contains_key(event.task_id.as_str()) {
                return Err(RescueError::Invalid("activity sequence or task"));
            }
            let id = event.task_id.as_str();
            match event.kind {
                ActivityKind::Created => {
                    if seen_events.contains(id) {
                        return Err(RescueError::Invalid(
                            "duplicate or late task creation history",
                        ));
                    }
                    historical_states.insert(id, TaskState::Pending);
                }
                ActivityKind::Transition { from, to } => {
                    if !from.can_transition(to)
                        || historical_states.get(id).is_some_and(|last| *last != from)
                    {
                        return Err(RescueError::Invalid("activity transition"));
                    }
                    historical_states.insert(id, to);
                }
                ActivityKind::ProgressReported { percent } => {
                    if percent > 100
                        || historical_states
                            .get(id)
                            .is_some_and(|state| *state != TaskState::Running)
                    {
                        return Err(RescueError::Invalid("progress activity"));
                    }
                    progress.insert(id, Some(percent));
                }
                ActivityKind::ProgressReset => {
                    if historical_states
                        .get(id)
                        .is_some_and(|state| *state != TaskState::Pending)
                    {
                        return Err(RescueError::Invalid("progress reset outside pending task"));
                    }
                    progress.insert(id, None);
                }
                ActivityKind::Assigned | ActivityKind::Released | ActivityKind::HandedOff => {
                    if historical_states
                        .get(id)
                        .is_some_and(|state| match event.kind {
                            ActivityKind::Assigned => {
                                !matches!(state, TaskState::Pending | TaskState::Interrupted)
                            }
                            ActivityKind::Released => *state == TaskState::Running,
                            ActivityKind::HandedOff => *state != TaskState::Interrupted,
                            _ => false,
                        })
                    {
                        return Err(RescueError::Invalid(
                            "ownership activity during invalid task state",
                        ));
                    }
                }
                ActivityKind::DependenciesChanged | ActivityKind::Renamed => {
                    if historical_states
                        .get(id)
                        .is_some_and(|state| *state != TaskState::Pending)
                    {
                        return Err(RescueError::Invalid(
                            "edit activity during non-pending task",
                        ));
                    }
                }
            }
            seen_events.insert(id);
        }
        for (id, percent) in progress {
            if tasks
                .iter()
                .find(|t| t.id() == id)
                .and_then(Task::reported_progress)
                != percent
            {
                return Err(RescueError::Invalid(
                    "progress activity does not match task",
                ));
            }
        }
        for (id, historical) in historical_states {
            if by_id.get(id) != Some(&historical) {
                return Err(RescueError::Invalid("activity does not match task state"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task(id: &str, state: TaskState) -> Task {
        Task {
            id: id.into(),
            title: id.into(),
            state,
            reported_progress: None,
        }
    }
    #[test]
    fn graph_rejects_cycles_and_missing_nodes_transactionally() {
        let tasks = vec![
            task("a", TaskState::Pending),
            task("b", TaskState::Pending),
            task("c", TaskState::Pending),
        ];
        let mut w = TaskWorkflow::default();
        w.set_dependencies(&tasks, "a", &["b".into()]).unwrap();
        w.set_dependencies(&tasks, "b", &["c".into()]).unwrap();
        let snapshot = w.clone();
        assert!(w.set_dependencies(&tasks, "c", &["a".into()]).is_err());
        assert!(
            w.set_dependencies(&tasks, "c", &["missing".into()])
                .is_err()
        );
        assert!(w.set_dependencies(&tasks, "a", &["a".into()]).is_err());
        assert!(
            w.set_dependencies(&tasks, "c", &["a".into(), "a".into()])
                .is_err()
        );
        assert_eq!(w, snapshot);
        w.validate(&tasks).unwrap();
    }

    #[test]
    fn running_requires_completed_dependencies_and_legal_transition() {
        let mut tasks = vec![task("a", TaskState::Pending), task("b", TaskState::Pending)];
        let mut w = TaskWorkflow::default();
        w.set_dependencies(&tasks, "a", &["b".into()]).unwrap();
        assert!(w.check_transition(&tasks, "a", TaskState::Running).is_err());
        assert!(
            w.check_transition(&tasks, "b", TaskState::Completed)
                .is_err()
        );
        assert_eq!(
            w.ready_tasks(&tasks)
                .iter()
                .map(|t| t.id())
                .collect::<Vec<_>>(),
            vec!["b"]
        );
        tasks[1].state = TaskState::Completed;
        w.check_transition(&tasks, "a", TaskState::Running).unwrap();
        tasks[0].state = TaskState::Running;
        assert!(w.set_dependencies(&tasks, "a", &[]).is_err());
        w.validate(&tasks).unwrap();
        tasks[1].state = TaskState::Failed;
        assert!(w.validate(&tasks).is_err());
    }

    #[test]
    fn bounded_history_keeps_strict_sequences_and_serializes() {
        let tasks = vec![task("t", TaskState::Running)];
        let mut w = TaskWorkflow::default();
        w.record_transition("t", TaskState::Pending, TaskState::Running)
            .unwrap();
        for i in 1..(MAX_ACTIVITY_EVENTS + 7) {
            let (from, to) = if i % 2 == 1 {
                (TaskState::Running, TaskState::Interrupted)
            } else {
                (TaskState::Interrupted, TaskState::Running)
            };
            w.record_transition("t", from, to).unwrap();
        }
        assert_eq!(w.events().len(), MAX_ACTIVITY_EVENTS);
        assert_eq!(w.events().front().unwrap().sequence, 7);
        assert_eq!(
            w.events().back().unwrap().sequence,
            (MAX_ACTIVITY_EVENTS + 6) as u64
        );
        w.validate(&tasks).unwrap();
        let encoded = serde_json::to_string(&w).unwrap();
        let decoded: TaskWorkflow = serde_json::from_str(&encoded).unwrap();
        assert_eq!(w, decoded);
        let mut malformed = decoded;
        malformed.activity[1].sequence = malformed.activity[0].sequence;
        assert!(malformed.validate(&tasks).is_err());
        let mut malformed = w.clone();
        malformed.activity[1].kind = ActivityKind::Transition {
            from: TaskState::Pending,
            to: TaskState::Running,
        };
        assert!(malformed.validate(&tasks).is_err());
        assert!(w.validate(&[task("t", TaskState::Completed)]).is_err());
    }

    #[test]
    fn sequence_overflow_preserves_state() {
        let mut w = TaskWorkflow {
            next_sequence: u64::MAX,
            ..TaskWorkflow::default()
        };
        let before = w.clone();
        assert!(w.record_created("valid").is_err());
        assert_eq!(before, w);
    }
}
