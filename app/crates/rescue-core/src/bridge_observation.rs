//! Bounded manual imports of external coordination records. A GitHub comment
//! or copied metadata envelope is not authenticated agent identity, current
//! availability, provider connectivity, task ownership, or permission to act.
//! Original comment bodies are only inspected transiently for classification
//! and a content digest; they are never retained, dispatched, or rendered.
use crate::{Project, RescueError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const BRIDGE_REPOSITORY: &str = "yushbush343-create/termux-agent-bridge";
pub const MAX_BRIDGE_IMPORT_BYTES: usize = 64 * 1024;
pub const MAX_BRIDGE_METADATA_BYTES: usize = 2048;
pub const MAX_BRIDGE_OBSERVATIONS: usize = 64;
const MAX_SOURCE_ID: u64 = i64::MAX as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeAgentLabel {
    ChatBbt,
    ChatGpt,
}
impl BridgeAgentLabel {
    fn ready_marker(self) -> &'static str {
        match self {
            Self::ChatBbt => "AGENT_READY | Chat BBT | read-only coordination",
            Self::ChatGpt => "AGENT_READY | ChatGPT | read-only coordination",
        }
    }
    /// The comment's self-reported label, not a verified agent name.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::ChatBbt => "Chat BBT",
            Self::ChatGpt => "ChatGPT",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeObservationKind {
    Ready,
    Result,
}
impl BridgeObservationKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Ready => "Self-reported readiness",
            Self::Result => "Self-reported result",
        }
    }
}

/// Strict normalized envelope supplied by the explicitly reviewed acquisition
/// path. `repository`, issue and timestamps are claims from this input; this
/// parser alone cannot authenticate GitHub or prove the comment existed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommentEnvelope {
    repository: String,
    issue: u64,
    comment_id: u64,
    created_at: String,
    updated_at: String,
    body: String,
}

/// Historical, operator-imported metadata. Neither deserialization nor
/// recording these values proves the source or author; the digest correlates
/// exact supplied UTF-8 bytes only. No body, credentials, free-form agent
/// names, endpoint parameters, or execution state enter project storage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BridgeObservation {
    repository: String,
    issue: u64,
    comment_id: u64,
    created_at: String,
    updated_at: String,
    label: BridgeAgentLabel,
    kind: BridgeObservationKind,
    content_digest: String,
}

impl BridgeObservation {
    /// Parse an exact, bounded normalized comment envelope. Unknown fields or
    /// marker lookalikes reject rather than silently dropping input fields.
    pub fn parse_json(input: &[u8]) -> Result<Self> {
        if input.len() > MAX_BRIDGE_IMPORT_BYTES {
            return Err(RescueError::Invalid("bridge import size"));
        }
        // Do not expose serde errors: field names and bodies are untrusted.
        let raw: CommentEnvelope = serde_json::from_slice(input)
            .map_err(|_| RescueError::Invalid("bridge comment envelope"))?;
        let (label, kind) =
            classify_comment(&raw.body).ok_or(RescueError::Invalid("bridge comment marker"))?;
        let r = Self {
            repository: raw.repository,
            issue: raw.issue,
            comment_id: raw.comment_id,
            created_at: raw.created_at,
            updated_at: raw.updated_at,
            label,
            kind,
            content_digest: blake3::hash(raw.body.as_bytes()).to_hex().to_string(),
        };
        r.validate()?;
        Ok(r)
    }

    /// Import previously stripped metadata. Manual metadata is unverified,
    /// even if the content digest is well formed or matches a known record.
    pub fn parse_metadata_json(input: &[u8]) -> Result<Self> {
        if input.len() > MAX_BRIDGE_METADATA_BYTES {
            return Err(RescueError::Invalid("bridge metadata size"));
        }
        let r: Self = serde_json::from_slice(input)
            .map_err(|_| RescueError::Invalid("bridge metadata envelope"))?;
        r.validate()?;
        Ok(r)
    }

    /// Transfer only bounded metadata, never the raw comment. The recipient
    /// must label this as an operator-imported historical record.
    pub fn to_metadata_json(&self) -> Result<String> {
        self.validate()?;
        let data = serde_json::to_string(self)?;
        if data.len() > MAX_BRIDGE_METADATA_BYTES {
            return Err(RescueError::Invalid("bridge metadata size"));
        }
        Ok(data)
    }
    pub fn repository(&self) -> &str {
        BRIDGE_REPOSITORY
    }
    pub fn issue(&self) -> u64 {
        self.issue
    }
    pub fn comment_id(&self) -> u64 {
        self.comment_id
    }
    pub fn created_at(&self) -> &str {
        &self.created_at
    }
    pub fn updated_at(&self) -> &str {
        &self.updated_at
    }
    pub fn label(&self) -> BridgeAgentLabel {
        self.label
    }
    pub fn kind(&self) -> BridgeObservationKind {
        self.kind
    }
    pub fn content_digest(&self) -> &str {
        &self.content_digest
    }
    /// Inert reference computed from the fixed repository and numeric IDs,
    /// not an arbitrary URL supplied by an imported message body.
    pub fn source_url(&self) -> String {
        format!(
            "https://github.com/{BRIDGE_REPOSITORY}/issues/{}#issuecomment-{}",
            self.issue, self.comment_id
        )
    }

