//! App-private, operator-supplied bridge metadata. No provider or GitHub
//! transport here: imported records are advisory and never confer authority.
use super::*;
use rescue_core::{
    RescueError, Result,
    bridge_observation::{BridgeObservation, MAX_BRIDGE_METADATA_BYTES},
};

const HISTORY_PAGE: usize = 4;

#[derive(Clone, Debug)]
pub(super) enum ExternalCoordinationCommand {
    Open { project_id: String, revision: u64 },
    Import(u64),
    Review(u64),
    Save(u64),
    Page { generation: u64, page: usize },
    Back(u64),
}

pub(super) struct ExternalCoordinationView {
    project_id: String,
    revision: u64,
    generation: u64,
    page: usize,
    review: Option<BridgeObservation>,
    notice: &'static str,
}

impl ExternalCoordinationView {
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    pub(super) fn destination(&self) -> String {
        // Exclude every metadata field, input and remote identifier. The
        // project ID is local, validated; only numeric scope remains.
        format!("{}:{}:{}", self.revision, self.generation, self.page)
    }
}

impl Screen {
    pub(super) fn external_coordination(self) -> bool {
        matches!(
            self,
            Self::ExternalCoordination | Self::BridgeImport | Self::BridgeReview
        )
    }
}

fn stale() -> RescueError {
    RescueError::Invalid("external coordination review expired; open Agents again")
}

impl Controller {
    fn next_external_generation(&mut self) -> Result<u64> {
        self.external_generation = self
            .external_generation
            .checked_add(1)
            .ok_or(RescueError::Invalid("external coordination view limit"))?;
        Ok(self.external_generation)
    }

    pub(super) fn external_coordination_entry(project: &Project, p: &mut Presentation) {
        p.row(
            "External coordination",
            "Import historical ChatGPT / Chat BBT bridge evidence; no dispatch",
            "Unverified",
            Command::ExternalCoordination(ExternalCoordinationCommand::Open {
                project_id: project.id().to_owned(),
                revision: project.revision(),
            }),
        );
    }

    /// Drop retained sanitized metadata on any navigation/lifecycle boundary.
    pub(super) fn discard_external_coordination(&mut self) -> bool {
        self.external_coordination_view = None;
        if self.screen.external_coordination() {
            self.choose_screen(Screen::Main);
            self.ui.refresh();
            return true;
        }
        false
    }

    fn external_current(&mut self, generation: u64, screen: Screen) -> Result<Project> {
        if self.screen != screen {
            return Err(stale());
        }
        let view = self
            .external_coordination_view
            .as_ref()
            .filter(|v| v.generation == generation)
            .ok_or_else(stale)?;
        let project = match self.project() {
            Ok(p) if p.id() == view.project_id && p.revision() == view.revision => {
                self.store()?.load(&view.project_id)
            }
            _ => Err(stale()),
        };
        match project {
            Ok(p) if p.revision() == view.revision && self.ui.project.as_ref() == Some(&p) => Ok(p),
            _ => {
                self.discard_external_coordination();
                Err(stale())
            }
        }
    }

    fn external_stage(&mut self, screen: Screen) -> Result<()> {
        let next = self.next_external_generation()?;
        let view = self.external_coordination_view.as_mut().ok_or_else(stale)?;
        view.generation = next;
        view.review = None;
        view.notice = "";
        self.choose_screen(screen);
        Ok(())
    }

    pub(super) fn external_coordination_action(
        &mut self,
        command: ExternalCoordinationCommand,
        input: &str,
    ) -> Result<()> {
        use ExternalCoordinationCommand::*;
        match command {
            Open {
                project_id,
                revision,
            } => {
                if self.screen != Screen::Main || self.ui.route != Route::Agents {
                    return Err(stale());
                }
                let original = self.project()?;
                if original.id() != project_id || original.revision() != revision {
                    return Err(stale());
                }
                let loaded = self.store()?.load(&project_id)?;
                if &loaded != original {
                    return Err(stale());
                }
                let generation = self.next_external_generation()?;
                self.external_coordination_view = Some(ExternalCoordinationView {
                    project_id,
                    revision,
                    generation,
                    page: 0,
                    review: None,
                    notice: "",
                });
                self.choose_screen(Screen::ExternalCoordination);
            }
            Import(generation) => {
                self.external_current(generation, Screen::ExternalCoordination)?;
                self.external_stage(Screen::BridgeImport)?;
            }
            Review(generation) => {
                self.external_current(generation, Screen::BridgeImport)?;
                let observation = BridgeObservation::parse_metadata_json(input.as_bytes())
                    .map_err(|_| {
                        RescueError::Invalid("malformed or unsupported metadata; nothing saved")
                    })?;
                self.external_stage(Screen::BridgeReview)?;
                self.external_coordination_view
                    .as_mut()
                    .ok_or_else(stale)?
                    .review = Some(observation);
            }
            Save(generation) => {
                let mut candidate = self.external_current(generation, Screen::BridgeReview)?;
                let record = self
                    .external_coordination_view
                    .as_mut()
                    .and_then(|v| v.review.take())
                    .ok_or_else(stale)?;
                let expected = candidate.revision();
                // Consume the review even if record validation or persistence
                // fails. Do not let an old action retry with new scope.
                self.external_stage(Screen::ExternalCoordination)?;
                let created = candidate.record_bridge_observation(record)?;
                if created {
                    let saved = self
                        .store()?
                        .save(&candidate, Some(expected))
                        .map_err(|_| {
                            RescueError::Invalid(
                                "bridge observation save not confirmed; reopen Agents before retry",
                            )
                        })?;
                    let view = self.external_coordination_view.as_mut().ok_or_else(stale)?;
                    view.revision = saved.revision();
                    view.notice = "Historical metadata saved locally.";
                    view.page = 0;
                    self.ui.project = Some(saved);
                } else {
                    let view = self.external_coordination_view.as_mut().ok_or_else(stale)?;
                    view.notice = "Identical metadata already recorded; no project change.";
                }
            }
            Page { generation, page } => {
                let project = self.external_current(generation, Screen::ExternalCoordination)?;
                let pages = project
                    .bridge_observations()
                    .entries()
                    .len()
                    .div_ceil(HISTORY_PAGE)
                    .max(1);
                if page >= pages {
                    return Err(RescueError::Invalid("observation page unavailable"));
                }
                self.external_stage(Screen::ExternalCoordination)?;
                self.external_coordination_view
                    .as_mut()
                    .ok_or_else(stale)?
                    .page = page;
            }
            Back(generation) if self.screen.external_coordination() => {
                let screen = self.screen;
                self.external_current(generation, screen)?;
                if screen == Screen::ExternalCoordination {
                    self.discard_external_coordination();
                } else {
                    self.external_stage(Screen::ExternalCoordination)?;
                }
            }
            Back(_) => return Err(stale()),
        }
        Ok(())
    }

