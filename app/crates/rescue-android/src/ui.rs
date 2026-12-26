//! Small, CPU-only startup surface shared by the Android host and host-side tests.
//! Navigation uses the same rectangles for drawing and input.
use rescue_core::{
    Project, TaskState,
    agents::{AgentKind, AgentRole, AgentStatus},
    database::DatabaseStore as Store,
};
use std::path::Path;

#[cfg(any(test, target_os = "android"))]
mod accessible;

const BG: Color = [13, 20, 32, 255];
const PANEL: Color = [25, 36, 54, 255];
const BORDER: Color = [43, 60, 82, 255];
const INK: Color = [236, 243, 249, 255];
const SECONDARY: Color = [173, 192, 210, 255];
const ACCENT: Color = [73, 220, 181, 255];
const WARN: Color = [252, 185, 103, 255];
type Color = [u8; 4];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Route {
    #[default]
    Dashboard,
    Tasks,
    About,
    Agents,
    Detail,
    EditTitle,
}
impl Route {
    pub(crate) fn from_byte(n: u8) -> Self {
        match n {
            1 => Self::Tasks,
            2 => Self::About,
            3 => Self::Agents,
            _ => Self::Dashboard,
        }
    }
    pub(crate) fn to_byte(self) -> u8 {
        match self {
            Self::Dashboard => 0,
            Self::Tasks => 1,
            Self::About => 2,
            Self::Agents => 3,
            Self::Detail | Self::EditTitle => 1,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Navigate(Route),
    CreateProject,
    PreviousPage,
    NextPage,
    AddTask,
    AddAgent,
    SelectTask(usize),
    Assign,
    Start,
    Interrupt,
    Handoff,
    Complete,
    Checkpoint,
    EditTitle,
    TitleChar(char),
    TitleDelete,
    TitleCancel,
    TitleSave,
    ReportProgress,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}
impl Rect {
    fn contains(self, x: usize, y: usize) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

pub(crate) struct Ui {
    pub(crate) route: Route,
    page: usize,
    selected_task: Option<String>,
    project: Option<Project>,
    project_id: String,
    store: Option<Store>,
    status: &'static str,
    title_draft: Option<(u64, String)>,
    last_handoff: Option<rescue_core::database::HandoffReceipt>,
}
impl Ui {
    pub(crate) fn new(root: Option<&Path>) -> Self {
        let mut ui = Self {
            route: Route::Dashboard,
            page: 0,
            selected_task: None,
            project: None,
            project_id: "local".into(),
            store: root.map(Store::new),
            status: "STORAGE UNAVAILABLE",
            title_draft: None,
            last_handoff: None,
        };
        ui.refresh();
        ui
    }
    pub(crate) fn refresh(&mut self) {
        self.last_handoff = None;
        if let Some(store) = &self.store {
            match store.load(&self.project_id) {
                Ok(project) => {
                    self.status = "LOCAL CHECKPOINT LOADED";
                    self.project = Some(project);
                }
                Err(rescue_core::RescueError::Io(error))
                    if error.kind() == std::io::ErrorKind::NotFound =>
                {
                    self.status = "NO LOCAL PROJECT";
                    self.project = None;
                }
                Err(_) => {
                    self.status = "CHECKPOINT READ FAILED";
                    self.project = None;
                }
            }
        }
        if self.selected_task.is_some() {
            self.load_receipt();
        }
    }
    pub(crate) fn navigate(&mut self, route: Route) {
        self.route = route;
        self.page = 0;
        self.selected_task = None;
        self.title_draft = None;
        self.last_handoff = None;
        self.refresh();
    }
    pub(crate) fn activate(&mut self, action: Action, layout: Layout) {
        self.page = self.page.min(self.pages(layout) - 1);
        match action {
            Action::Navigate(r) => self.navigate(r),
            Action::CreateProject => {
                // Creation is concrete and explicit; save uses compare-and-swap,
                // so even an unseen or corrupt checkpoint is never overwritten.
                if let (Some(store), None) = (&self.store, &self.project) {
                    let result =
                        Project::new("local", "Local workspace").and_then(|p| store.save(&p, None));
                    match result {
                        Ok(p) => {
                            self.project = Some(p);
                            self.status = "LOCAL PROJECT CREATED";
                            self.page = 0;
                        }
                        Err(_) => self.status = "CREATE FAILED - NO OVERWRITE",
                    }
                }
            }
            Action::PreviousPage => self.page = self.page.saturating_sub(1),
            Action::NextPage => {
                if self.page + 1 < self.pages(layout) {
                    self.page += 1
                }
            }
            Action::SelectTask(index) => {
                if let Some(task) = self.project.as_ref().and_then(|p| p.tasks().get(index)) {
                    self.selected_task = Some(task.id().to_owned());
                    self.route = Route::Detail;
                    self.load_receipt();
                }
            }
            Action::EditTitle if self.route == Route::Detail => {
                if let (Some(p), Some(t)) = (&self.project, self.current_task())
                    && t.state() == TaskState::Pending
                {
                    self.title_draft = Some((p.revision(), t.title().to_owned()));
                    self.status = "EDIT TITLE - SAVE OR CANCEL";
                    self.route = Route::EditTitle;
                }
            }
            Action::TitleChar(ch) if self.route == Route::EditTitle => {
                if let Some((_, draft)) = &mut self.title_draft
                    && EDITOR_KEYS.contains(ch)
                    && draft.len() + ch.len_utf8() <= 512
                {
                    draft.push(ch);
                }
            }
            Action::TitleDelete if self.route == Route::EditTitle => {
                if let Some((_, draft)) = &mut self.title_draft {
                    draft.pop();
                }
            }
            Action::TitleCancel if self.route == Route::EditTitle => {
                self.title_draft = None;
                self.route = Route::Detail;
            }
            Action::TitleSave if self.route == Route::EditTitle => self.save_title(),
            Action::EditTitle
            | Action::TitleChar(_)
            | Action::TitleDelete
            | Action::TitleCancel
            | Action::TitleSave => {}
            Action::AddTask
            | Action::AddAgent
            | Action::Assign
            | Action::Start
            | Action::Interrupt
            | Action::Handoff
            | Action::Complete
            | Action::Checkpoint
            | Action::ReportProgress => {
                self.mutate(action);
            }
        }
    }
    fn load_receipt(&mut self) {
        self.last_handoff = None;
        let (Some(store), Some(p), Some(task)) = (&self.store, &self.project, &self.selected_task)
        else {
            return;
        };
        match store.latest_handoff_receipt(p.id(), task) {
            Ok(receipt) => self.last_handoff = receipt,
            Err(_) => self.status = "HANDOFF HISTORY READ FAILED",
        }
    }
    fn save_title(&mut self) {
        let (Some(store), Some(existing), Some((revision, draft)), Some(id)) = (
            &self.store,
            &self.project,
            &self.title_draft,
            &self.selected_task,
        ) else {
            return;
        };
        if existing.revision() != *revision {
            self.title_draft = None;
            self.route = Route::Detail;
            self.status = "TITLE EDIT STALE - REOPEN";
            return;
        }
        let mut candidate = existing.clone();
        match candidate.rename_task(id, draft) {
            Err(_) => {
                self.status = "INVALID TITLE";
            }
            Ok(()) if candidate == *existing => {
                self.title_draft = None;
                self.route = Route::Detail;
            }
            Ok(()) => match store.save(&candidate, Some(*revision)) {
                Ok(p) => {
                    self.project = Some(p);
                    self.title_draft = None;
                    self.route = Route::Detail;
                    self.status = "TASK TITLE SAVED";
                }
                Err(_) => {
                    self.title_draft = None;
                    self.route = Route::Detail;
                    self.refresh();
                    self.status = "TITLE EDIT STALE - REOPEN";
                }
            },
        }
    }
    fn pages(&self, layout: Layout) -> usize {
        self.project.as_ref().map_or(1, |p| {
            let count = if self.route == Route::Agents {
                p.agents().agents().len()
            } else {
                p.tasks().len()
            };
            count.div_ceil(layout.rows).max(1)
        })
    }
    fn current_task(&self) -> Option<&rescue_core::Task> {
        let id = self.selected_task.as_deref()?;
        self.project
            .as_ref()?
            .tasks()
            .iter()
            .find(|task| task.id() == id)
    }
    fn idle_agent(p: &Project) -> Option<&str> {
        p.agents()
            .agents()
            .iter()
            .find(|a| {
                matches!(a.kind(), AgentKind::Simulated)
                    && matches!(a.status(), AgentStatus::Idle | AgentStatus::Completed)
                    && !p
                        .agents()
                        .assignments()
                        .iter()
                        .any(|assignment| assignment.agent() == a.id())
            })
            .map(|a| a.id())
    }
    fn details_actions(&self) -> [Option<(Action, &'static str)>; 2] {
        let (Some(p), Some(task)) = (&self.project, self.current_task()) else {
            return [None, None];
        };
        let assignee = p
            .agents()
            .assignee(task.id())
            .and_then(|id| p.agents().agent(id));
        if assignee.is_some_and(|a| !matches!(a.kind(), AgentKind::Simulated)) {
            return [None, None]; // this offline UI never controls real providers
        }
        let available = Self::idle_agent(p).is_some();
        let ready = p
            .workflow()
            .check_transition(p.tasks(), task.id(), TaskState::Running)
            .is_ok();
        let primary = match (task.state(), assignee) {
            (TaskState::Pending | TaskState::Interrupted, None) if available => {
                Some((Action::Assign, "ASSIGN SIM AGENT"))
            }
            (TaskState::Pending, Some(a)) if ready && a.status() == AgentStatus::Idle => {
                Some((Action::Start, "START SIMULATION"))
            }
            (TaskState::Interrupted, Some(a))
                if ready
                    && (a.status() == AgentStatus::Idle
                        || a.status() == AgentStatus::Recovering) =>
            {
                Some((Action::Start, "RESUME SIMULATION"))
            }
            (TaskState::Running, Some(a)) if a.status() == AgentStatus::Working => {
                Some((Action::Interrupt, "SIMULATE INTERRUPT"))
            }
            _ => None,
        };
        let secondary = match (task.state(), assignee) {
            (TaskState::Interrupted, Some(a))
                if available && a.status() == AgentStatus::Recovering =>
            {
                Some((Action::Handoff, "HANDOFF TO IDLE SIM"))
            }
            (TaskState::Running, Some(a)) if a.status() == AgentStatus::Working => {
                Some((Action::Complete, "MARK SIM COMPLETE"))
            }
            _ => None,
        };
        [primary, secondary]
    }
    fn recovery_package(
        project: &Project,
        task_id: &str,
    ) -> rescue_core::Result<rescue_core::recovery::RecoveryPackage> {
        rescue_core::recovery::RecoveryPackage::create(
            project,
            task_id,
            rescue_core::recovery::RecoveryContext {
                summary: "Local simulated task interrupted; no external execution or files.".into(),
                next_action: "Review current task state and explicitly resume the simulation."
                    .into(),
                remaining_work: vec!["Finish simulated task lifecycle.".into()],
                attempted_solutions: vec![],
                evidence: vec![],
                artifacts: vec![],
            },
        )
    }
    fn mutate(&mut self, action: Action) {
        let (Some(store), Some(existing)) = (&self.store, &self.project) else {
            return;
        };
        if action == Action::Handoff {
            let result = (|| {
                if !self
                    .details_actions()
                    .iter()
                    .flatten()
                    .any(|(a, _)| *a == action)
                {
                    return Err(rescue_core::RescueError::Invalid("operation unavailable"));
                }
                let id = self
                    .selected_task
                    .as_deref()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                let owner = existing
                    .agents()
                    .assignee(id)
                    .ok_or(rescue_core::RescueError::Invalid("no owner"))?;
                let to = Self::idle_agent(existing)
                    .ok_or(rescue_core::RescueError::Invalid("no idle simulation"))?;
                let package = Self::recovery_package(existing, id)?;
                store.handoff_simulated(
                    existing.id(),
                    id,
                    owner,
                    to,
                    existing.revision(),
                    package.context().clone(),
                )
            })();
            match result {
                Ok((p, receipt)) => {
                    self.project = Some(p);
                    self.last_handoff = Some(receipt);
                    self.status = "HANDOFF PACKAGE SAVED";
                }
                Err(_) => {
                    self.refresh();
                    self.status = "OPERATION FAILED - NO OVERWRITE";
                }
            }
            return;
        }
        let mut candidate = existing.clone();
        let selected = self.selected_task.as_deref();
        let result: rescue_core::Result<()> = (|| {
            match action {
                Action::AddTask => {
                    let id = (1..=4096)
                        .map(|n| format!("task-{n}"))
                        .find(|id| !candidate.tasks().iter().any(|t| t.id() == id))
                        .ok_or(rescue_core::RescueError::Invalid("task limit"))?;
                    candidate.add_task(&id, &format!("Local {id}"))?;
                }
                Action::AddAgent => {
                    let id = (1..=256)
                        .map(|n| format!("sim-{n}"))
                        .find(|id| candidate.agents().agent(id).is_none())
                        .ok_or(rescue_core::RescueError::Invalid("agent limit"))?;
                    candidate.register_agent(
                        &id,
                        &format!("Simulated agent {}", id.trim_start_matches("sim-")),
                        AgentRole::Developer,
                        AgentKind::Simulated,
                    )?;
                }
                Action::Checkpoint => {}
                Action::ReportProgress => {
                    let id =
                        selected.ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                    let task = candidate
                        .tasks()
                        .iter()
                        .find(|t| t.id() == id)
                        .ok_or(rescue_core::RescueError::Invalid("unknown task"))?;
                    let percent = task
                        .reported_progress()
                        .map_or(10, |p| p.saturating_add(10).min(100));
                    candidate.record_task_progress(id, percent)?;
                }
                Action::Assign | Action::Start | Action::Interrupt | Action::Complete => {
                    if !self
                        .details_actions()
                        .iter()
                        .flatten()
                        .any(|(a, _)| *a == action)
                    {
                        return Err(rescue_core::RescueError::Invalid("operation unavailable"));
                    }
                    let id =
                        selected.ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                    let owner = candidate.agents().assignee(id).map(str::to_owned);
                    match action {
                        Action::Assign => {
                            let idle = Self::idle_agent(&candidate)
                                .ok_or(rescue_core::RescueError::Invalid("no idle simulation"))?
                                .to_owned();
                            if candidate
                                .agents()
                                .agent(&idle)
                                .is_some_and(|a| a.status() == AgentStatus::Completed)
                            {
                                candidate.record_simulated_status(&idle, AgentStatus::Idle)?;
                            }
                            candidate.assign(id, &idle)?;
                        }
                        Action::Start => {
                            let owner =
                                owner.ok_or(rescue_core::RescueError::Invalid("no owner"))?;
                            rescue_core::simulation::start(&mut candidate, id, &owner)?;
                        }
                        Action::Interrupt => {
                            let owner =
                                owner.ok_or(rescue_core::RescueError::Invalid("no owner"))?;
                            rescue_core::simulation::interrupt(&mut candidate, id, &owner)?;
                        }
                        Action::Complete => {
                            let owner =
                                owner.ok_or(rescue_core::RescueError::Invalid("no owner"))?;
                            rescue_core::simulation::complete(&mut candidate, id, &owner)?;
                        }
                        _ => unreachable!(),
                    }
                }
                _ => return Err(rescue_core::RescueError::Invalid("unsupported action")),
            }
            Ok(())
        })();
        match result.and_then(|_| store.save(&candidate, Some(existing.revision()))) {
            Ok(p) => {
                self.project = Some(p);
                self.status = "LOCAL CHECKPOINT SAVED";
            }
            Err(_) => {
                self.refresh();
                self.status = "OPERATION FAILED - NO OVERWRITE";
            }
        }
    }
    fn task_count(&self) -> usize {
        self.project.as_ref().map_or(0, |p| p.tasks().len())
    }
    fn completed(&self) -> usize {
        self.project.as_ref().map_or(0, |p| {
            p.tasks()
                .iter()
                .filter(|t| t.state() == TaskState::Completed)
                .count()
        })
    }
    pub(crate) fn hit(&self, layout: Layout, x: usize, y: usize) -> Option<Action> {
        for (route, rect) in layout.nav() {
            if rect.contains(x, y) {
                return Some(Action::Navigate(route));
            }
        }
        match self.route {
            Route::Dashboard
                if self.store.is_some()
                    && self.project.is_none()
                    && self.status == "NO LOCAL PROJECT" =>
            {
                layout
                    .create()
                    .contains(x, y)
                    .then_some(Action::CreateProject)
            }
            Route::Tasks | Route::Agents if self.project.is_some() => {
                let page = self.page.min(self.pages(layout) - 1);
                if layout.add().contains(x, y) {
                    Some(if self.route == Route::Tasks {
                        Action::AddTask
                    } else {
                        Action::AddAgent
                    })
                } else if page > 0 && layout.previous().contains(x, y) {
                    Some(Action::PreviousPage)
                } else if page + 1 < self.pages(layout) && layout.next().contains(x, y) {
                    Some(Action::NextPage)
                } else if self.route == Route::Tasks {
                    let start = page * layout.rows;
                    self.project
                        .as_ref()?
                        .tasks()
                        .iter()
                        .enumerate()
                        .skip(start)
                        .take(layout.rows)
                        .find_map(|(idx, _)| {
                            layout
                                .task_row(idx - start)
                                .contains(x, y)
                                .then_some(Action::SelectTask(idx))
                        })
                } else {
                    None
                }
            }
            Route::EditTitle => {
                if layout.editor_cancel().contains(x, y) {
                    return Some(Action::TitleCancel);
                }
                if layout.editor_save().contains(x, y) {
                    return Some(Action::TitleSave);
                }
                if layout.editor_delete().contains(x, y) {
                    return Some(Action::TitleDelete);
                }
                EDITOR_KEYS.chars().enumerate().find_map(|(i, ch)| {
                    layout
                        .editor_key(i)
                        .contains(x, y)
                        .then_some(Action::TitleChar(ch))
                })
            }
            Route::Detail => {
                if self.current_task().is_some_and(|t| {
                    t.state() == TaskState::Running && t.reported_progress() != Some(100)
                }) && layout.progress().contains(x, y)
                {
                    return Some(Action::ReportProgress);
                }
                if self
                    .current_task()
                    .is_some_and(|t| t.state() == TaskState::Pending)
                    && layout.edit_title().contains(x, y)
                {
                    return Some(Action::EditTitle);
                }
                if self.current_task().is_some() && layout.checkpoint().contains(x, y) {
                    return Some(Action::Checkpoint);
                }
                self.details_actions()
                    .into_iter()
                    .enumerate()
                    .find_map(|(i, action)| {
                        action
                            .filter(|_| layout.detail_button(i).contains(x, y))
                            .map(|(action, _)| action)
                    })
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    pub(crate) w: usize,
    pub(crate) h: usize,
    rows: usize,
}
const EDITOR_KEYS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 -_";
impl Layout {
    pub(crate) fn for_view(w: usize, h: usize) -> Self {
        if w > h {
            Self {
                w: 640,
                h: 360,
                rows: 1,
            }
        } else {
            Self {
                w: 360,
                h: 640,
                rows: 6,
            }
        }
    }
    fn nav(self) -> [(Route, Rect); 4] {
        let width = (self.w - 32 - 24) / 4;
        [Route::Dashboard, Route::Tasks, Route::Agents, Route::About].map_with_index(|i, route| {
            (
                route,
                Rect {
                    x: 16 + i * (width + 8),
                    y: self.h - 62,
                    w: width,
                    h: 46,
                },
            )
        })
    }
    fn add(self) -> Rect {
        Rect {
            x: 24,
            y: 102,
            w: self.w - 48,
            h: 42,
        }
    }
    fn task_row(self, i: usize) -> Rect {
        Rect {
            x: 24,
            y: 154 + i * 48,
            w: self.w - 48,
            h: 44,
        }
    }
    fn detail_button(self, i: usize) -> Rect {
        let width = (self.w - 56) / 2;
        Rect {
            x: 24 + i * (width + 8),
            y: 198,
            w: width,
            h: 46,
        }
    }
    fn progress(self) -> Rect {
        Rect {
            x: self.w - 120,
            y: 72,
            w: 96,
            h: 28,
        }
    }
    fn edit_title(self) -> Rect {
        Rect {
            x: self.w - 120,
            y: 72,
            w: 96,
            h: 28,
        }
    }
    fn editor_key(self, i: usize) -> Rect {
        let wide = self.w > self.h;
        let columns = 10;
        let width = (self.w - 48) / columns;
        let height = if wide { 29 } else { 48 };
        Rect {
            x: 24 + (i % columns) * width,
            y: (if wide { 145 } else { 180 }) + (i / columns) * height,
            w: width - 2,
            h: height - 3,
        }
    }
    fn editor_control(self, i: usize) -> Rect {
        let width = (self.w - 56) / 3;
        Rect {
            x: 24 + i * (width + 4),
            y: if self.w > self.h { 265 } else { 392 },
            w: width,
            h: if self.w > self.h { 28 } else { 48 },
        }
    }
    fn editor_delete(self) -> Rect {
        self.editor_control(0)
    }
    fn editor_cancel(self) -> Rect {
        self.editor_control(1)
    }
    fn editor_save(self) -> Rect {
        self.editor_control(2)
    }
    fn checkpoint(self) -> Rect {
        Rect {
            x: 24,
            y: self.h - 112,
            w: self.w - 48,
            h: 40,
        }
    }
    fn create(self) -> Rect {
        Rect {
            x: 24,
            y: self.h - 122,
            w: self.w - 48,
            h: 48,
        }
    }
    fn previous(self) -> Rect {
        Rect {
            x: 24,
            y: self.h - 118,
            w: 100,
            h: 44,
        }
    }
    fn next(self) -> Rect {
        Rect {
            x: self.w - 124,
            y: self.h - 118,
            w: 100,
            h: 44,
        }
    }
}
trait MapIndexed<T, const N: usize> {
    fn map_with_index<R>(self, f: impl FnMut(usize, T) -> R) -> [R; N];
}
impl<T, const N: usize> MapIndexed<T, N> for [T; N] {
    fn map_with_index<R>(self, mut f: impl FnMut(usize, T) -> R) -> [R; N] {
        let mut iter = self.into_iter().enumerate();
        std::array::from_fn(|_| {
            let (i, t) = iter.next().expect("array length known");
            f(i, t)
        })
    }
}

/// Physical content frame, letterboxed to the matching logical layout.
/// The same conversion is used when drawing and interpreting touch.
#[derive(Clone, Copy)]
pub(crate) struct Viewport {
    pub(crate) layout: Layout,
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) w: usize,
    pub(crate) h: usize,
}
impl Viewport {
    pub(crate) fn new(x: usize, y: usize, w: usize, h: usize) -> Option<Self> {
        if w == 0 || h == 0 {
            return None;
        }
        let layout = Layout::for_view(w, h);
        let scale = (w as f64 / layout.w as f64).min(h as f64 / layout.h as f64);
        let vw = (layout.w as f64 * scale).floor() as usize;
        let vh = (layout.h as f64 * scale).floor() as usize;
        if vw == 0 || vh == 0 {
            return None;
        }
        Some(Self {
            layout,
            x: x + (w - vw) / 2,
            y: y + (h - vh) / 2,
            w: vw,
            h: vh,
        })
    }
    pub(crate) fn logical(self, x: f32, y: f32) -> Option<(usize, usize)> {
        if !x.is_finite() || !y.is_finite() || x < self.x as f32 || y < self.y as f32 {
            return None;
        }
        let xx = (x - self.x as f32) as usize;
        let yy = (y - self.y as f32) as usize;
        if xx >= self.w || yy >= self.h {
            return None;
        }
        Some((xx * self.layout.w / self.w, yy * self.layout.h / self.h))
    }
}

pub(crate) struct Canvas {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) pixels: Vec<Color>,
}
impl Canvas {
    fn new(layout: Layout) -> Self {
        Self {
            w: layout.w,
            h: layout.h,
            pixels: vec![BG; layout.w * layout.h],
        }
    }
    fn rect(&mut self, rect: Rect, color: Color) {
        let x1 = rect.x.saturating_add(rect.w).min(self.w);
        let y1 = rect.y.saturating_add(rect.h).min(self.h);
        if rect.x >= x1 || rect.y >= y1 {
            return;
        }
        for y in rect.y..y1 {
            self.pixels[y * self.w + rect.x..y * self.w + x1].fill(color);
        }
    }
    fn box_(&mut self, rect: Rect, color: Color) {
        self.rect(rect, BORDER);
        if rect.w > 2 && rect.h > 2 {
            self.rect(
                Rect {
                    x: rect.x + 1,
                    y: rect.y + 1,
                    w: rect.w - 2,
                    h: rect.h - 2,
                },
                color,
            );
        }
    }
    fn text(&mut self, x: usize, y: usize, value: &str, size: usize, color: Color, limit: usize) {
        for (index, ch) in value.chars().take(limit).enumerate() {
            let x = x + index * 6 * size;
            for (row, bits) in glyph(ch).into_iter().enumerate() {
                for col in 0..5 {
                    if bits & (1 << (4 - col)) != 0 {
                        self.rect(
                            Rect {
                                x: x + col * size,
                                y: y + row * size,
                                w: size,
                                h: size,
                            },
                            color,
                        );
                    }
                }
            }
        }
    }
    fn button(&mut self, r: Rect, label: &str, selected: bool) {
        self.box_(r, if selected { ACCENT } else { PANEL });
        let glyph_size = if r.w >= label.len() * 12 + 12 { 2 } else { 1 };
        let textw = label.len() * 6 * glyph_size;
        self.text(
            r.x + r.w.saturating_sub(textw) / 2,
            r.y + r.h.saturating_sub(7 * glyph_size) / 2,
            label,
            glyph_size,
            if selected { BG } else { INK },
            r.w / (6 * glyph_size),
        );
    }
}
pub(crate) fn render(ui: &Ui, layout: Layout) -> Canvas {
    let mut c = Canvas::new(layout);
    let wide = layout.w > layout.h;
    let title_y = 20;
    c.rect(
        Rect {
            x: 16,
            y: title_y,
            w: 4,
            h: 32,
        },
        ACCENT,
    );
    c.text(28, title_y + 1, "AGENT RESCUE", 3, INK, 20);
    c.text(28, title_y + 26, "LOCAL CONTROL CENTER", 1, SECONDARY, 40);
    c.rect(
        Rect {
            x: 16,
            y: 66,
            w: layout.w - 32,
            h: 1,
        },
        BORDER,
    );
    let title = match ui.route {
        Route::Dashboard => "DASHBOARD",
        Route::Tasks => "TASKS",
        Route::About => "ABOUT",
        Route::Agents => "AGENTS",
        Route::Detail => "TASK DETAILS",
        Route::EditTitle => "EDIT TASK TITLE",
    };
    c.text(24, 82, title, 2, ACCENT, 32);
    match ui.route {
        Route::Dashboard => {
            let boxy = 106;
            let boxw = (layout.w - 56) / 2;
            c.box_(
                Rect {
                    x: 24,
                    y: boxy,
                    w: boxw,
                    h: 70,
                },
                PANEL,
            );
            c.text(34, boxy + 12, "TASKS", 1, SECONDARY, 20);
            c.text(34, boxy + 31, &ui.task_count().to_string(), 3, INK, 12);
            c.box_(
                Rect {
                    x: 32 + boxw,
                    y: boxy,
                    w: boxw,
                    h: 70,
                },
                PANEL,
            );
            c.text(42 + boxw, boxy + 12, "COMPLETED", 1, SECONDARY, 20);
            c.text(
                42 + boxw,
                boxy + 31,
                &ui.completed().to_string(),
                3,
                INK,
                12,
            );
            c.text(
                24,
                188,
                ui.status,
                1,
                if ui.project.is_some() { ACCENT } else { WARN },
                48,
            );
            if let Some(p) = &ui.project {
                c.text(24, 204, p.title(), 2, INK, (layout.w - 48) / 12);
                c.text(
                    24,
                    224,
                    &format!("CHECKPOINT REVISION {}", p.revision()),
                    1,
                    SECONDARY,
                    (layout.w - 48) / 6,
                );
            } else if ui.store.is_some() && ui.status == "NO LOCAL PROJECT" {
                c.button(layout.create(), "CREATE LOCAL PROJECT", true);
            }
            if !wide || ui.project.is_some() {
                c.text(
                    24,
                    250,
                    &format!(
                        "REGISTERED AGENTS {}",
                        ui.project.as_ref().map_or(0, |p| p.agents().agents().len())
                    ),
                    1,
                    SECONDARY,
                    50,
                );
                c.text(24, 266, "PROVIDERS NOT CONNECTED", 2, INK, 26);
                if !wide {
                    c.text(24, 292, "LOCAL STATE ONLY", 1, SECONDARY, 42);
                    c.text(24, 310, "NO BACKGROUND AGENTS RUNNING", 1, SECONDARY, 46);
                }
            }
        }
        Route::Tasks | Route::Agents => {
            let page = ui.page.min(ui.pages(layout) - 1);
            if let Some(p) = &ui.project {
                let agents = ui.route == Route::Agents;
                c.button(
                    layout.add(),
                    if agents {
                        "REGISTER SIM AGENT"
                    } else {
                        "ADD LOCAL TASK"
                    },
                    true,
                );
                let start = page * layout.rows;
                if agents {
                    for (i, a) in p
                        .agents()
                        .agents()
                        .iter()
                        .skip(start)
                        .take(layout.rows)
                        .enumerate()
                    {
                        let row = layout.task_row(i);
                        c.box_(row, PANEL);
                        c.text(32, row.y + 5, a.name(), 1, INK, (layout.w - 64) / 6);
                        let label = format!(
                            "{:?} / {}",
                            a.status(),
                            if matches!(a.kind(), AgentKind::Simulated) {
                                "SIMULATED"
                            } else {
                                "PROVIDER RECORD"
                            }
                        );
                        c.text(32, row.y + 23, &label, 1, SECONDARY, (layout.w - 64) / 6);
                    }
                } else {
                    for (i, t) in p.tasks().iter().skip(start).take(layout.rows).enumerate() {
                        let row = layout.task_row(i);
                        c.box_(row, PANEL);
                        c.text(32, row.y + 5, t.title(), 1, INK, (layout.w - 64) / 6);
                        let label = format!(
                            "{:?} / {}",
                            t.state(),
                            p.agents().assignee(t.id()).unwrap_or("UNASSIGNED")
                        );
                        c.text(32, row.y + 23, &label, 1, SECONDARY, (layout.w - 64) / 6);
                        c.text(layout.w - 62, row.y + 5, "OPEN", 1, ACCENT, 4);
                    }
                }
                c.text(
                    layout.w / 2 - 24,
                    layout.h - 100,
                    &format!("{}/{}", page + 1, ui.pages(layout)),
                    1,
                    SECONDARY,
                    8,
                );
                if page > 0 {
                    c.button(layout.previous(), "PREVIOUS", false);
                }
                if page + 1 < ui.pages(layout) {
                    c.button(layout.next(), "NEXT", false);
                }
                c.text(
                    24,
                    layout.h - 146,
                    ui.status,
                    1,
                    SECONDARY,
                    (layout.w - 48) / 6,
                );
            } else {
                c.text(24, 114, "NO LOCAL PROJECT", 2, INK, 26);
                c.text(24, 142, "CREATE ONE ON THE DASHBOARD.", 1, SECONDARY, 46);
            }
        }
        Route::EditTitle => {
            if let Some((_, draft)) = &ui.title_draft {
                let limit = (layout.w - 48) / 12;
                let tail: String = draft
                    .chars()
                    .rev()
                    .take(limit)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                c.text(24, 106, &tail, 2, INK, limit);
                c.text(
                    24,
                    128,
                    &format!("{} BYTES / 512", draft.len()),
                    1,
                    SECONDARY,
                    50,
                );
                for (i, ch) in EDITOR_KEYS.chars().enumerate() {
                    let label = if ch == ' ' {
                        "SP".to_owned()
                    } else {
                        ch.to_string()
                    };
                    c.button(layout.editor_key(i), &label, false);
                }
                c.button(layout.editor_delete(), "DELETE", false);
                c.button(layout.editor_cancel(), "CANCEL", false);
                c.button(layout.editor_save(), "SAVE", true);
                if wide {
                    c.text(220, 128, ui.status, 1, WARN, (layout.w - 244) / 6);
                } else {
                    c.text(24, 460, ui.status, 1, WARN, 50);
                }
            }
        }
        Route::Detail => {
            if let (Some(p), Some(t)) = (&ui.project, ui.current_task()) {
                c.text(24, 110, t.title(), 2, INK, (layout.w - 48) / 12);
                c.text(24, 136, &format!("STATE: {:?}", t.state()), 1, ACCENT, 50);
                c.text(
                    24,
                    153,
                    &format!(
                        "OWNER: {}",
                        p.agents().assignee(t.id()).unwrap_or("UNASSIGNED")
                    ),
                    1,
                    SECONDARY,
                    (layout.w - 48) / 6,
                );
                c.text(
                    24,
                    170,
                    "LOCAL SIMULATION ONLY - NO AI CALL",
                    1,
                    WARN,
                    (layout.w - 48) / 6,
                );
                for (i, control) in ui.details_actions().iter().enumerate() {
                    if let Some((_, label)) = control {
                        c.button(layout.detail_button(i), label, true);
                    }
                }
                c.button(layout.checkpoint(), "SAVE CHECKPOINT", false);
                if t.state() == TaskState::Pending {
                    c.button(layout.edit_title(), "EDIT TITLE", false);
                }
                if t.state() == TaskState::Running && t.reported_progress() != Some(100) {
                    c.button(layout.progress(), "REPORT +10%", false);
                }
                if wide {
                    c.text(24, 184, ui.status, 1, SECONDARY, (layout.w - 48) / 6);
                    if let Some(percent) = t.reported_progress() {
                        c.text(
                            layout.w - 240,
                            136,
                            &format!("REPORTED {percent}% / LOCAL"),
                            1,
                            SECONDARY,
                            36,
                        );
                    }
                    if let Some(receipt) = &ui.last_handoff {
                        c.text(
                            layout.w - 240,
                            153,
                            &format!("LAST HANDOFF REV {}", receipt.result_revision),
                            1,
                            SECONDARY,
                            36,
                        );
                    }
                }
                if !wide {
                    if let Some(percent) = t.reported_progress() {
                        c.text(
                            24,
                            249,
                            &format!("REPORTED {percent}% / LOCAL ESTIMATE"),
                            1,
                            ACCENT,
                            50,
                        );
                    }
                    c.text(24, 265, ui.status, 1, SECONDARY, (layout.w - 48) / 6);
                    c.text(
                        24,
                        285,
                        &format!("CHECKPOINT REVISION {}", p.revision()),
                        1,
                        SECONDARY,
                        48,
                    );
                    c.text(
                        24,
                        305,
                        &format!("TASK HISTORY EVENTS {}", p.workflow().events().len()),
                        1,
                        SECONDARY,
                        48,
                    );
                    c.text(
                        24,
                        325,
                        "REGISTER SIM AGENTS ON AGENTS TAB",
                        1,
                        SECONDARY,
                        50,
                    );
                    if let Some(receipt) = &ui.last_handoff {
                        c.text(24, 352, "LAST SAVED HANDOFF", 2, ACCENT, 26);
                        c.text(
                            24,
                            378,
                            &format!(
                                "FROM: {}",
                                receipt.package.assignee().unwrap_or("UNASSIGNED")
                            ),
                            1,
                            SECONDARY,
                            50,
                        );
                        c.text(
                            24,
                            395,
                            &format!("TO: {}", receipt.to_agent),
                            1,
                            SECONDARY,
                            50,
                        );
                        c.text(
                            24,
                            412,
                            &format!("SOURCE REVISION {}", receipt.package.project_revision()),
                            1,
                            SECONDARY,
                            50,
                        );
                        c.text(
                            24,
                            429,
                            "RECOVERY RECEIPT VERIFIED LOCALLY",
                            1,
                            SECONDARY,
                            50,
                        );
                    } else if let Some(package) = (t.state() == TaskState::Interrupted)
                        .then(|| Ui::recovery_package(p, t.id()).ok())
                        .flatten()
                    {
                        c.text(24, 352, "RECOVERY CONTEXT AVAILABLE", 2, ACCENT, 26);
                        c.text(
                            24,
                            380,
                            &format!("SOURCE REVISION {}", package.project_revision()),
                            1,
                            SECONDARY,
                            50,
                        );
                        c.text(
                            24,
                            398,
                            "NEXT: REVIEW AND RESUME SIMULATION",
                            1,
                            SECONDARY,
                            50,
                        );
                        c.text(
                            24,
                            416,
                            "PACKAGE VALIDATED BEFORE HANDOFF",
                            1,
                            SECONDARY,
                            50,
                        );
                    }
                }
            } else {
                c.text(24, 114, "TASK UNAVAILABLE", 2, WARN, 26);
            }
        }
        Route::About => {
            c.text(24, 114, "PHASE 1 FOUNDATION", 2, INK, 30);
            for (i, line) in [
                "RUST NATIVE STARTUP SURFACE",
                "APP PRIVATE PROJECT STORAGE",
                "NO PROVIDER INTEGRATIONS YET",
                "NO AGENT EXECUTION OR MCP YET",
                "OFFLINE UI - NO NETWORK REQUIRED",
            ]
            .iter()
            .enumerate()
            {
                c.text(24, 146 + i * 18, line, 1, SECONDARY, (layout.w - 48) / 6);
            }
            c.text(24, 246, "REAL DEVICE QA PENDING", 1, WARN, 46);
        }
    }
    for (r, rect) in layout.nav() {
        let label = match r {
            Route::Dashboard => "HOME",
            Route::Tasks => "TASKS",
            Route::About => "ABOUT",
            Route::Agents => "AGENTS",
            Route::Detail | Route::EditTitle => "TASKS",
        };
        c.button(
            rect,
            label,
            ui.route == r
                || (matches!(ui.route, Route::Detail | Route::EditTitle) && r == Route::Tasks),
        );
    }
    c
}

// Original, compact 5x7 ASCII bitmap alphabet, used solely for the
// bootstrap. A font-backed accessible UI is a later requirement.
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [15, 16, 16, 16, 16, 16, 15],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [15, 16, 16, 19, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [31, 4, 4, 4, 4, 4, 31],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 6, 8, 16, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '%' => [25, 25, 2, 4, 8, 19, 19],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        ':' => [0, 4, 4, 0, 4, 4, 0],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        ' ' => [0; 7],
        _ => [14, 17, 1, 6, 4, 0, 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_touch_and_draw_layout() {
        let ui = Ui::new(None);
        for (w, h) in [(360, 640), (1280, 720), (720, 1280)] {
            let v = Viewport::new(12, 24, w, h).unwrap();
            for (r, rect) in v.layout.nav() {
                let x = v.x + (rect.x + rect.w / 2) * v.w / v.layout.w;
                let y = v.y + (rect.y + rect.h / 2) * v.h / v.layout.h;
                let (cx, cy) = v.logical(x as f32, y as f32).unwrap();
                assert_eq!(ui.hit(v.layout, cx, cy), Some(Action::Navigate(r)));
            }
            assert_eq!(v.logical(f32::NAN, 0.0), None);
            assert_eq!(v.logical(0.0, 0.0), None);
        }
    }
    #[test]
    fn initial_dashboard_shows_no_fake_data_or_create_when_storage_unavailable() {
        let layout = Layout::for_view(360, 640);
        let ui = Ui::new(None);
        assert_eq!(ui.task_count(), 0);
        assert_eq!(ui.completed(), 0);
        assert_eq!(ui.hit(layout, 40, layout.create().y + 2), None);
        let frame = render(&ui, layout);
        assert_eq!(frame.pixels.len(), 360 * 640);
        assert!(frame.pixels.contains(&ACCENT));
        assert!(frame.pixels.contains(&INK));
    }
    #[test]
    fn touch_simulation_workflow_recovers_and_hands_off() {
        let dir = tempfile::tempdir().unwrap();
        let l = Layout::for_view(360, 640);
        let mut ui = Ui::new(Some(dir.path()));
        fn tap(ui: &mut Ui, l: Layout, r: Rect, expected: Action) {
            let action = ui.hit(l, r.x + r.w / 2, r.y + r.h / 2);
            assert_eq!(action, Some(expected));
            ui.activate(action.unwrap(), l);
        }
        tap(&mut ui, l, l.create(), Action::CreateProject);
        let agent_nav = l.nav()[2].1;
        tap(&mut ui, l, agent_nav, Action::Navigate(Route::Agents));
        for _ in 0..2 {
            tap(&mut ui, l, l.add(), Action::AddAgent);
        }
        let tasks_nav = l.nav()[1].1;
        tap(&mut ui, l, tasks_nav, Action::Navigate(Route::Tasks));
        tap(&mut ui, l, l.add(), Action::AddTask);
        tap(&mut ui, l, l.task_row(0), Action::SelectTask(0));
        tap(&mut ui, l, l.detail_button(0), Action::Assign);
        tap(&mut ui, l, l.detail_button(0), Action::Start);
        tap(&mut ui, l, l.progress(), Action::ReportProgress);
        assert_eq!(ui.current_task().unwrap().reported_progress(), Some(10));
        let revision = ui.project.as_ref().unwrap().revision();
        tap(&mut ui, l, l.checkpoint(), Action::Checkpoint);
        assert_eq!(ui.project.as_ref().unwrap().revision(), revision + 1);
        tap(&mut ui, l, l.detail_button(0), Action::Interrupt);
        assert_eq!(ui.current_task().unwrap().state(), TaskState::Interrupted);
        let package = Ui::recovery_package(ui.project.as_ref().unwrap(), "task-1").unwrap();
        assert_eq!(package.assignee(), Some("sim-1"));
        let source_revision = package.project_revision();
        tap(&mut ui, l, l.detail_button(1), Action::Handoff);
        let receipt = Store::new(dir.path())
            .handoff_receipt("local", "task-1", source_revision)
            .unwrap();
        assert_eq!(receipt.to_agent, "sim-2");
        assert_eq!(receipt.package, package);
        assert_eq!(
            ui.project.as_ref().unwrap().agents().assignee("task-1"),
            Some("sim-2")
        );
        // Reopen and restore the task context from persistent storage.
        let mut ui = Ui::new(Some(dir.path()));
        tap(&mut ui, l, tasks_nav, Action::Navigate(Route::Tasks));
        tap(&mut ui, l, l.task_row(0), Action::SelectTask(0));
        assert_eq!(ui.current_task().unwrap().state(), TaskState::Interrupted);
        assert_eq!(ui.last_handoff.as_ref(), Some(&receipt));
        assert_eq!(ui.current_task().unwrap().reported_progress(), Some(10));
        tap(&mut ui, l, l.detail_button(0), Action::Start);
        tap(&mut ui, l, l.detail_button(1), Action::Complete);
        assert_eq!(ui.completed(), 1);
        let reopened = Ui::new(Some(dir.path()));
        assert_eq!(reopened.completed(), 1);
        assert_eq!(
            reopened
                .project
                .as_ref()
                .unwrap()
                .agents()
                .assignee("task-1"),
            None
        );
        assert!(reopened.project.as_ref().unwrap().workflow().events().len() >= 5);
    }
    #[test]
    fn touch_title_editor_persists_and_cancels_in_both_layouts() {
        for (w, h) in [(360, 640), (640, 360)] {
            let dir = tempfile::tempdir().unwrap();
            let mut ui = Ui::new(Some(dir.path()));
            let l = Layout::for_view(w, h);
            let tap = |ui: &mut Ui, r: Rect, action: Action| {
                assert_eq!(ui.hit(l, r.x + r.w / 2, r.y + r.h / 2), Some(action));
                ui.activate(action, l);
            };
            ui.activate(Action::CreateProject, l);
            ui.activate(Action::Navigate(Route::Tasks), l);
            ui.activate(Action::AddTask, l);
            ui.activate(Action::SelectTask(0), l);
            tap(&mut ui, l.edit_title(), Action::EditTitle);
            assert_eq!(ui.route, Route::EditTitle);
            tap(&mut ui, l.editor_key(0), Action::TitleChar('A'));
            tap(&mut ui, l.editor_delete(), Action::TitleDelete);
            tap(&mut ui, l.editor_key(1), Action::TitleChar('B'));
            tap(&mut ui, l.editor_cancel(), Action::TitleCancel);
            assert_eq!(ui.current_task().unwrap().title(), "Local task-1");
            tap(&mut ui, l.edit_title(), Action::EditTitle);
            tap(&mut ui, l.editor_key(0), Action::TitleChar('A'));
            tap(&mut ui, l.editor_save(), Action::TitleSave);
            assert_eq!(ui.current_task().unwrap().title(), "Local task-1A");
            assert_eq!(
                Store::new(dir.path()).load("local").unwrap().tasks()[0].title(),
                "Local task-1A"
            );
            let _ = render(&ui, l);
        }
    }
    #[test]
    fn title_editor_never_overwrites_concurrent_revision() {
        let dir = tempfile::tempdir().unwrap();
        let l = Layout::for_view(360, 640);
        let mut ui = Ui::new(Some(dir.path()));
        ui.activate(Action::CreateProject, l);
        ui.activate(Action::AddTask, l);
        ui.activate(Action::SelectTask(0), l);
        ui.activate(Action::EditTitle, l);
        ui.activate(Action::TitleChar('A'), l);
        let db = Store::new(dir.path());
        let mut latest = db.load("local").unwrap();
        latest.rename_task("task-1", "External update").unwrap();
        db.save(&latest, Some(latest.revision())).unwrap();
        ui.activate(Action::TitleSave, l);
        assert_eq!(ui.route, Route::Detail);
        assert_eq!(ui.current_task().unwrap().title(), "External update");
        assert_eq!(ui.status, "TITLE EDIT STALE - REOPEN");
    }
    #[test]
    fn stale_screen_cannot_overwrite_new_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let l = Layout::for_view(360, 640);
        let mut first = Ui::new(Some(dir.path()));
        first.activate(Action::CreateProject, l);
        let mut stale = Ui::new(Some(dir.path()));
        first.activate(Action::AddTask, l);
        stale.activate(Action::AddAgent, l);
        assert_eq!(stale.status, "OPERATION FAILED - NO OVERWRITE");
        assert_eq!(stale.task_count(), 1);
        assert_eq!(stale.project.as_ref().unwrap().agents().agents().len(), 0);
    }
    #[test]
    fn create_local_project_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::for_view(360, 640);
        let mut first = Ui::new(Some(dir.path()));
        let rect = layout.create();
        let action = first.hit(layout, rect.x + 2, rect.y + 2).unwrap();
        assert_eq!(action, Action::CreateProject);
        first.activate(action, layout);
        assert_eq!(first.project.as_ref().unwrap().revision(), 1);
        let second = Ui::new(Some(dir.path()));
        assert_eq!(second.project.as_ref().unwrap().revision(), 1);
        assert_eq!(second.status, "LOCAL CHECKPOINT LOADED");
        assert_eq!(second.hit(layout, rect.x + 2, rect.y + 2), None);
    }
    #[test]
    fn route_state_serializes() {
        for r in [Route::Dashboard, Route::Tasks, Route::About, Route::Agents] {
            assert_eq!(Route::from_byte(r.to_byte()), r);
        }
        assert_eq!(Route::from_byte(255), Route::Dashboard);
    }
    #[test]
    fn portrait_and_landscape_frames_are_bounded() {
        let mut ui = Ui::new(None);
        for (w, h) in [(360, 640), (640, 360)] {
            let l = Layout::for_view(w, h);
            for r in [Route::Dashboard, Route::Tasks, Route::About, Route::Agents] {
                ui.activate(Action::Navigate(r), l);
                let c = render(&ui, l);
                assert_eq!(c.pixels.len(), w * h);
                assert_ne!(c.pixels[28 * w + 17], BG);
            }
        }
    }
}
