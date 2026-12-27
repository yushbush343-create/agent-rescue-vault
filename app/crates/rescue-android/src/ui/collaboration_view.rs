//! Offline, manually recorded collaboration. All user-facing mutations run
//! against the exact reviewed project revision and use the existing private
//! SQLite compare-and-swap. No provider dispatch or external conversation sync.
use super::*;
use rescue_core::{
    RescueError, Result,
    collaboration::{ChatSpeaker, MessageKind},
};

const HISTORY_PAGE: usize = 6;
const TEAM_MEMBERS: [(&str, &str, AgentRole); 5] = [
    ("team-leader", "Leader", AgentRole::Orchestrator),
    ("team-researcher", "Researcher", AgentRole::Researcher),
    ("team-developer", "Developer", AgentRole::Developer),
    ("team-tester", "Tester", AgentRole::Tester),
    ("team-reviewer", "Reviewer", AgentRole::Reviewer),
];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Channel {
    Agent(String),
    Task(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Composer {
    Chat(ChatSpeaker),
    Task {
        author: Option<String>,
        kind: Option<MessageKind>,
    },
}

/// Only the selection and revision are retained; raw message text is never
/// stored in a draft, screen key, command, or error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LocalCollaboration {
    project_id: String,
    revision: u64,
    generation: u64,
    channel: Channel,
    page: usize,
    author_page: usize,
    composer: Option<Composer>,
}

impl LocalCollaboration {
    fn reader(&self) -> Screen {
        match self.channel {
            Channel::Agent(_) => Screen::AgentChat,
            Channel::Task(_) => Screen::TaskChannel,
        }
    }

    pub(super) fn destination(&self) -> String {
        // IDs are bounded validated identifiers. The selected role/kind and
        // page are non-secret; never include message content or agent names.
        let scope = match &self.channel {
            Channel::Agent(id) => format!("agent:{id}"),
            Channel::Task(id) => format!("task:{id}"),
        };
        let stage = match &self.composer {
            None => "reader".into(),
            Some(Composer::Chat(speaker)) => format!("chat:{speaker:?}"),
            Some(Composer::Task { author, kind }) => {
                format!("post:{}:{kind:?}", author.as_deref().unwrap_or("none"))
            }
        };
        format!(
            "{scope}:{}:{}:{}:{}:{stage}",
            self.revision, self.generation, self.page, self.author_page
        )
    }
}

#[derive(Clone, Debug)]
pub(super) enum CollaborationCommand {
    CreateTeam { project_id: String, revision: u64 },
    RunRehearsal,
    OpenAgent(String),
    OpenTask,
    HistoryPage(usize),
    ComposeChat(ChatSpeaker),
    ComposeTask,
    AuthorPage(usize),
    ChooseAuthor(String),
    ChooseKind(MessageKind),
    Save(LocalCollaboration),
    Back,
}

impl Screen {
    pub(super) fn collaboration(self) -> bool {
        matches!(
            self,
            Self::AgentChat | Self::TaskChannel | Self::ChatCompose | Self::TaskCompose
        )
    }
}

fn simulated_agent<'a>(project: &'a Project, id: &str) -> Option<&'a rescue_core::agents::Agent> {
    project.agents().agent(id).filter(|agent| {
        matches!(agent.kind(), AgentKind::Simulated)
            && agent.evidence() == rescue_core::agents::EvidenceSource::LocalSimulation
    })
}

fn stale() -> RescueError {
    RescueError::Invalid("project changed; reopen the collaboration view")
}

fn message_kind(kind: &MessageKind) -> &'static str {
    match kind {
        MessageKind::Update => "Update",
        MessageKind::Question => "Question",
        MessageKind::Finding => "Finding",
        MessageKind::Review => "Review",
        MessageKind::Handoff => "Handoff",
    }
}

fn chat_speaker(speaker: &ChatSpeaker) -> &'static str {
    match speaker {
        ChatSpeaker::Operator => "Operator entry",
        ChatSpeaker::SimulatedAgent => "Recorded simulated reply (local, not AI)",
    }
}

