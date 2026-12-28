//! QA38 native workflow tests. UI imports advisory metadata, never executes.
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
            Widget::Row(value, _, _, cmd) if value == label => Some(cmd),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing button {label} on {}", c.presentation().title))
}

fn tap(c: &mut Controller, label: &str, input: &str) {
    execute(c, button(c, label), input);
}

fn new_project(c: &mut Controller, name: &str) {
    execute(c, Command::Screen(Screen::NewProject), "");
    execute(c, Command::CreateProject, name);
    execute(c, Command::Action(Action::Navigate(Route::Agents)), "");
}

#[test]
fn external_coordination_has_separate_read_only_surface() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "First");
    let before = c.project().unwrap().revision();
    tap(&mut c, "External coordination", "");
    assert_eq!(c.presentation().title, "External coordination");
    let view = format!("{:?}", c.presentation().widgets);
    assert!(view.contains("Unverified"), "{view}");
    assert!(view.contains("No live connection"), "{view}");
    assert!(view.contains("No recorded bridge observations"), "{view}");
    assert_eq!(c.project().unwrap().revision(), before);
    assert!(c.project().unwrap().agents().agents().is_empty());
    assert!(c.back());
    assert_eq!(c.presentation().title, "Agents");
}

const SAMPLE_RAW: &str = r#"{"repository":"yushbush343-create/termux-agent-bridge","issue":18,"comment_id":123456789,"created_at":"2026-12-27T23:20:31Z","updated_at":"2026-12-27T23:20:31Z","body":"AGENT_READY | Chat BBT | read-only coordination"}"#;

fn sample() -> String {
    rescue_core::bridge_observation::BridgeObservation::parse_json(SAMPLE_RAW.as_bytes())
        .unwrap()
        .to_metadata_json()
        .unwrap()
}

fn open(c: &mut Controller) {
    execute(c, Command::Action(Action::Navigate(Route::Agents)), "");
    tap(c, "External coordination", "");
}

fn review(c: &mut Controller, metadata: &str) {
    tap(c, "Import bridge observation", "");
    assert_eq!(c.presentation().title, "Import bridge observation");
    assert!(c.presentation().widgets.iter().any(|w| {
        matches!(w, Widget::ContextInput(label, value) if label == "Observation metadata" && value.is_empty())
    }));
    tap(c, "Review metadata", metadata);
    assert_eq!(c.presentation().title, "Review bridge observation");
    assert!(
        !c.presentation()
            .widgets
            .iter()
            .any(|w| { matches!(w, Widget::Input { .. } | Widget::ContextInput(..)) })
    );
}

fn private_contains(c: &Controller, substring: &str) -> bool {
    c.presentation()
        .widgets
        .iter()
        .any(|w| matches!(w, Widget::Text(text, 6) if text.contains(substring)))
}

#[test]
fn exact_review_metadata_persists_and_exact_replay_has_no_effect() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "Bridge");
    open(&mut c);
    let original = c.project().unwrap().clone();
    review(&mut c, &sample());
    assert_eq!(c.project().unwrap(), &original);
    assert!(private_contains(
        &c,
        "termux-agent-bridge/issues/18#issuecomment-123456789"
    ));
    assert!(private_contains(&c, "Content digest (not a signature)"));
    assert!(format!("{:?}", c.presentation().widgets).contains("Unverified"));
    assert!(!c.destination_key().contains("123456789"));
    let save = button(&c, "Record historical observation");
    tap(
        &mut c,
        "Record historical observation",
        "ignored private value",
    );
    assert_eq!(c.presentation().title, "External coordination");
    let first = c.project().unwrap().clone();
    assert_eq!(first.revision(), original.revision() + 1);
    assert_eq!(first.bridge_observations().entries().len(), 1);
    assert_eq!(first.agents(), original.agents());
    assert_eq!(first.tasks(), original.tasks());

    let before = first.revision();
    c.execute(save, String::new());
    assert!(!c.error.is_empty());
    assert_eq!(c.project().unwrap().revision(), before);
    review(&mut c, &sample());
    tap(&mut c, "Record historical observation", "");
    assert_eq!(c.project().unwrap().revision(), before);

    let mut reopened = Controller::new(root.path(), false);
    execute(
        &mut reopened,
        Command::OpenProject(first.id().to_owned()),
        "",
    );
    open(&mut reopened);
    assert!(private_contains(&reopened, "comment 123456789"));
    assert!(format!("{:?}", reopened.presentation().widgets).contains("Unverified"));
    assert_eq!(reopened.project().unwrap(), &first);
}

#[test]
fn malformed_and_credential_bearing_input_is_not_retained_or_saved() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "Malformed");
    open(&mut c);
    let original = c.project().unwrap().clone();
    tap(&mut c, "Import bridge observation", "");
    let malformed = sample().replace(
        "\"content_digest\"",
        "\"body\":\"private-input-canary\",\"content_digest\"",
    );
    c.execute(button(&c, "Review metadata"), malformed);
    assert!(!c.error.is_empty());
    assert_eq!(c.presentation().title, "Import bridge observation");
    assert!(!format!("{:?}", c.presentation().widgets).contains("private-input-canary"));
    assert!(!c.destination_key().contains("private-input-canary"));
    assert!(!c.draft.contains("private-input-canary"));
    assert_eq!(c.project().unwrap(), &original);
    let oversize = "x".repeat(2049);
    c.execute(button(&c, "Review metadata"), oversize);
    assert!(!c.error.is_empty());
    assert_eq!(c.project().unwrap(), &original);
    assert!(c.back());
    assert_eq!(c.presentation().title, "External coordination");
}

#[test]
fn stale_revision_cancel_switch_and_lifecycle_invalidation_deny_replay() {
    let root = tempfile::tempdir().unwrap();
    let mut c = Controller::new(root.path(), true);
    new_project(&mut c, "First");
    open(&mut c);
    review(&mut c, &sample());
    let stale_save = button(&c, "Record historical observation");
    assert!(c.back());
    review(&mut c, &sample());
    c.execute(stale_save.clone(), String::new());
    assert!(!c.error.is_empty());
    assert!(
        c.project()
            .unwrap()
            .bridge_observations()
            .entries()
            .is_empty()
    );
    let current_save = button(&c, "Record historical observation");
    assert!(c.discard_external_coordination());
    c.execute(current_save, String::new());
    assert!(!c.error.is_empty());
    assert!(
        c.project()
            .unwrap()
            .bridge_observations()
            .entries()
            .is_empty()
    );
    open(&mut c);
    review(&mut c, &sample());
    let stale_save = button(&c, "Record historical observation");
    let first_id = c.project().unwrap().id().to_owned();
    let mut loaded = c.store().unwrap().load(&first_id).unwrap();
    let revision = loaded.revision();
    loaded.add_task("changed", "External revision").unwrap();
    c.store().unwrap().save(&loaded, Some(revision)).unwrap();
    c.execute(stale_save.clone(), String::new());
    assert!(!c.error.is_empty());
    assert!(
        c.store()
            .unwrap()
            .load(&first_id)
            .unwrap()
            .bridge_observations()
            .entries()
            .is_empty()
    );
    execute(&mut c, Command::Screen(Screen::Projects), "");
    new_project(&mut c, "Second");
    open(&mut c);
    c.execute(stale_save, String::new());
    assert!(!c.error.is_empty());
    assert!(
        c.project()
            .unwrap()
            .bridge_observations()
            .entries()
            .is_empty()
    );
}