    fn validate(&self) -> Result<()> {
        if self.repository != BRIDGE_REPOSITORY
            || !(1..=MAX_SOURCE_ID).contains(&self.issue)
            || !(1..=MAX_SOURCE_ID).contains(&self.comment_id)
        {
            return Err(RescueError::Invalid("bridge source scope"));
        }
        if !canonical_utc(&self.created_at)
            || !canonical_utc(&self.updated_at)
            || self.updated_at < self.created_at
        {
            return Err(RescueError::Invalid("bridge timestamps"));
        }
        if self.content_digest.len() != 64
            || !self
                .content_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(RescueError::Invalid("bridge digest"));
        }
        // The exact Ready text is public and fixed. Check consistency of the
        // supplied digest and label, without implying source authenticity.
        if self.kind == BridgeObservationKind::Ready
            && self.content_digest
                != blake3::hash(self.label.ready_marker().as_bytes())
                    .to_hex()
                    .as_str()
        {
            return Err(RescueError::Invalid("bridge readiness digest"));
        }
        Ok(())
    }
}

fn classify_comment(body: &str) -> Option<(BridgeAgentLabel, BridgeObservationKind)> {
    if body.chars().any(|ch| {
        (ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
            || matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{206f}')
    }) {
        return None;
    }
    for (label, result) in [
        (BridgeAgentLabel::ChatBbt, "AGENT_RESULT | Chat BBT | "),
        (BridgeAgentLabel::ChatGpt, "AGENT_RESULT | ChatGPT | "),
    ] {
        if body == label.ready_marker() {
            return Some((label, BridgeObservationKind::Ready));
        }
        if body
            .strip_prefix(result)
            .is_some_and(|tail| !tail.trim().is_empty())
        {
            return Some((label, BridgeObservationKind::Result));
        }
    }
    None
}

/// Validate exactly YYYY-MM-DDTHH:MM:SSZ, no offsets, fractions, leap seconds
/// or non-ASCII digits. Lexicographic order then is chronological order.
fn canonical_utc(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return false;
    }
    fn decimal(bytes: &[u8]) -> Option<u32> {
        bytes.iter().try_fold(0, |n, &b| {
            b.is_ascii_digit().then(|| n * 10 + u32::from(b - b'0'))
        })
    }
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        decimal(&b[0..4]),
        decimal(&b[5..7]),
        decimal(&b[8..10]),
        decimal(&b[11..13]),
        decimal(&b[14..16]),
        decimal(&b[17..19]),
    ) else {
        return false;
    };
    if year == 0 || hour > 23 || minute > 59 || second > 59 {
        return false;
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// Bounded local project history. No eviction or replacement is permitted:
/// changed metadata for an existing comment ID needs independent review,
/// rather than silently overwriting the previously imported observation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BridgeObservations {
    entries: Vec<BridgeObservation>,
}
impl BridgeObservations {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn entries(&self) -> &[BridgeObservation] {
        &self.entries
    }
    /// Used on project decode/save as well as imported records. Deserialized
    /// observations are unverified historical claims, never runtime evidence.
    pub fn validate(&self) -> Result<()> {
        if self.entries.len() > MAX_BRIDGE_OBSERVATIONS {
            return Err(RescueError::Invalid("bridge observation limit"));
        }
        let mut ids = HashSet::new();
        for r in &self.entries {
            r.validate()?;
            if !ids.insert(r.comment_id) {
                return Err(RescueError::Invalid("duplicate bridge comment"));
            }
        }
        Ok(())
    }
    fn record(&mut self, observation: BridgeObservation) -> Result<bool> {
        observation.validate()?;
        if let Some(existing) = self
            .entries
            .iter()
            .find(|r| r.comment_id == observation.comment_id)
        {
            return if existing == &observation {
                Ok(false)
            } else {
                Err(RescueError::Invalid("bridge comment conflict"))
            };
        }
        if self.entries.len() >= MAX_BRIDGE_OBSERVATIONS {
            return Err(RescueError::Invalid("bridge observation limit"));
        }
        self.entries.push(observation);
        Ok(true)
    }
}
impl Project {
    pub fn bridge_observations(&self) -> &BridgeObservations {
        &self.bridge_observations
    }
    /// Record historical imported metadata only. This cannot alter tasks,
    /// agents, claims, local chats, shared messages, progress, or permissions.
    /// The caller persists through the existing project revision CAS.
    pub fn record_bridge_observation(&mut self, observation: BridgeObservation) -> Result<bool> {
        self.bridge_observations.record(observation)
    }
}