impl Controller {
    pub(super) fn create_team_button(project: &Project, p: &mut Presentation) {
        let present = TEAM_MEMBERS
            .iter()
            .filter(|(id, _, _)| project.agents().agent(id).is_some())
            .count();
        if present == 0 {
            p.button(
                "Create five-agent simulated team",
                Command::Collaboration(CollaborationCommand::CreateTeam {
                    project_id: project.id().to_owned(),
                    revision: project.revision(),
                }),
            );
            p.secondary("Leader, researcher, developer, tester and reviewer. Local practice only.");
        } else if present == TEAM_MEMBERS.len()
            && TEAM_MEMBERS.iter().all(|(id, name, role)| {
                simulated_agent(project, id).is_some_and(|a| a.name() == *name && a.role() == *role)
            })
        {
            p.secondary("Five local team members registered. Open an agent to view its separate chat history.");
        } else {
            p.secondary("Team identifiers already in use; no existing agent will be replaced.");
        }
    }

    pub(super) fn discard_collaboration(&mut self) -> bool {
        if !self.screen.collaboration() {
            self.collaboration_view = None;
            return false;
        }
        self.collaboration_view = None;
        self.choose_screen(Screen::Main);
        self.ui.refresh();
        true
    }

    fn next_collaboration_generation(&mut self) -> Result<u64> {
        self.collaboration_generation = self
            .collaboration_generation
            .checked_add(1)
            .ok_or(RescueError::Invalid("collaboration view limit"))?;
        Ok(self.collaboration_generation)
    }

    fn open_collaboration(&mut self, channel: Channel) -> Result<()> {
        let project = self.store()?.load(self.project()?.id())?;
        match &channel {
            Channel::Agent(id) if simulated_agent(&project, id).is_none() => {
                return Err(RescueError::Invalid("local simulator unavailable"));
            }
            Channel::Task(id) if !project.tasks().iter().any(|task| task.id() == id) => {
                return Err(RescueError::Invalid("task unavailable"));
            }
            _ => {}
        }
        let view = LocalCollaboration {
            project_id: project.id().to_owned(),
            revision: project.revision(),
            generation: self.next_collaboration_generation()?,
            channel,
            page: 0,
            author_page: 0,
            composer: None,
        };
        let screen = view.reader();
        self.ui.project = Some(project);
        self.collaboration_view = Some(view);
        self.choose_screen(screen);
        Ok(())
    }

    /// Reload before any author/type selection or save. A concurrent update
    /// invalidates the whole view rather than silently rebinding a draft.
    fn collaboration_current(&mut self) -> Result<Project> {
        let view = self.collaboration_view.as_ref().ok_or_else(stale)?;
        let project = match self.project() {
            Ok(p) if p.id() == view.project_id && p.revision() == view.revision => {
                self.store()?.load(&view.project_id)
            }
            _ => Err(stale()),
        };
        match project {
            Ok(p) if p.revision() == view.revision && self.ui.project.as_ref() == Some(&p) => Ok(p),
            _ => {
                self.discard_collaboration();
                Err(stale())
            }
        }
    }

