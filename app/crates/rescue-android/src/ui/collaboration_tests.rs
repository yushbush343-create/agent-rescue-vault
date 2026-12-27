//! Native presentation-driven tests. Every action is taken through a widget
//! exposed by the actual Rust-owned Android UI, except stale callback probes.
use super::*;

fn execute(c: &mut Controller, cmd: Command, input: &str) {
    c.execute(cmd, input.to_owned());
    assert!(c.error.is_empty(), "{}", c.error);
}

fn button(c: &Controller, label: &str) -> Command {
    c.presentation()
        .widgets
        .into_iter()
        .find_map(|widget| match widget {
            Widget::Button(value, cmd) | Widget::SecondaryButton(value, cmd) if value == label => {
                Some(cmd)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing button {label} on {}", c.presentation().title))
}

fn tap(c: &mut Controller, label: &str, input: &str) {
    execute(c, button(c, label), input);
}

fn row(c: &Controller, label: &str) -> Command {
    c.presentation()
        .widgets
        .into_iter()
        .find_map(|widget| match widget {
            Widget::Row(title, _, _, cmd) if title == label => Some(cmd),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing row {label} on {}", c.presentation().title))
}

fn private_body(c: &Controller, expected: &str) -> bool {
    c.presentation()
        .widgets
        .iter()
        .any(|w| matches!(w, Widget::Text(body, 6) if body == expected))
}

fn new_project(c: &mut Controller, name: &str) {
    execute(c, Command::Screen(Screen::NewProject), "");
    execute(c, Command::CreateProject, name);
    execute(c, Command::Action(Action::Navigate(Route::Agents)), "");
}

fn team(c: &mut Controller) {
    tap(c, "Create five-agent simulated team", "");
    assert_eq!(c.project().unwrap().agents().agents().len(), 5);
}

#[test]
fn offline_team_creates_five_roles_and_isolated_durable_chats() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "Workshop");
    team(&mut c);
    let team_ids = c
        .project()
        .unwrap()
        .agents()
        .agents()
        .iter()
        .map(|a| (a.id().to_owned(), a.role()))
        .collect::<Vec<_>>();
    assert_eq!(
        team_ids,
        vec![
            ("team-leader".into(), AgentRole::Orchestrator),
            ("team-researcher".into(), AgentRole::Researcher),
            ("team-developer".into(), AgentRole::Developer),
            ("team-tester".into(), AgentRole::Tester),
            ("team-reviewer".into(), AgentRole::Reviewer),
        ]
    );

    let open = row(&c, "Leader");
    execute(&mut c, open, "");
    assert_eq!(c.presentation().title, "Agent chat");
    tap(&mut c, "Record operator entry", "");
    assert_eq!(c.presentation().title, "Record local chat entry");
    tap(&mut c, "Save local entry", "Plan note 📝");
    assert!(private_body(&c, "Plan note 📝"));
    tap(&mut c, "Record simulated reply", "");
    tap(&mut c, "Save local entry", "Mock reply");
    assert!(private_body(&c, "Mock reply"));
    assert!(c.back());
    assert_eq!(c.presentation().title, "Agents");
    let open = row(&c, "Researcher");
    execute(&mut c, open, "");
    assert!(!private_body(&c, "Plan note 📝"));
    assert!(!private_body(&c, "Mock reply"));
    let id = c.project().unwrap().id().to_owned();
    let mut reopened = Controller::new(root.path(), false);
    execute(&mut reopened, Command::OpenProject(id), "");
    execute(
        &mut reopened,
        Command::Action(Action::Navigate(Route::Agents)),
        "",
    );
    let open = row(&reopened, "Leader");
    execute(&mut reopened, open, "");
    assert!(private_body(&reopened, "Plan note 📝"));
    assert!(private_body(&reopened, "Mock reply"));
}

#[test]
fn stale_or_cancelled_chat_composer_cannot_write_into_another_project() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "First");
    team(&mut c);
    let id = c.project().unwrap().id().to_owned();
    let open = row(&c, "Leader");
    execute(&mut c, open, "");
    tap(&mut c, "Record operator entry", "");
    let stale_save = button(&c, "Save local entry");
    let mut other = c.store().unwrap().load(&id).unwrap();
    let revision = other.revision();
    other.add_task("external", "Concurrent task").unwrap();
    c.store().unwrap().save(&other, Some(revision)).unwrap();
    c.execute(stale_save.clone(), "private stale canary".into());
    assert!(!c.error.is_empty());
    assert!(!format!("{:?}", c.presentation().widgets).contains("private stale canary"));
    execute(&mut c, Command::Screen(Screen::Projects), "");
    new_project(&mut c, "Second");
    team(&mut c);
    c.execute(stale_save, "switch canary".into());
    assert!(!c.error.is_empty());
    assert!(!format!("{:?}", c.presentation().widgets).contains("switch canary"));
    let open = row(&c, "Leader");
    execute(&mut c, open, "");
    assert!(!private_body(&c, "private stale canary"));
    assert!(!private_body(&c, "switch canary"));
}

#[test]
fn shared_task_channel_survives_recovery_but_not_cross_task_leakage() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "Workspace");
    team(&mut c);
    execute(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
    execute(&mut c, Command::Screen(Screen::NewTask), "");
    execute(&mut c, Command::CreateTask, "Build");
    execute(&mut c, Command::Screen(Screen::NewTask), "");
    execute(&mut c, Command::CreateTask, "Unrelated task");
    execute(&mut c, Command::Action(Action::SelectTask(0)), "");
    tap(&mut c, "Shared task channel", "");
    assert_eq!(c.presentation().title, "Shared task channel");
    tap(&mut c, "Record task message", "");
    let pick = row(&c, "Leader");
    execute(&mut c, pick, "");
    tap(&mut c, "Update", "");
    tap(&mut c, "Save task message", "Build plan");
    assert!(private_body(&c, "Build plan"));
    c.back();
    execute(&mut c, Command::Action(Action::Assign), "");
    execute(&mut c, Command::Action(Action::Start), "");
    execute(&mut c, Command::Action(Action::Interrupt), "");
    execute(&mut c, Command::Action(Action::Handoff), "");
    tap(&mut c, "Shared task channel", "");
    assert!(private_body(&c, "Build plan"));
    tap(&mut c, "Record task message", "");
    let pick = row(&c, "Researcher");
    execute(&mut c, pick, "");
    tap(&mut c, "Finding", "");
    tap(&mut c, "Save task message", "Recovered context");
    assert!(private_body(&c, "Recovered context"));

    let id = c.project().unwrap().id().to_owned();
    let mut c = Controller::new(root.path(), true);
    execute(&mut c, Command::OpenProject(id), "");
    execute(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
    execute(&mut c, Command::Action(Action::SelectTask(1)), "");
    tap(&mut c, "Shared task channel", "");
    assert!(!private_body(&c, "Build plan"));
    assert!(!private_body(&c, "Recovered context"));
    assert!(c.back());
    execute(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
    execute(&mut c, Command::Action(Action::SelectTask(0)), "");
    tap(&mut c, "Shared task channel", "");
    assert!(private_body(&c, "Build plan"));
    assert!(private_body(&c, "Recovered context"));
}

#[test]
fn rehearsal_creates_new_disposable_project_and_reopens_real_state() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "Keep this workspace");
    let existing = c.project().unwrap().clone();
    execute(&mut c, Command::Screen(Screen::Projects), "");
    tap(&mut c, "Run local rehearsal", "");
    let rehearsal = c.project().unwrap();
    assert_eq!(rehearsal.id(), "rehearsal-1");
    assert_eq!(rehearsal.agents().agents().len(), 5);
    assert_eq!(rehearsal.tasks().len(), 5);
    assert!(
        rehearsal
            .tasks()
            .iter()
            .all(|t| t.state() == TaskState::Completed)
    );
    assert!(rehearsal.collaboration().agent_chat("team-leader").count() > 0);
    assert!(
        rehearsal
            .collaboration()
            .task_messages("implementation")
            .count()
            > 0
    );
    assert_eq!(c.store().unwrap().load(existing.id()).unwrap(), existing);
    assert_eq!(c.store().unwrap().load(rehearsal.id()).unwrap(), *rehearsal);
    assert!(format!("{:?}", c.presentation().widgets).contains("NO LIVE AI"));
}

