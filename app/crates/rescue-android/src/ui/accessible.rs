//! Rust-owned native presentation, independent of JNI for host workflow tests.
//! Java translates this flat view description to standard Android widgets.
use super::*;
use rescue_core::{
    dashboard,
    preferences::{PreferencesStore, ThemePreference, UiPreferences},
};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Projects,
    Main,
    Settings,
    NewProject,
    NewTask,
    NewAgent,
    RenameTask,
    Progress,
}

#[derive(Clone, Debug)]
enum Command {
    OpenProject(String),
    CreateProject,
    CreateTask,
    CreateAgent,
    RenameTask,
    SaveProgress,
    Screen(Screen),
    Action(Action),
    Theme(ThemePreference),
    CatalogPage(usize),
    RefreshCatalog,
}
#[derive(Clone, Debug)]
enum Widget {
    Text(String, i32),
    Input {
        label: &'static str,
        value: String,
        numeric: bool,
    },
    Button(String, Command),
}
#[derive(Clone, Debug)]
struct Presentation {
    title: &'static str,
    widgets: Vec<Widget>,
}
impl Presentation {
    fn new(title: &'static str) -> Self {
        Self {
            title,
            widgets: vec![],
        }
    }
    fn text(&mut self, text: impl Into<String>) {
        self.widgets.push(Widget::Text(text.into(), 0));
    }
    fn secondary(&mut self, text: impl Into<String>) {
        self.widgets.push(Widget::Text(text.into(), 1));
    }
    fn heading(&mut self, text: impl Into<String>) {
        self.widgets.push(Widget::Text(text.into(), 2));
    }
    fn button(&mut self, text: impl Into<String>, cmd: Command) {
        self.widgets.push(Widget::Button(text.into(), cmd));
    }
    fn action(&mut self, text: impl Into<String>, action: Action) {
        self.button(text, Command::Action(action));
    }
    fn input(&mut self, label: &'static str, value: String, numeric: bool) {
        self.widgets.push(Widget::Input {
            label,
            value,
            numeric,
        });
    }
}