    pub(super) fn collaboration_action(
        &mut self,
        cmd: CollaborationCommand,
        input: String,
    ) -> Result<()> {
        use CollaborationCommand::*;
        match cmd {
            CreateTeam {
                project_id,
                revision,
            } => {
                if self.screen != Screen::Main || self.ui.route != Route::Agents {
                    return Err(RescueError::Invalid("open Agents first"));
                }
                let original = self.project()?;
                if original.id() != project_id || original.revision() != revision {
                    return Err(stale());
                }
                let mut candidate = original.clone();
                candidate.create_simulated_team()?;
                self.ui.project = Some(self.store()?.save(&candidate, Some(revision))?);
                self.ui.status = "LOCAL CHECKPOINT SAVED";
            }
            RunRehearsal => {
                if self.screen != Screen::Projects {
                    return Err(RescueError::Invalid("open Projects first"));
                }
                let catalog = self.store()?.list_projects()?;
                let id = (1..=10000)
                    .map(|n| format!("rehearsal-{n}"))
                    .find(|id| {
                        !catalog.projects.iter().any(|p| &p.id == id)
                            && !catalog.unreadable.contains(id)
                    })
                    .ok_or(RescueError::Invalid("project limit"))?;
                let result = rescue_core::collaboration_demo::run(self.store()?, &id);
                match result {
                    Ok(_) => {
                        // The demo is real stored simulation state, not a UI
                        // fabrication. Load the committed project normally.
                        self.apply(Command::OpenProject(id))?;
                        self.ui.status = "SCRIPTED LOCAL REHEARSAL SAVED — NO LIVE AI";
                    }
                    Err(_) => {
                        self.refresh_catalog();
                        return Err(RescueError::Invalid(
                            "rehearsal did not finish; check Projects for partial local state",
                        ));
                    }
                }
            }
            OpenAgent(agent) if self.screen == Screen::Main && self.ui.route == Route::Agents => {
                self.open_collaboration(Channel::Agent(agent))?;
            }
            OpenTask
                if self.screen == Screen::Main
                    && matches!(self.ui.route, Route::Detail | Route::EditTitle) =>
            {
                let task = self
                    .ui
                    .current_task()
                    .ok_or(RescueError::Invalid("task unavailable"))?
                    .id()
                    .to_owned();
                self.open_collaboration(Channel::Task(task))?;
            }
            Back => {
                if !self.screen.collaboration() {
                    return Err(RescueError::Invalid("collaboration view closed"));
                }
                if matches!(self.screen, Screen::ChatCompose | Screen::TaskCompose) {
                    self.collaboration_current()?;
                    let view = self.collaboration_view.as_mut().ok_or_else(stale)?;
                    view.composer = None;
                    view.author_page = 0;
                    let screen = view.reader();
                    self.choose_screen(screen);
                } else {
                    self.discard_collaboration();
                }
            }
            HistoryPage(page) if matches!(self.screen, Screen::AgentChat | Screen::TaskChannel) => {
                let project = self.collaboration_current()?;
                let view = self.collaboration_view.as_mut().ok_or_else(stale)?;
                let count = match &view.channel {
                    Channel::Agent(id) => project.collaboration().agent_chat(id).count(),
                    Channel::Task(id) => project.collaboration().task_messages(id).count(),
                };
                view.page = page.min(count.div_ceil(HISTORY_PAGE).max(1) - 1);
            }
            ComposeChat(speaker) if self.screen == Screen::AgentChat => {
                self.collaboration_current()?;
                let generation = self.next_collaboration_generation()?;
                let view = self.collaboration_view.as_mut().ok_or_else(stale)?;
                view.generation = generation;
                view.composer = Some(Composer::Chat(speaker));
                self.choose_screen(Screen::ChatCompose);
            }
            ComposeTask if self.screen == Screen::TaskChannel => {
                let project = self.collaboration_current()?;
                if !project
                    .agents()
                    .agents()
                    .iter()
                    .any(|a| simulated_agent(&project, a.id()).is_some())
                {
                    return Err(RescueError::Invalid("register a local simulator first"));
                }
                let generation = self.next_collaboration_generation()?;
                let view = self.collaboration_view.as_mut().ok_or_else(stale)?;
                view.generation = generation;
                view.composer = Some(Composer::Task {
                    author: None,
                    kind: None,
                });
                view.author_page = 0;
                self.choose_screen(Screen::TaskCompose);
            }
            AuthorPage(page) if self.screen == Screen::TaskCompose => {
                let project = self.collaboration_current()?;
                let view = self.collaboration_view.as_mut().ok_or_else(stale)?;
                if !matches!(view.composer, Some(Composer::Task { author: None, .. })) {
                    return Err(RescueError::Invalid("author already selected"));
                }
                let count = project
                    .agents()
                    .agents()
                    .iter()
                    .filter(|a| simulated_agent(&project, a.id()).is_some())
                    .count();
                view.author_page = page.min(count.div_ceil(HISTORY_PAGE).max(1) - 1);
            }
            ChooseAuthor(agent) if self.screen == Screen::TaskCompose => {
                let project = self.collaboration_current()?;
                if simulated_agent(&project, &agent).is_none() {
                    return Err(RescueError::Invalid("choose a local simulator"));
                }
                let view = self.collaboration_view.as_mut().ok_or_else(stale)?;
                let Some(Composer::Task { author, kind }) = &mut view.composer else {
                    return Err(stale());
                };
                if author.is_some() {
                    return Err(RescueError::Invalid("author already selected"));
                }
                *author = Some(agent);
                *kind = None;
            }
            ChooseKind(selected) if self.screen == Screen::TaskCompose => {
                self.collaboration_current()?;
                let view = self.collaboration_view.as_mut().ok_or_else(stale)?;
                let Some(Composer::Task {
                    author: Some(_),
                    kind,
                }) = &mut view.composer
                else {
                    return Err(RescueError::Invalid("choose a message author first"));
                };
                if kind.is_some() {
                    return Err(RescueError::Invalid("message type already selected"));
                }
                *kind = Some(selected);
            }
            Save(expected) => {
                if !matches!(self.screen, Screen::ChatCompose | Screen::TaskCompose)
                    || self.collaboration_view.as_ref() != Some(&expected)
                {
                    return Err(RescueError::Invalid("message review closed or changed"));
                }
                // Must not retain input even after rejection. Core owns exact
                // UTF-8, bidi/control and secret-shape validation.
                let mut candidate = self.collaboration_current()?;
                match (&expected.channel, &expected.composer) {
                    (Channel::Agent(id), Some(Composer::Chat(speaker))) => {
                        candidate.append_agent_chat(id, *speaker, &input)?;
                    }
                    (
                        Channel::Task(id),
                        Some(Composer::Task {
                            author: Some(agent),
                            kind: Some(kind),
                        }),
                    ) => {
                        candidate.post_task_message(id, agent, *kind, &input)?;
                    }
                    _ => return Err(RescueError::Invalid("complete message selection first")),
                }
                let result = self.store()?.save(&candidate, Some(expected.revision));
                let saved = match result {
                    Ok(saved) => saved,
                    Err(_) => {
                        self.discard_collaboration();
                        return Err(RescueError::Invalid(
                            "message not saved; reopen collaboration",
                        ));
                    }
                };
                let mut next = expected;
                next.revision = saved.revision();
                next.composer = None;
                next.page = 0;
                next.author_page = 0;
                let screen = next.reader();
                self.ui.project = Some(saved);
                self.ui.status = "LOCAL CHECKPOINT SAVED";
                self.collaboration_view = Some(next);
                self.choose_screen(screen);
            }
            _ => return Err(RescueError::Invalid("collaboration action is unavailable")),
        }
        Ok(())
    }

