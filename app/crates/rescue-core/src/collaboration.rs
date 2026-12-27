//! Bounded, app-private collaboration records for explicit local simulations.
//!
//! Agent chats are independent logical histories, not a security boundary or
//! proof of private provider sessions. Only an explicit task-message operation
//! shares a record with the selected task. All entries are locally authored or
//! scripted simulation data. They grant no execution, delivery, assignment,
//! progress or provider authority, and must not contain credentials.
use crate::{
    Project, RescueError, Result,
    agents::{AgentKind, AgentRole, EvidenceSource},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

pub const MAX_MESSAGE_BYTES: usize = 2048;
pub const MAX_COLLABORATION_ENTRIES: usize = 512;
pub const MAX_AGENT_CHAT_ENTRIES: usize = 128;
pub const MAX_TASK_MESSAGE_ENTRIES: usize = 128;
// Limit the canonical encoded data, not just raw text, to bound private
// project and immutable recovery/handoff snapshot amplification.
pub const MAX_COLLABORATION_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatSpeaker {
    Operator,
    SimulatedAgent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Update,
    Question,
    Finding,
    Review,
    Handoff,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatEntry {
    sequence: u64,
    agent_id: String,
    speaker: ChatSpeaker,
    body: String,
}

impl fmt::Debug for ChatEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatEntry")
            .field("sequence", &self.sequence)
            .field("agent_id", &self.agent_id)
            .field("speaker", &self.speaker)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

impl ChatEntry {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }
    pub fn speaker(&self) -> ChatSpeaker {
        self.speaker
    }
    pub fn body(&self) -> &str {
        &self.body
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskMessage {
    sequence: u64,
    task_id: String,
    agent_id: String,
    kind: MessageKind,
    body: String,
}

impl fmt::Debug for TaskMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskMessage")
            .field("sequence", &self.sequence)
            .field("task_id", &self.task_id)
            .field("agent_id", &self.agent_id)
            .field("kind", &self.kind)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

impl TaskMessage {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn task_id(&self) -> &str {
        &self.task_id
    }
    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }
    pub fn kind(&self) -> MessageKind {
        self.kind
    }
    pub fn body(&self) -> &str {
        &self.body
    }
}

/// Read-only from the public Project API. Untrusted deserialization cannot
/// install a Collaboration in a Project; Project decoding validates all
/// records against the current registry and task list before loading.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collaboration {
    chats: Vec<ChatEntry>,
    task_messages: Vec<TaskMessage>,
    next_sequence: u64,
}

impl Collaboration {
    pub(crate) fn is_empty(&self) -> bool {
        self.chats.is_empty() && self.task_messages.is_empty() && self.next_sequence == 0
    }

    pub fn agent_chat<'a>(&'a self, agent_id: &'a str) -> impl Iterator<Item = &'a ChatEntry> {
        self.chats.iter().filter(move |m| m.agent_id == agent_id)
    }

    pub fn task_messages<'a>(&'a self, task_id: &'a str) -> impl Iterator<Item = &'a TaskMessage> {
        self.task_messages
            .iter()
            .filter(move |m| m.task_id == task_id)
    }

    pub(crate) fn validate_against(&self, project: &Project) -> Result<()> {
        let count = self
            .chats
            .len()
            .checked_add(self.task_messages.len())
            .ok_or(RescueError::Invalid("collaboration entry limit"))?;
        if count > MAX_COLLABORATION_ENTRIES || self.next_sequence != count as u64 {
            return Err(RescueError::Invalid(
                "collaboration entry limit or sequence",
            ));
        }

        let mut seen = BTreeSet::new();
        let mut chat_counts = BTreeMap::new();
        let mut task_counts = BTreeMap::new();
        let mut prev = None;
        for entry in &self.chats {
            validate_sequence(entry.sequence, prev, self.next_sequence, &mut seen)?;
            prev = Some(entry.sequence);
            require_simulated(project, &entry.agent_id)?;
            validate_body(&entry.body)?;
            count_scope(&mut chat_counts, &entry.agent_id, MAX_AGENT_CHAT_ENTRIES)?;
        }
        prev = None;
        for entry in &self.task_messages {
            validate_sequence(entry.sequence, prev, self.next_sequence, &mut seen)?;
            prev = Some(entry.sequence);
            require_simulated(project, &entry.agent_id)?;
            require_task(project, &entry.task_id)?;
            validate_body(&entry.body)?;
            count_scope(&mut task_counts, &entry.task_id, MAX_TASK_MESSAGE_ENTRIES)?;
        }
        if serde_json::to_vec(self)?.len() > MAX_COLLABORATION_BYTES {
            return Err(RescueError::Invalid("collaboration encoded size limit"));
        }
        Ok(())
    }

    fn allocate_sequence(&mut self) -> Result<u64> {
        let seq = self.next_sequence;
        self.next_sequence = seq
            .checked_add(1)
            .ok_or(RescueError::Invalid("collaboration sequence overflow"))?;
        Ok(seq)
    }
}

fn validate_sequence(
    seq: u64,
    previous: Option<u64>,
    next: u64,
    seen: &mut BTreeSet<u64>,
) -> Result<()> {
    // Unique in both streams, ordered within each stream and dense globally.
    if seq >= next || previous.is_some_and(|p| p >= seq) || !seen.insert(seq) {
        return Err(RescueError::Invalid("collaboration sequence"));
    }
    Ok(())
}

fn count_scope<'a>(counts: &mut BTreeMap<&'a str, usize>, id: &'a str, max: usize) -> Result<()> {
    let count = counts.entry(id).or_default();
    *count += 1;
    if *count > max {
        return Err(RescueError::Invalid("collaboration scope entry limit"));
    }
    Ok(())
}