    pub(super) fn external_coordination_presentation(&self, p: &mut Presentation) {
        use ExternalCoordinationCommand::*;
        let Some(view) = self.external_coordination_view.as_ref() else {
            p.error("No reviewed project scope. Return to Agents.");
            return;
        };
        let Some(project) = self.ui.project.as_ref().filter(|project| {
            project.id() == view.project_id && project.revision() == view.revision
        }) else {
            p.error("Project changed. Reopen Agents before recording metadata.");
            return;
        };
        let scope = view.generation;
        let cmd = Command::ExternalCoordination;
        match self.screen {
            Screen::ExternalCoordination => {
                p.heading("Reported external agents");
                p.info(
                    "ChatGPT and Chat BBT",
                    "Historical operator-imported metadata only. No live connection or agent identity verification.",
                    "Unverified",
                );
                p.secondary("No automatic polling, dispatch, task assignment, provider calls, execution or credentials.");
                if !view.notice.is_empty() {
                    p.text(view.notice);
                }
                let entries = project.bridge_observations().entries();
                if entries.is_empty() {
                    p.empty("No recorded bridge observations");
                } else {
                    let pages = entries.len().div_ceil(HISTORY_PAGE).max(1);
                    let page = view.page.min(pages - 1);
                    p.heading(format!("{} historical observation(s)", entries.len()));
                    p.secondary(format!("Page {} of {pages}", page + 1));
                    for record in entries
                        .iter()
                        .rev()
                        .skip(page * HISTORY_PAGE)
                        .take(HISTORY_PAGE)
                    {
                        render_record(p, record);
                    }
                    if page > 0 {
                        p.button(
                            "Previous observations",
                            cmd(Page {
                                generation: scope,
                                page: page - 1,
                            }),
                        );
                    }
                    if page + 1 < pages {
                        p.button(
                            "Next observations",
                            cmd(Page {
                                generation: scope,
                                page: page + 1,
                            }),
                        );
                    }
                }
                p.button("Import bridge observation", cmd(Import(scope)));
                p.secondary(
                    "Import must be reviewed before local storage. No network request is made.",
                );
                p.button("Back to Agents", cmd(Back(scope)));
            }
            Screen::BridgeImport => {
                p.heading("Paste sanitized bridge metadata");
                p.secondary(format!("One JSON metadata record, at most {MAX_BRIDGE_METADATA_BYTES} bytes. Expected fields: repository, issue, comment_id, created_at, updated_at, label, kind, content_digest."));
                p.secondary("Do not paste comment bodies, instructions, URLs, API keys, tokens or credentials. No network verification is performed.");
                p.widgets.push(Widget::ContextInput(
                    "Observation metadata".into(),
                    String::new(),
                ));
                p.button("Review metadata", cmd(Review(scope)));
                p.button("Cancel", cmd(Back(scope)));
            }
            Screen::BridgeReview => {
                p.heading("Review historical bridge observation");
                p.secondary("Metadata is supplied by the operator, not fetched or verified by this app. Agent labels are self-reported and not identity. The digest is not a signature.");
                if let Some(record) = &view.review {
                    render_record(p, record);
                    p.secondary("Save only this metadata in the current app-private project. No task progress, ownership, permissions or live status change.");
                    p.button("Record historical observation", cmd(Save(scope)));
                } else {
                    p.error("Review expired; cancel and reopen.");
                }
                p.button("Cancel", cmd(Back(scope)));
            }
            _ => p.error("External coordination view is unavailable"),
        }
    }
}

/// Render only sanitized fields in inert private text. Source link is displayed
/// for the operator to inspect manually; it is never a navigation action.
fn render_record(p: &mut Presentation, record: &BridgeObservation) {
    p.info(
        format!(
            "{} · {}",
            record.label().display_name(),
            record.kind().display_name()
        ),
        "Self-reported agent label; historical imported metadata",
        "Unverified",
    );
    for line in [
        format!(
            "Source: {} · issue #{} · comment {}",
            record.repository(),
            record.issue(),
            record.comment_id()
        ),
        format!("Source link: {}", record.source_url()),
        format!(
            "Created: {} · updated: {}",
            record.created_at(),
            record.updated_at()
        ),
        format!(
            "Content digest (not a signature): {}",
            record.content_digest()
        ),
    ] {
        p.widgets.push(Widget::Text(line, 6));
    }
}
