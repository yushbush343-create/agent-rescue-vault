use rescue_core::{Project, TaskState, database::DatabaseStore, tasks::ActivityKind};

#[test]
fn rename_task_is_validated_and_persisted_without_leaking_title_in_export() {
    let root = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(root.path());
    let mut project = Project::new("project", "Original").unwrap();
    project.add_task("first", "Old title").unwrap();
    project.add_task("second", "Second").unwrap();
    project
        .set_dependencies("second", &["first".into()])
        .unwrap();
    let mut project = db.save(&project, None).unwrap();
    let before = project.clone();
    for (id, title) in [("missing", "Valid"), ("first", ""), ("first", "a\nb")] {
        assert!(project.rename_task(id, title).is_err());
        assert_eq!(project, before);
    }
    project.rename_task("first", "New private title").unwrap();
    assert_eq!(project.tasks()[0].title(), "New private title");
    assert_eq!(project.workflow().dependencies("second"), ["first"]);
    assert_eq!(
        project.workflow().events().back().unwrap().kind,
        ActivityKind::Renamed
    );
    let renamed = project.clone();
    project.rename_task("first", "New private title").unwrap();
    assert_eq!(project, renamed);
    let project = db.save(&project, Some(project.revision())).unwrap();
    let loaded = db.load("project").unwrap();
    assert_eq!(project, loaded);
    let doc = rescue_core::memory_export::render_task_history(&loaded).unwrap();
    assert!(doc.as_str().contains("Renamed"));
    assert!(!doc.as_str().contains("private title"));
    let mut project = loaded;
    project.transition("first", TaskState::Running).unwrap();
    assert!(
        project
            .rename_task("first", "Changed while running")
            .is_err()
    );
    project.transition("first", TaskState::Completed).unwrap();
    assert!(
        project
            .rename_task("first", "Changed after completion")
            .is_err()
    );
}