    pub(super) fn collaboration_presentation(&self, p: &mut Presentation) {
        use CollaborationCommand::*;
        let Some(view) = &self.collaboration_view else {
            p.text("No collaboration view open.");
            p.button("Return to workspace", Command::Screen(Screen::Main));
            return;
        };
        let Some(project) = self.ui.project.as_ref().filter(|project| {
            project.id() == view.project_id && project.revision() == view.revision
        }) else {
            p.text("Project changed. Return to the workspace and reopen.");
            p.button("Return to workspace", Command::Screen(Screen::Main));
            return;
        };
        p.info(
            "Local simulation",
            "Locally recorded or scripted exercise messages on this device. No AI-generated responses, provider delivery, or remote execution.",
            "Offline",
        );
        let command = |cmd| Command::Collaboration(cmd);
        match (&view.channel, self.screen) {
            (Channel::Agent(id), Screen::AgentChat) => {
                let Some(agent) = simulated_agent(project, id) else {
                    p.text("Local simulator no longer available.");
                    p.button("Return to workspace", command(Back));
                    return;
                };
                p.heading(display_agent_name(agent));
                p.secondary(format!(
                    "{:?} · Separate history for this agent",
                    agent.role()
                ));
                p.button(
                    "Record operator entry",
                    command(ComposeChat(ChatSpeaker::Operator)),
                );
                p.button(
                    "Record simulated reply",
                    command(ComposeChat(ChatSpeaker::SimulatedAgent)),
                );
                let entries: Vec<_> = project.collaboration().agent_chat(id).collect();
                let pages = entries.len().div_ceil(HISTORY_PAGE).max(1);
                let page = view.page.min(pages - 1);
                if entries.is_empty() {
                    p.empty("No local chat entries");
                }
                p.secondary(format!("Page {} of {} · newest first", page + 1, pages));
                for entry in entries
                    .iter()
                    .rev()
                    .skip(page * HISTORY_PAGE)
                    .take(HISTORY_PAGE)
                {
                    p.heading(format!(
                        "#{} · {}",
                        entry.sequence(),
                        chat_speaker(&entry.speaker())
                    ));
                    p.widgets
                        .push(Widget::Text(safe_context_text(entry.body()), 6));
                }
                history_controls(p, page, pages);
            }
            (Channel::Task(id), Screen::TaskChannel) => {
                let Some(task) = project.tasks().iter().find(|t| t.id() == id) else {
                    p.text("Task unavailable.");
                    p.button("Return to workspace", command(Back));
                    return;
                };
                p.heading(safe_context_text(task.title()));
                p.secondary("Shared by simulated team members. Advisory only; a message never changes task state, ownership or progress.");
                if project
                    .agents()
                    .agents()
                    .iter()
                    .any(|a| simulated_agent(project, a.id()).is_some())
                {
                    p.button("Record task message", command(ComposeTask));
                } else {
                    p.secondary("Register a simulated agent to record task messages.");
                }
                let messages: Vec<_> = project.collaboration().task_messages(id).collect();
                let pages = messages.len().div_ceil(HISTORY_PAGE).max(1);
                let page = view.page.min(pages - 1);
                if messages.is_empty() {
                    p.empty("No local task messages");
                }
                p.secondary(format!("Page {} of {} · newest first", page + 1, pages));
                for entry in messages
                    .iter()
                    .rev()
                    .skip(page * HISTORY_PAGE)
                    .take(HISTORY_PAGE)
                {
                    let author = simulated_agent(project, entry.agent_id())
                        .map(display_agent_name)
                        .unwrap_or_else(|| "Unavailable simulator".into());
                    p.heading(format!(
                        "#{} · {} · {}",
                        entry.sequence(),
                        message_kind(&entry.kind()),
                        author
                    ));
                    p.secondary("Recorded simulated message (local, not AI)");
                    p.widgets
                        .push(Widget::Text(safe_context_text(entry.body()), 6));
                }
                history_controls(p, page, pages);
            }
            (Channel::Agent(id), Screen::ChatCompose) => {
                if let (Some(agent), Some(Composer::Chat(speaker))) =
                    (simulated_agent(project, id), &view.composer)
                {
                    p.info(display_agent_name(agent), chat_speaker(speaker), "Manual");
                    message_field(p, "Save local entry", view.clone());
                }
            }
            (Channel::Task(id), Screen::TaskCompose) => {
                if let Some(task) = project.tasks().iter().find(|t| t.id() == id)
                    && let Some(Composer::Task { author, kind }) = &view.composer
                {
                    p.heading(safe_context_text(task.title()));
                    match (author, kind) {
                        (None, _) => {
                            p.heading("Choose simulated message author");
                            let agents: Vec<_> = project
                                .agents()
                                .agents()
                                .iter()
                                .filter(|a| simulated_agent(project, a.id()).is_some())
                                .collect();
                            let pages = agents.len().div_ceil(HISTORY_PAGE).max(1);
                            let page = view.author_page.min(pages - 1);
                            for agent in agents.iter().skip(page * HISTORY_PAGE).take(HISTORY_PAGE)
                            {
                                p.row(
                                    display_agent_name(agent),
                                    format!("{:?} · Local simulator", agent.role()),
                                    "Select",
                                    command(ChooseAuthor(agent.id().to_owned())),
                                );
                            }
                            if page > 0 {
                                p.button("Previous authors", command(AuthorPage(page - 1)));
                            }
                            if page + 1 < pages {
                                p.button("Next authors", command(AuthorPage(page + 1)));
                            }
                        }
                        (Some(author), None) => {
                            if let Some(agent) = simulated_agent(project, author) {
                                p.info(display_agent_name(agent), "Selected author", "Manual");
                                p.heading("Choose an advisory message type");
                                for kind in [
                                    MessageKind::Update,
                                    MessageKind::Question,
                                    MessageKind::Finding,
                                    MessageKind::Review,
                                    MessageKind::Handoff,
                                ] {
                                    p.button(message_kind(&kind), command(ChooseKind(kind)));
                                }
                            }
                        }
                        (Some(author), Some(kind)) => {
                            if let Some(agent) = simulated_agent(project, author) {
                                p.info(display_agent_name(agent), message_kind(kind), "Manual");
                                message_field(p, "Save task message", view.clone());
                            }
                        }
                    }
                }
            }
            _ => p.text("Collaboration view unavailable."),
        }
        p.button(
            if matches!(self.screen, Screen::AgentChat | Screen::TaskChannel) {
                "Return to workspace"
            } else {
                "Cancel message"
            },
            command(Back),
        );
    }
}

fn message_field(p: &mut Presentation, label: &str, view: LocalCollaboration) {
    p.secondary("Keep credentials and sensitive information out of messages. Up to 2048 UTF-8 bytes. Cancel discards unsaved text.");
    p.secondary("Saving advances the project revision. A previously reviewed recovery checkpoint may become historical; review or record a current checkpoint before handoff.");
    p.widgets
        .push(Widget::ContextInput("Message".into(), String::new()));
    p.button(
        label,
        Command::Collaboration(CollaborationCommand::Save(view)),
    );
}

fn history_controls(p: &mut Presentation, page: usize, pages: usize) {
    if page > 0 {
        p.button(
            "Previous entries",
            Command::Collaboration(CollaborationCommand::HistoryPage(page - 1)),
        );
    }
    if page + 1 < pages {
        p.button(
            "Older entries",
            Command::Collaboration(CollaborationCommand::HistoryPage(page + 1)),
        );
    }
}