struct Controller {
    ui: Ui,
    screen: Screen,
    root: PathBuf,
    theme: ThemePreference,
    system_dark: bool,
    error: String,
    draft: String,
    edit_revision: Option<u64>,
    catalog: Option<rescue_core::database::ProjectCatalog>,
    catalog_error: Option<String>,
    catalog_page: usize,
}
impl Controller {
    fn new(root: &Path, system_dark: bool) -> Self {
        let pref = PreferencesStore::new(root).load();
        let (theme, error) = match pref {
            Ok(p) => (p.theme(), String::new()),
            Err(e) => (
                ThemePreference::System,
                format!("Preferences unreadable; not overwritten: {e}"),
            ),
        };
        let ui = Ui::new(Some(&root.join("state")));
        let screen = if ui.project.is_some() {
            Screen::Main
        } else {
            Screen::Projects
        };
        let mut controller = Self {
            ui,
            root: root.to_owned(),
            screen,
            theme,
            system_dark,
            error,
            draft: String::new(),
            edit_revision: None,
            catalog: None,
            catalog_error: None,
            catalog_page: 0,
        };
        if screen == Screen::Projects {
            controller.refresh_catalog();
        }
        controller
    }
    fn refresh_catalog(&mut self) {
        self.catalog_page = 0;
        match self.store().and_then(Store::list_projects) {
            Ok(catalog) => {
                self.catalog = Some(catalog);
                self.catalog_error = None;
            }
            Err(e) => {
                self.catalog = None;
                self.catalog_error = Some(e.to_string());
            }
        }
    }
    fn back(&mut self) -> bool {
        let cmd = match self.screen {
            Screen::Projects => return false,
            Screen::NewProject | Screen::Settings => Command::Screen(Screen::Projects),
            Screen::NewTask | Screen::NewAgent | Screen::RenameTask | Screen::Progress => {
                Command::Screen(Screen::Main)
            }
            Screen::Main if matches!(self.ui.route, Route::Detail | Route::EditTitle) => {
                Command::Action(Action::Navigate(Route::Tasks))
            }
            Screen::Main if self.ui.route != Route::Dashboard => {
                Command::Action(Action::Navigate(Route::Dashboard))
            }
            Screen::Main => Command::Screen(Screen::Projects),
        };
        self.execute(cmd, String::new());
        true
    }
    fn dark(&self) -> bool {
        match self.theme {
            ThemePreference::System => self.system_dark,
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
        }
    }
    fn store(&self) -> rescue_core::Result<&Store> {
        self.ui
            .store
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid("storage unavailable"))
    }
    fn project(&self) -> rescue_core::Result<&Project> {
        self.ui
            .project
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid("no open project"))
    }
    fn choose_screen(&mut self, screen: Screen) {
        self.screen = screen;
        if screen == Screen::Projects {
            self.refresh_catalog();
        }
        self.draft.clear();
        self.edit_revision = self.ui.project.as_ref().map(Project::revision);
        if screen == Screen::RenameTask {
            self.ui
                .activate(Action::EditTitle, Layout::for_view(360, 640));
            self.draft = self
                .ui
                .title_draft
                .as_ref()
                .map(|(_, s)| s.clone())
                .unwrap_or_default();
        }
        if screen == Screen::Progress {
            self.draft = self
                .ui
                .current_task()
                .and_then(|t| t.reported_progress())
                .map(|v| v.to_string())
                .unwrap_or_default();
        }
    }
    fn execute(&mut self, cmd: Command, input: String) {
        self.error.clear();
        if matches!(
            self.screen,
            Screen::NewProject
                | Screen::NewTask
                | Screen::NewAgent
                | Screen::RenameTask
                | Screen::Progress
        ) {
            // Bound raw untrusted keyboard input before retaining it.
            if input.len() > 4096 {
                self.error = "Input is too long; nothing saved".into();
                return;
            }
            self.draft = input;
        }
        if let Err(e) = self.apply(cmd) {
            self.error = e.to_string();
        }
    }
    fn apply(&mut self, cmd: Command) -> rescue_core::Result<()> {
        match cmd {
            Command::OpenProject(id) => {
                let project = self.store()?.load(&id)?;
                self.ui.project_id = id;
                self.ui.project = Some(project);
                self.ui.navigate(Route::Dashboard);
                self.screen = Screen::Main;
            }
            Command::Screen(Screen::Main) => {
                if self.ui.route == Route::EditTitle {
                    self.ui
                        .activate(Action::TitleCancel, Layout::for_view(360, 640));
                }
                self.choose_screen(Screen::Main);
            }
            Command::Screen(screen) => self.choose_screen(screen),
            Command::Action(action) => {
                self.ui.activate(action, Layout::for_view(360, 640));
            }
            Command::CatalogPage(page) => {
                self.catalog_page = page;
            }
            Command::RefreshCatalog => self.refresh_catalog(),
            Command::Theme(theme) => {
                PreferencesStore::new(&self.root).save(&UiPreferences::new(theme))?;
                self.theme = theme;
            }
            Command::CreateProject => {
                // Identifier generated independently of title; CAS catches a
                // concurrent creation instead of overwriting it.
                let catalog = self.store()?.list_projects()?;
                let id = (1..=10000)
                    .map(|n| format!("project-{n}"))
                    .find(|id| {
                        !catalog.projects.iter().any(|p| &p.id == id)
                            && !catalog.unreadable.contains(id)
                    })
                    .ok_or(rescue_core::RescueError::Invalid("project limit"))?;
                let p = Project::new(&id, &self.draft)?;
                let saved = self.store()?.save(&p, None)?;
                self.ui.project_id = id;
                self.ui.project = Some(saved);
                self.ui.navigate(Route::Dashboard);
                self.screen = Screen::Main;
            }
            Command::CreateTask
            | Command::CreateAgent
            | Command::RenameTask
            | Command::SaveProgress => {
                let original = self.project()?;
                if self.edit_revision != Some(original.revision()) {
                    return Err(rescue_core::RescueError::Invalid(
                        "draft stale; reopen editor",
                    ));
                }
                let revision = original.revision();
                let mut candidate = original.clone();
                match cmd {
                    Command::CreateTask => {
                        let id = (1..=4096)
                            .map(|n| format!("task-{n}"))
                            .find(|id| !candidate.tasks().iter().any(|t| t.id() == id))
                            .ok_or(rescue_core::RescueError::Invalid("task limit"))?;
                        candidate.add_task(&id, &self.draft)?;
                    }
                    Command::CreateAgent => {
                        let id = (1..=256)
                            .map(|n| format!("sim-{n}"))
                            .find(|id| candidate.agents().agent(id).is_none())
                            .ok_or(rescue_core::RescueError::Invalid("agent limit"))?;
                        candidate.register_agent(
                            &id,
                            &self.draft,
                            AgentRole::Developer,
                            AgentKind::Simulated,
                        )?;
                    }
                    Command::RenameTask => {
                        let task = self
                            .ui
                            .current_task()
                            .ok_or(rescue_core::RescueError::Invalid("task missing"))?;
                        candidate.rename_task(task.id(), &self.draft)?;
                    }
                    Command::SaveProgress => {
                        let task = self
                            .ui
                            .current_task()
                            .ok_or(rescue_core::RescueError::Invalid("task missing"))?;
                        // Never accept inferred or provider progress through this UI.
                        if !matches!(task.state(), TaskState::Running)
                            || !original
                                .agents()
                                .assignee(task.id())
                                .and_then(|id| original.agents().agent(id))
                                .is_some_and(|a| matches!(a.kind(), AgentKind::Simulated))
                        {
                            return Err(rescue_core::RescueError::Invalid(
                                "progress requires an active simulated task",
                            ));
                        }
                        let number = self
                            .draft
                            .trim()
                            .parse::<u8>()
                            .ok()
                            .filter(|x| *x <= 100)
                            .ok_or(rescue_core::RescueError::Invalid(
                                "enter a number from 0 to 100",
                            ))?;
                        candidate.record_task_progress(task.id(), number)?;
                    }
                    _ => unreachable!(),
                }
                if candidate != *original {
                    self.ui.project = Some(self.store()?.save(&candidate, Some(revision))?);
                }
                self.ui.title_draft = None;
                if self.ui.route == Route::EditTitle {
                    self.ui.route = Route::Detail;
                }
                self.ui.status = "LOCAL CHECKPOINT SAVED";
                self.screen = Screen::Main;
            }
        }
        Ok(())
    }
    fn presentation(&self) -> Presentation {
        let mut p = Presentation::new(match self.screen {
            Screen::Projects => "Agent Rescue / Projects",
            Screen::Settings => "Settings",
            Screen::NewProject => "Create project",
            Screen::NewTask => "Create task",
            Screen::NewAgent => "Register simulated agent",
            Screen::RenameTask => "Rename task",
            Screen::Progress => "Report simulation progress",
            Screen::Main => match self.ui.route {
                Route::Dashboard => "Dashboard",
                Route::Tasks => "Tasks",
                Route::Agents => "Agents",
                Route::Detail | Route::EditTitle => "Task details",
                Route::About => "About",
            },
        });
        if !self.error.is_empty() {
            p.text(format!("Error: {}", self.error));
        }
        match self.screen {
            Screen::Projects => {
                match &self.catalog {
                    Some(catalog) => {
                        let pages = catalog.projects.len().div_ceil(10).max(1);
                        let page = self.catalog_page.min(pages - 1);
                        for project in catalog.projects.iter().skip(page * 10).take(10) {
                            p.button(
                                format!(
                                    "{} — {} tasks, {} agents",
                                    project.title, project.task_count, project.agent_count
                                ),
                                Command::OpenProject(project.id.clone()),
                            );
                        }
                        p.secondary(format!("Page {}/{}", page + 1, pages));
                        if page > 0 {
                            p.button("Previous page", Command::CatalogPage(page - 1));
                        }
                        if page + 1 < pages {
                            p.button("Next page", Command::CatalogPage(page + 1));
                        }
                        if !catalog.unreadable.is_empty() {
                            p.text(format!(
                                "Unreadable project records: {}",
                                catalog.unreadable.join(", ")
                            ));
                        }
                        if catalog.projects.len() + catalog.unreadable.len()
                            < rescue_core::database::MAX_CATALOG_PROJECTS
                        {
                            p.button("Create project", Command::Screen(Screen::NewProject));
                        } else {
                            p.text("Local project catalog is at capacity.");
                        }
                    }
                    None => p.text(format!(
                        "Project catalog unavailable: {}",
                        self.catalog_error.as_deref().unwrap_or("unknown")
                    )),
                }
                p.button("Refresh catalog", Command::RefreshCatalog);
                p.button("Settings", Command::Screen(Screen::Settings));
            }
            Screen::Settings => {
                p.text(format!("Theme: {:?}", self.theme));
                p.button("Use system theme", Command::Theme(ThemePreference::System));
                p.button("Light theme", Command::Theme(ThemePreference::Light));
                p.button("Dark theme", Command::Theme(ThemePreference::Dark));
                p.button("Back to projects", Command::Screen(Screen::Projects));
            }
            Screen::NewProject
            | Screen::NewTask
            | Screen::NewAgent
            | Screen::RenameTask
            | Screen::Progress => {
                let (label, cmd) = match self.screen {
                    Screen::NewProject => (
                        "Project name (up to 512 UTF-8 bytes)",
                        Command::CreateProject,
                    ),
                    Screen::NewTask => ("Task title (up to 512 UTF-8 bytes)", Command::CreateTask),
                    Screen::NewAgent => (
                        "Simulated agent name (up to 512 UTF-8 bytes)",
                        Command::CreateAgent,
                    ),
                    Screen::RenameTask => {
                        ("Task title (up to 512 UTF-8 bytes)", Command::RenameTask)
                    }
                    Screen::Progress => ("User-reported percent (0–100)", Command::SaveProgress),
                    _ => unreachable!(),
                };
                p.input(label, self.draft.clone(), self.screen == Screen::Progress);
                p.button("Save", cmd);
                p.button(
                    "Cancel",
                    Command::Screen(if self.screen == Screen::NewProject {
                        Screen::Projects
                    } else {
                        Screen::Main
                    }),
                );
            }
            Screen::Main => {
                p.secondary(self.ui.status);
                let Some(project) = &self.ui.project else {
                    p.text("No project open");
                    p.button("Projects", Command::Screen(Screen::Projects));
                    return p;
                };
                p.heading(project.title());
                p.heading("Navigation");
                for (label, route) in [
                    ("Dashboard", Route::Dashboard),
                    ("Tasks", Route::Tasks),
                    ("Agents", Route::Agents),
                    ("About", Route::About),
                ] {
                    if self.ui.route != route {
                        p.action(label, Action::Navigate(route));
                    }
                }
                p.button("Projects", Command::Screen(Screen::Projects));
                p.button("Settings", Command::Screen(Screen::Settings));
                match self.ui.route {
                    Route::Dashboard=>{
                        match dashboard::summarize(project) {
                            Ok(s)=>{
                                p.text(format!("{} tasks · {} completed · {} running · {} interrupted",s.tasks.total,s.tasks.completed,s.tasks.running,s.tasks.interrupted));
                                p.text(format!("{} ready tasks · {} assigned tasks",s.ready_tasks,s.assigned_tasks));
                                p.text(format!("{} registered agents · {} simulated · {} provider records",s.agents.total,s.agents.simulated,s.agents.registered_providers));
                                if let Some(r)=s.reported_progress {
                                    p.text(format!("{}% mean user-reported progress from {} task records",r.mean_percent,r.sample_count));
                                } else {p.text("No reported progress estimates");}
                                p.secondary(format!("Last saved revision {} · latest activity {:?}",s.saved_revision.unwrap_or(0),s.latest_activity_sequence));
                            }
                            Err(e)=>p.text(format!("Dashboard unavailable: {e}")),
                        }
                        p.text("Offline control center. No live AI providers, external execution environments or inferred telemetry.");
                        p.heading("Recent local activity");
                        for event in project.workflow().events().iter().rev().take(8) {
                            p.secondary(format!("{event:?}"));
                        }
                    }
                    Route::Tasks=>{
                        p.button("Create task",Command::Screen(Screen::NewTask));
                        let layout=Layout::for_view(360,640);
                        let page=self.ui.page.min(self.ui.pages(layout)-1);
                        let start=page*layout.rows;
                        for (index,task) in project.tasks().iter().enumerate().skip(start).take(layout.rows) {
                            let progress=task.reported_progress().map(|v|format!(" • {v}% user-reported")).unwrap_or_default();
                            p.action(format!("{} • {:?}{progress}",task.title(),task.state()),Action::SelectTask(index));
                        }
                        if page>0 {p.action("Previous page",Action::PreviousPage);}
                        if page+1<self.ui.pages(layout){p.action("Next page",Action::NextPage);}
                    }
                    Route::Agents=>{
                        p.button("Register simulated agent",Command::Screen(Screen::NewAgent));
                        let layout=Layout::for_view(360,640);
                        let page=self.ui.page.min(self.ui.pages(layout)-1);
                        for agent in project.agents().agents().iter().skip(page*layout.rows).take(layout.rows) {
                            p.heading(agent.name());
                            p.text(format!("{:?} • {:?} • {:?}",agent.kind(),agent.role(),agent.status()));
                            p.secondary(format!("ID: {} · evidence: {:?}",agent.id(),agent.evidence()));
                        }
                        if page>0 {p.action("Previous page",Action::PreviousPage);}
                        if page+1<self.ui.pages(layout){p.action("Next page",Action::NextPage);}
                    }
                    Route::Detail|Route::EditTitle=>{
                        if let Some(task)=self.ui.current_task() {
                            p.heading(task.title());
                            p.text(format!("Task ID: {} · status {:?}",task.id(),task.state()));
                            p.text(format!("Assignee: {}",project.agents().assignee(task.id()).unwrap_or("None")));
                            p.text(format!("Dependencies: {}",project.workflow().dependencies(task.id()).join(", ")));
                            p.text(task.reported_progress().map(|v|format!("{v}% user-reported progress")).unwrap_or("Progress unreported".into()));
                            if task.state()==TaskState::Pending {p.button("Rename task",Command::Screen(Screen::RenameTask));}
                            for (action,label) in self.ui.details_actions().into_iter().flatten(){p.action(label,action);}
                            if task.state()==TaskState::Running && project.agents().assignee(task.id()).and_then(|id|project.agents().agent(id)).is_some_and(|a|matches!(a.kind(),AgentKind::Simulated)) {
                                p.button("Report simulation progress",Command::Screen(Screen::Progress));
                            }
                            p.action("Save local checkpoint",Action::Checkpoint);
                            if let Some(r)=&self.ui.last_handoff {
                                p.heading("Saved recovery handoff");
                                p.text(format!("Original revision {} · recipient {}",r.package.project_revision(),r.to_agent));
                                p.text(r.package.context().summary.clone());
                                p.text(r.package.context().next_action.clone());
                            }
                            p.heading("Task history");
                            for event in project.workflow().events().iter().rev().filter(|event|event.task_id==task.id()).take(12) {
                                p.secondary(format!("{event:?}"));
                            }
                        }else{p.text("Task unavailable");}
                    }
                    Route::About=>p.text("Native Android controls with Rust state and SQLite. Physical device and TalkBack verification pending."),
                }
            }
        }
        p
    }
}