fn require_simulated(project: &Project, id: &str) -> Result<()> {
    let agent = project
        .agents()
        .agent(id)
        .ok_or(RescueError::Invalid("unknown collaboration agent"))?;
    if agent.kind() != &AgentKind::Simulated || agent.evidence() != EvidenceSource::LocalSimulation
    {
        return Err(RescueError::Invalid(
            "collaboration requires local simulation",
        ));
    }
    Ok(())
}

fn require_task(project: &Project, id: &str) -> Result<()> {
    if !project.tasks().iter().any(|t| t.id() == id) {
        return Err(RescueError::Invalid("unknown collaboration task"));
    }
    Ok(())
}

fn validate_body(body: &str) -> Result<()> {
    if body.trim().is_empty()
        || body.len() > MAX_MESSAGE_BYTES
        || body.chars().any(|ch| {
            (ch.is_control() && ch != '\n' && ch != '\t')
                || matches!(
                    ch,
                    '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{206f}'
                )
        })
    {
        return Err(RescueError::Invalid("collaboration message text"));
    }
    if credential_like(body) {
        return Err(RescueError::Invalid(
            "collaboration messages must not contain credentials",
        ));
    }
    Ok(())
}

// Conservative defense in depth for accidentally pasted credentials, not a
// general-purpose scanner or a guarantee that arbitrary text is nonsecret.
fn credential_like(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    // Reject the shape of private-key armor (including algorithm variants
    // and PGP blocks), not specific key formats. This is a text-input guard:
    // it does not parse, import, or support any private-key material.
    if lower.contains("private key-----") || lower.contains("private key block-----") {
        return true;
    }
    let boundary =
        |offset: usize| offset == 0 || !lower.as_bytes()[offset - 1].is_ascii_alphanumeric();
    let token_byte = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.');
    for prefix in [
        "sk-",
        "sk_",
        "github_pat_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xapp-",
        "aiza",
        "ya29.",
    ] {
        if lower.match_indices(prefix).any(|(offset, _)| {
            boundary(offset)
                && lower.as_bytes()[offset + prefix.len()..]
                    .iter()
                    .take_while(|byte| token_byte(byte))
                    .take(8)
                    .count()
                    == 8
        }) {
            return true;
        }
    }
    if lower.match_indices("bearer").any(|(offset, _)| {
        let suffix = &lower[offset + "bearer".len()..];
        boundary(offset)
            && suffix.starts_with([' ', '\t', '\n'])
            && suffix
                .trim_start_matches([' ', '\t', '\n'])
                .as_bytes()
                .iter()
                .take_while(|byte| token_byte(byte))
                .take(8)
                .count()
                == 8
    }) {
        return true;
    }
    // Common AWS access-key identifier and compact JWT shapes are rejected
    // even if the operator omits a label. These are syntactic checks only.
    for token in
        body.split(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')))
    {
        let token = token.trim_matches('.');
        if token.len() == 20
            && (token.starts_with("AKIA") || token.starts_with("ASIA"))
            && token
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        {
            return true;
        }
        if token.starts_with("eyJ") {
            let mut segments = token.split('.');
            let is_segment = |part: &str| {
                part.len() >= 8
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            };
            if segments.next().is_some_and(is_segment)
                && segments.next().is_some_and(is_segment)
                && segments.next().is_some_and(is_segment)
                && segments.next().is_none()
            {
                return true;
            }
        }
    }
    for label in [
        "api_key",
        "api key",
        "apikey",
        "api-key",
        "password",
        "access_token",
        "access token",
        "refresh_token",
        "refresh token",
        "client_secret",
        "client secret",
        "secret_key",
        "secret key",
        "authorization",
        "token",
        "secret",
    ] {
        if lower.match_indices(label).any(|(offset, _)| {
            if !boundary(offset) {
                return false;
            }
            let suffix = lower[offset + label.len()..].trim_start_matches([' ', '\t', '"', '\'']);
            suffix
                .strip_prefix(['=', ':'])
                .is_some_and(|rest| !rest.trim().is_empty())
        }) {
            return true;
        }
    }
    false
}

impl Project {
    /// Create the five reserved local demonstration agents all-or-nothing.
    /// Merely registering them neither assigns nor executes a task.
    pub fn create_simulated_team(&mut self) -> Result<()> {
        let mut candidate = self.agents.clone();
        for (id, name, role) in [
            ("team-leader", "Leader", AgentRole::Orchestrator),
            ("team-researcher", "Researcher", AgentRole::Researcher),
            ("team-developer", "Developer", AgentRole::Developer),
            ("team-tester", "Tester", AgentRole::Tester),
            ("team-reviewer", "Reviewer", AgentRole::Reviewer),
        ] {
            candidate.register(id, name, role, AgentKind::Simulated)?;
        }
        self.agents = candidate;
        Ok(())
    }

    pub fn collaboration(&self) -> &Collaboration {
        &self.collaboration
    }

    /// Add user-authored or scripted local text to this agent's independent
    /// history. This never sends a model request or broadcasts to another agent.
    pub fn append_agent_chat(
        &mut self,
        agent_id: &str,
        speaker: ChatSpeaker,
        body: &str,
    ) -> Result<()> {
        require_simulated(self, agent_id)?;
        validate_body(body)?;
        let mut candidate = self.collaboration.clone();
        let sequence = candidate.allocate_sequence()?;
        candidate.chats.push(ChatEntry {
            sequence,
            agent_id: agent_id.into(),
            speaker,
            body: body.into(),
        });
        candidate.validate_against(self)?;
        self.collaboration = candidate;
        Ok(())
    }

    /// Explicitly record an advisory message in a task's shared local stream.
    /// Known simulated agents may contribute even without owning the task.
    /// Nothing here changes task state, ownership, private histories or progress.
    pub fn post_task_message(
        &mut self,
        task_id: &str,
        agent_id: &str,
        kind: MessageKind,
        body: &str,
    ) -> Result<()> {
        require_simulated(self, agent_id)?;
        require_task(self, task_id)?;
        validate_body(body)?;
        let mut candidate = self.collaboration.clone();
        let sequence = candidate.allocate_sequence()?;
        candidate.task_messages.push(TaskMessage {
            sequence,
            task_id: task_id.into(),
            agent_id: agent_id.into(),
            kind,
            body: body.into(),
        });
        candidate.validate_against(self)?;
        self.collaboration = candidate;
        Ok(())
    }
}