#[test]
fn bounded_history_pages_and_composer_lifecycle_discard() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "Paging");
    team(&mut c);
    let open = row(&c, "Leader");
    execute(&mut c, open, "");
    for i in 0..8 {
        tap(&mut c, "Record operator entry", "");
        tap(&mut c, "Save local entry", &format!("Message {i}"));
    }
    assert_eq!(
        c.presentation()
            .widgets
            .iter()
            .filter(|w| matches!(w, Widget::Text(_, 6)))
            .count(),
        6
    );
    assert!(private_body(&c, "Message 7"));
    assert!(!private_body(&c, "Message 0"));
    tap(&mut c, "Older entries", "");
    assert!(private_body(&c, "Message 0"));
    assert_eq!(
        c.presentation()
            .widgets
            .iter()
            .filter(|w| matches!(w, Widget::Text(_, 6)))
            .count(),
        2
    );
    tap(&mut c, "Record operator entry", "");
    let abandoned = button(&c, "Save local entry");
    assert!(c.discard_collaboration());
    assert!(c.collaboration_view.is_none());
    c.execute(abandoned, "Should not be saved".into());
    assert!(!c.error.is_empty());
    let open = row(&c, "Leader");
    execute(&mut c, open, "");
    assert!(!private_body(&c, "Should not be saved"));
}

#[test]
fn cancelling_and_reopening_same_scope_rejects_old_save() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "Same scope");
    team(&mut c);
    let open = row(&c, "Leader");
    execute(&mut c, open, "");
    tap(&mut c, "Record operator entry", "");
    let old_save = button(&c, "Save local entry");
    assert!(c.back());
    tap(&mut c, "Record operator entry", "");
    let new_save = button(&c, "Save local entry");
    c.execute(old_save, "Old entry".into());
    assert!(!c.error.is_empty());
    execute(&mut c, new_save, "Fresh entry");
    assert!(private_body(&c, "Fresh entry"));
    assert!(!private_body(&c, "Old entry"));
}