#[cfg(target_os = "android")]
mod jni_bridge {
    use super::*;
    use jni::{
        Env, EnvUnowned, JValue, jni_sig, jni_str,
        objects::{JObject, JString},
        sys::{jboolean, jint, jlong},
    };
    use std::cell::RefCell;

    struct Session {
        id: jlong,
        controller: Controller,
        commands: Vec<Command>,
        first_action: jint,
    }
    // Activity callbacks run on Android UI thread; no mutable UI state shared
    // across threads. Monotone session IDs prevent stale callback use.
    thread_local! {
        static SESSION: RefCell<Option<Session>> = const {RefCell::new(None)};
        static NEXT_ID: std::cell::Cell<jlong> = const {std::cell::Cell::new(1)};
    }
    fn render(env: &mut Env, activity: &JObject, s: &mut Session) -> jni::errors::Result<()> {
        let p = s.controller.presentation();
        s.first_action = s
            .first_action
            .checked_add(s.commands.len() as jint)
            .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
        s.commands.clear();
        let title = env.new_string(p.title)?;
        env.call_method(
            activity,
            jni_str!("beginScreen"),
            jni_sig!("(ZLjava/lang/String;)V"),
            &[
                JValue::Bool(s.controller.dark()),
                JValue::Object(title.as_ref()),
            ],
        )?
        .v()?;
        for widget in p.widgets {
            match widget {
                Widget::Text(text, role) => {
                    let text = env.new_string(text)?;
                    env.call_method(
                        activity,
                        jni_str!("addText"),
                        jni_sig!("(Ljava/lang/String;I)V"),
                        &[JValue::Object(text.as_ref()), JValue::Int(role)],
                    )?
                    .v()?;
                    env.delete_local_ref(text);
                }
                Widget::Input {
                    label,
                    value,
                    numeric,
                } => {
                    let label = env.new_string(label)?;
                    let value = env.new_string(value)?;
                    env.call_method(
                        activity,
                        jni_str!("addInput"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;Z)V"),
                        &[
                            JValue::Object(label.as_ref()),
                            JValue::Object(value.as_ref()),
                            JValue::Bool(numeric),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                    env.delete_local_ref(value);
                }
                Widget::Button(label, cmd) => {
                    let index = s
                        .first_action
                        .checked_add(s.commands.len() as jint)
                        .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
                    s.commands.push(cmd);
                    let label = env.new_string(label)?;
                    env.call_method(
                        activity,
                        jni_str!("addButton"),
                        jni_sig!("(ILjava/lang/String;)V"),
                        &[JValue::Int(index), JValue::Object(label.as_ref())],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                }
            }
        }
        Ok(())
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeCreate<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        path: JString<'a>,
        dark: jboolean,
    ) -> jlong {
        owner
            .with_env(|env| -> jni::errors::Result<jlong> {
                android_logger::init_once(
                    android_logger::Config::default()
                        .with_tag("AgentRescue")
                        .with_max_level(log::LevelFilter::Info),
                );
                let path = PathBuf::from(path.try_to_string(env)?);
                let id = NEXT_ID.with(|counter| {
                    let id = counter.get();
                    counter.set(id.saturating_add(1));
                    id
                });
                let mut s = Session {
                    id,
                    controller: Controller::new(&path, dark),
                    commands: vec![],
                    first_action: 0,
                };
                render(env, &activity, &mut s)?;
                SESSION.with(|slot| *slot.borrow_mut() = Some(s));
                Ok(id)
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeAction<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        index: jint,
        value: JString<'a>,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                let value = value.try_to_string(env)?;
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if let Some(s) = current.as_mut().filter(|s| s.id == session)
                        && let Some(command) = usize::try_from(index.saturating_sub(s.first_action))
                            .ok()
                            .and_then(|i| s.commands.get(i))
                            .cloned()
                    {
                        s.controller.execute(command, value);
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeConfiguration<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        dark: jboolean,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if let Some(s) = current.as_mut().filter(|s| s.id == session) {
                        s.controller.system_dark = dark;
                        // Do not rebuild a live input widget while rotating or
                        // changing font scale; Android handles its existing layout.
                        if !matches!(
                            s.controller.screen,
                            Screen::NewProject
                                | Screen::NewTask
                                | Screen::NewAgent
                                | Screen::RenameTask
                                | Screen::Progress
                        ) {
                            render(env, &activity, s)?;
                        }
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeBack<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
    ) -> jboolean {
        owner
            .with_env(|env| -> jni::errors::Result<jboolean> {
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if let Some(s) = current.as_mut().filter(|s| s.id == session)
                        && s.controller.back()
                    {
                        render(env, &activity, s)?;
                        return Ok(true);
                    }
                    Ok(false)
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeResume<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if let Some(s) = current.as_mut().filter(|s| s.id == session)
                        && matches!(s.controller.screen, Screen::Main | Screen::Projects)
                    {
                        if s.controller.screen == Screen::Projects {
                            s.controller.refresh_catalog();
                        } else {
                            s.controller.ui.refresh();
                        }
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeDestroy<'a>(
        mut owner: EnvUnowned<'a>,
        _activity: JObject<'a>,
        session: jlong,
    ) {
        owner
            .with_env(|_| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if current.as_ref().is_some_and(|s| s.id == session) {
                        *current = None;
                    }
                });
                Ok(())
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn command(c: &mut Controller, cmd: Command, value: &str) {
        c.execute(cmd, value.into());
        assert!(c.error.is_empty(), "{}", c.error);
    }
    #[cfg(unix)]
    #[test]
    fn native_first_launch_through_android_style_private_path() {
        use std::{fs, os::unix::fs::symlink};
        let root = tempfile::tempdir().unwrap();
        let physical = root.path().join("data");
        fs::create_dir_all(physical.join("application/files")).unwrap();
        let user = root.path().join("user");
        fs::create_dir(&user).unwrap();
        symlink(&physical, user.join("0")).unwrap();
        let files = user.join("0/application/files");
        let mut controller = Controller::new(&files, false);
        assert!(
            controller
                .presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Button(_, Command::Screen(Screen::NewProject))))
        );
        command(&mut controller, Command::Screen(Screen::NewProject), "");
        command(&mut controller, Command::CreateProject, "Phone workspace");
        let id = controller.project().unwrap().id().to_owned();
        let mut reopened = Controller::new(&files, false);
        command(&mut reopened, Command::OpenProject(id), "");
        assert_eq!(reopened.project().unwrap().title(), "Phone workspace");
    }
    #[test]
    fn native_workflow_custom_names_progress_handoff() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Proyekto 🌿");
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Alpha");
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Beta");
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Review draft");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Screen(Screen::RenameTask), "");
        command(&mut c, Command::RenameTask, "Inspect — 日本語");
        command(&mut c, Command::Action(Action::Assign), "");
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Screen(Screen::Progress), "");
        command(&mut c, Command::SaveProgress, "37");
        command(&mut c, Command::Action(Action::Checkpoint), "");
        command(&mut c, Command::Action(Action::Interrupt), "");
        command(&mut c, Command::Action(Action::Handoff), "");
        assert_eq!(c.ui.current_task().unwrap().reported_progress(), Some(37));
        assert_eq!(c.ui.current_task().unwrap().title(), "Inspect — 日本語");
        assert!(c.ui.last_handoff.is_some());
        let id = c.project().unwrap().id().to_owned();
        let mut c = Controller::new(root.path(), false);
        command(&mut c, Command::OpenProject(id), "");
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        assert!(c.ui.last_handoff.is_some());
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Action(Action::Complete), "");
        assert_eq!(c.ui.current_task().unwrap().state(), TaskState::Completed);
    }
    #[test]
    fn native_theme_and_invalid_keyboard_inputs() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), false);
        assert!(!c.dark());
        command(&mut c, Command::Theme(ThemePreference::Dark), "");
        assert!(Controller::new(root.path(), false).dark());
        command(&mut c, Command::Screen(Screen::NewProject), "");
        c.execute(Command::CreateProject, " ".into());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::NewProject);
        command(&mut c, Command::CreateProject, "Project");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        let p = c.presentation();
        assert_eq!(p.title, "Create task");
        assert!(p.widgets.iter().any(|w| matches!(
            w,
            Widget::Input {
                label: "Task title (up to 512 UTF-8 bytes)",
                numeric: false,
                ..
            }
        )));
        for widget in p.widgets {
            match widget {
                Widget::Text(value, role) => {
                    assert!(!value.is_empty());
                    assert!((0..=2).contains(&role));
                }
                Widget::Input { value, label, .. } => {
                    assert_eq!(value, "");
                    assert!(!label.is_empty());
                }
                Widget::Button(label, cmd) => {
                    assert!(!label.is_empty());
                    assert!(matches!(
                        cmd,
                        Command::CreateTask | Command::Screen(Screen::Main)
                    ));
                }
            }
        }
        assert!(c.back());
        assert_eq!(c.screen, Screen::Main);
        assert!(c.back());
        assert_eq!(c.screen, Screen::Projects);
        assert!(!c.back());
    }
}
