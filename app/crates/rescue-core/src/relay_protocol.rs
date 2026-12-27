//! Pure versioned relay wire protocol. This module has no network, endpoint,
//! provider credential, execution, or consent authority. Client identifiers
//! and digests are untrusted equality bindings, not server grants.
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const RELAY_PROTOCOL_VERSION: u32 = 1;
pub const MAX_RELAY_WIRE_BYTES: usize = 16 * 1024;
pub const MAX_RELAY_PROMPT_BYTES: usize = 4096;
pub const MIN_RELAY_OUTPUT_TOKENS: u32 = 16;
pub const MAX_RELAY_OUTPUT_TOKENS: u32 = 512;
const MAX_MODEL_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RelayProtocolError {
    #[error("relay wire message exceeds byte limit")]
    TooLarge,
    #[error("invalid or unsupported relay wire schema")]
    InvalidWire,
    #[error("unsupported relay protocol version")]
    UnsupportedVersion,
    #[error("invalid relay identifier, input, model or token cap")]
    InvalidValue,
    #[error("credential-like relay content rejected")]
    CredentialLike,
    #[error("relay confirmation does not match preview")]
    ReviewMismatch,
}

pub(crate) fn key_shaped(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let boundary = |i: usize| i == 0 || !lower.as_bytes()[i - 1].is_ascii_alphanumeric();
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "aiza",
    ];
    PREFIXES.iter().any(|prefix| {
        lower.match_indices(prefix).any(|(i, _)| {
            boundary(i)
                && lower
                    .as_bytes()
                    .get(i + prefix.len())
                    .is_some_and(|b| b.is_ascii_alphanumeric())
        })
    }) || lower.match_indices("bearer").any(|(i, _)| {
        let rest = &lower[i + 6..];
        boundary(i)
            && rest.starts_with(char::is_whitespace)
            && rest
                .trim_start()
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphanumeric())
    })
}
fn lower_hex(value: &str, size: usize) -> bool {
    value.len() == size
        && !value.bytes().all(|b| b == b'0')
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn check_scope(project: &str, request: &str) -> Result<(), RelayProtocolError> {
    if project.is_empty()
        || project.len() > 64
        || !project
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || !lower_hex(request, 32)
    {
        return Err(RelayProtocolError::InvalidValue);
    }
    if key_shaped(project) {
        return Err(RelayProtocolError::CredentialLike);
    }
    Ok(())
}
fn check_digest(digest: &str) -> Result<(), RelayProtocolError> {
    if lower_hex(digest, 64) {
        Ok(())
    } else {
        Err(RelayProtocolError::InvalidValue)
    }
}
fn check_version(version: u32) -> Result<(), RelayProtocolError> {
    if version == RELAY_PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(RelayProtocolError::UnsupportedVersion)
    }
}
fn check_text(model: &str, prompt: &str, cap: u32) -> Result<(), RelayProtocolError> {
    if model.is_empty()
        || model.len() > MAX_MODEL_BYTES
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        || prompt.trim().is_empty()
        || prompt.len() > MAX_RELAY_PROMPT_BYTES
        || prompt
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        || !(MIN_RELAY_OUTPUT_TOKENS..=MAX_RELAY_OUTPUT_TOKENS).contains(&cap)
    {
        return Err(RelayProtocolError::InvalidValue);
    }
    if key_shaped(model) || key_shaped(prompt) {
        return Err(RelayProtocolError::CredentialLike);
    }
    Ok(())
}
fn digest(domain: &[u8], fields: &[&[u8]]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    for field in fields {
        hasher.update(&(field.len() as u64).to_le_bytes());
        hasher.update(field);
    }
    hasher.finalize().to_hex().to_string()
}
pub fn catalog_review_digest(
    project_id: &str,
    request_id: &str,
) -> Result<String, RelayProtocolError> {
    check_scope(project_id, request_id)?;
    Ok(digest(
        b"agent-rescue/relay/v1/catalog\0",
        &[project_id.as_bytes(), request_id.as_bytes()],
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayOperation {
    Catalog,
    Text,
}

/// All labels are caller-selected local identifiers, not account identity.
pub struct RelayCatalogRequest {
    project_id: String,
    request_id: String,
    digest: String,
}
impl RelayCatalogRequest {
    pub fn new(project_id: &str, request_id: &str) -> Result<Self, RelayProtocolError> {
        let digest = catalog_review_digest(project_id, request_id)?;
        Ok(Self {
            project_id: project_id.into(),
            request_id: request_id.into(),
            digest,
        })
    }
    pub fn project_id(&self) -> &str {
        &self.project_id
    }
    pub fn request_id(&self) -> &str {
        &self.request_id
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}
/// Exact user-input preview, not a provider request or server authorization.
/// No Debug/Serialize on this type: explicit wire encoding is the only path.
pub struct RelayTextPreview {
    project_id: String,
    request_id: String,
    model: String,
    prompt: String,
    max_output_tokens: u32,
    digest: String,
}
impl RelayTextPreview {
    pub fn new(
        project_id: &str,
        request_id: &str,
        model: &str,
        prompt: &str,
        max_output_tokens: u32,
    ) -> Result<Self, RelayProtocolError> {
        check_scope(project_id, request_id)?;
        check_text(model, prompt, max_output_tokens)?;
        let cap = max_output_tokens.to_le_bytes();
        let digest = digest(
            b"agent-rescue/relay/v1/text-preview\0",
            &[
                project_id.as_bytes(),
                request_id.as_bytes(),
                model.as_bytes(),
                prompt.as_bytes(),
                &cap,
            ],
        );
        Ok(Self {
            project_id: project_id.into(),
            request_id: request_id.into(),
            model: model.into(),
            prompt: prompt.into(),
            max_output_tokens,
            digest,
        })
    }
    pub fn project_id(&self) -> &str {
        &self.project_id
    }
    pub fn request_id(&self) -> &str {
        &self.request_id
    }
    pub fn model(&self) -> &str {
        &self.model
    }
    pub fn prompt(&self) -> &str {
        &self.prompt
    }
    pub fn max_output_tokens(&self) -> u32 {
        self.max_output_tokens
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}
/// Untrusted confirmation labels only. Matching a retained preview proves
/// equality, not consent, authentication, authorization or one-shot use.
pub struct RelayTextConfirmation {
    project_id: String,
    request_id: String,
    review_digest: String,
}
impl RelayTextConfirmation {
    pub fn new(
        project_id: &str,
        request_id: &str,
        review_digest: &str,
    ) -> Result<Self, RelayProtocolError> {
        check_scope(project_id, request_id)?;
        check_digest(review_digest)?;
        Ok(Self {
            project_id: project_id.into(),
            request_id: request_id.into(),
            review_digest: review_digest.into(),
        })
    }
    pub fn project_id(&self) -> &str {
        &self.project_id
    }
    pub fn request_id(&self) -> &str {
        &self.request_id
    }
    pub fn review_digest(&self) -> &str {
        &self.review_digest
    }
    pub fn matches_preview(&self, preview: &RelayTextPreview) -> bool {
        self.project_id == preview.project_id
            && self.request_id == preview.request_id
            && self.review_digest == preview.digest
    }
}
pub enum RelayRequest {
    Catalog(RelayCatalogRequest),
    TextPreview(RelayTextPreview),
    TextConfirm(RelayTextConfirmation),
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum WireRequest {
    Catalog {
        version: u32,
        project_id: String,
        request_id: String,
    },
    TextPreview {
        version: u32,
        project_id: String,
        request_id: String,
        model: String,
        prompt: String,
        max_output_tokens: u32,
    },
    TextConfirm {
        version: u32,
        project_id: String,
        request_id: String,
        review_digest: String,
    },
}
fn parse_wire<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, RelayProtocolError> {
    if bytes.len() > MAX_RELAY_WIRE_BYTES {
        return Err(RelayProtocolError::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(|_| RelayProtocolError::InvalidWire)
}
fn encode_wire<T: Serialize>(wire: &T) -> Result<Vec<u8>, RelayProtocolError> {
    let bytes = serde_json::to_vec(wire).map_err(|_| RelayProtocolError::InvalidWire)?;
    if bytes.len() > MAX_RELAY_WIRE_BYTES {
        return Err(RelayProtocolError::TooLarge);
    }
    Ok(bytes)
}
impl RelayRequest {
    pub fn operation(&self) -> RelayOperation {
        match self {
            Self::Catalog(_) => RelayOperation::Catalog,
            Self::TextPreview(_) | Self::TextConfirm(_) => RelayOperation::Text,
        }
    }
    pub fn parse(bytes: &[u8]) -> Result<Self, RelayProtocolError> {
        match parse_wire(bytes)? {
            WireRequest::Catalog {
                version,
                project_id,
                request_id,
            } => {
                check_version(version)?;
                Ok(Self::Catalog(RelayCatalogRequest::new(
                    &project_id,
                    &request_id,
                )?))
            }
            WireRequest::TextPreview {
                version,
                project_id,
                request_id,
                model,
                prompt,
                max_output_tokens,
            } => {
                check_version(version)?;
                Ok(Self::TextPreview(RelayTextPreview::new(
                    &project_id,
                    &request_id,
                    &model,
                    &prompt,
                    max_output_tokens,
                )?))
            }
            WireRequest::TextConfirm {
                version,
                project_id,
                request_id,
                review_digest,
            } => {
                check_version(version)?;
                Ok(Self::TextConfirm(RelayTextConfirmation::new(
                    &project_id,
                    &request_id,
                    &review_digest,
                )?))
            }
        }
    }
    pub fn encode(&self) -> Result<Vec<u8>, RelayProtocolError> {
        let version = RELAY_PROTOCOL_VERSION;
        let wire = match self {
            Self::Catalog(v) => WireRequest::Catalog {
                version,
                project_id: v.project_id.clone(),
                request_id: v.request_id.clone(),
            },
            Self::TextPreview(v) => WireRequest::TextPreview {
                version,
                project_id: v.project_id.clone(),
                request_id: v.request_id.clone(),
                model: v.model.clone(),
                prompt: v.prompt.clone(),
                max_output_tokens: v.max_output_tokens,
            },
            Self::TextConfirm(v) => WireRequest::TextConfirm {
                version,
                project_id: v.project_id.clone(),
                request_id: v.request_id.clone(),
                review_digest: v.review_digest.clone(),
            },
        };
        encode_wire(&wire)
    }
}

/// Only simulated status, never actual provider completion or connectivity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayMockTextStatus {
    MockCompleted,
    MockIncomplete,
    MockRejected,
    MockUnknown,
}
/// Optional mock-only token counts, never actual billing/provider usage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RelayMockUsage {
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: u64,
}
impl<'de> Deserialize<'de> for RelayMockUsage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct WireUsage {
            input_tokens: u64,
            output_tokens: u64,
            total_tokens: u64,
        }
        let usage = WireUsage::deserialize(deserializer)?;
        Self::new(usage.input_tokens, usage.output_tokens, usage.total_tokens)
            .map_err(serde::de::Error::custom)
    }
}
impl RelayMockUsage {
    pub fn new(
        input_tokens: u64,
        output_tokens: u64,
        total_tokens: u64,
    ) -> Result<Self, RelayProtocolError> {
        let usage = Self {
            input_tokens,
            output_tokens,
            total_tokens,
        };
        usage.validate(MAX_RELAY_OUTPUT_TOKENS)?;
        Ok(usage)
    }
    fn validate(&self, cap: u32) -> Result<(), RelayProtocolError> {
        if self.total_tokens > 1_000_000
            || self.output_tokens > u64::from(cap)
            || self.input_tokens.checked_add(self.output_tokens) != Some(self.total_tokens)
        {
            return Err(RelayProtocolError::InvalidValue);
        }
        Ok(())
    }
    pub fn input_tokens(&self) -> u64 {
        self.input_tokens
    }
    pub fn output_tokens(&self) -> u64 {
        self.output_tokens
    }
    pub fn total_tokens(&self) -> u64 {
        self.total_tokens
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayCatalogStatus {
    MockOnly,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayCatalogCompleteness {
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayPreviewStatus {
    PreviewOnly,
}

/// Wire response metadata has no raw text, prompt, model, credential, account
/// IDs or actual provider outcome. It cannot authorize a request.
pub struct RelayResponse {
    wire: WireResponse,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum WireResponse {
    #[serde(rename = "mock_catalog_result")]
    Catalog {
        version: u32,
        project_id: String,
        request_id: String,
        review_digest: String,
        status: RelayCatalogStatus,
        completeness: RelayCatalogCompleteness,
    },
    #[serde(rename = "text_preview_result")]
    Preview {
        version: u32,
        project_id: String,
        request_id: String,
        review_digest: String,
        status: RelayPreviewStatus,
    },
    #[serde(rename = "mock_text_result")]
    Text {
        version: u32,
        project_id: String,
        request_id: String,
        review_digest: String,
        status: RelayMockTextStatus,
        mock_usage: Option<RelayMockUsage>,
    },
}
impl RelayResponse {
    pub fn mock_catalog(request: &RelayCatalogRequest) -> Self {
        Self {
            wire: WireResponse::Catalog {
                version: RELAY_PROTOCOL_VERSION,
                project_id: request.project_id.clone(),
                request_id: request.request_id.clone(),
                review_digest: request.digest.clone(),
                status: RelayCatalogStatus::MockOnly,
                completeness: RelayCatalogCompleteness::Unknown,
            },
        }
    }
    pub fn text_preview(preview: &RelayTextPreview) -> Self {
        Self {
            wire: WireResponse::Preview {
                version: RELAY_PROTOCOL_VERSION,
                project_id: preview.project_id.clone(),
                request_id: preview.request_id.clone(),
                review_digest: preview.digest.clone(),
                status: RelayPreviewStatus::PreviewOnly,
            },
        }
    }
    /// Construct simulation metadata only after matching exact preview. No
    /// server grant, network dispatch, or real token usage has happened.
    pub fn mock_text_result(
        preview: &RelayTextPreview,
        confirmation: &RelayTextConfirmation,
        status: RelayMockTextStatus,
        mock_usage: Option<RelayMockUsage>,
    ) -> Result<Self, RelayProtocolError> {
        if !confirmation.matches_preview(preview) {
            return Err(RelayProtocolError::ReviewMismatch);
        }
        if let Some(usage) = mock_usage {
            usage.validate(preview.max_output_tokens)?;
        }
        let wire = WireResponse::Text {
            version: RELAY_PROTOCOL_VERSION,
            project_id: preview.project_id.clone(),
            request_id: preview.request_id.clone(),
            review_digest: preview.digest.clone(),
            status,
            mock_usage,
        };
        let response = Self { wire };
        response.validate()?;
        Ok(response)
    }
    pub fn parse(bytes: &[u8]) -> Result<Self, RelayProtocolError> {
        let response = Self {
            wire: parse_wire(bytes)?,
        };
        response.validate()?;
        Ok(response)
    }
    pub fn encode(&self) -> Result<Vec<u8>, RelayProtocolError> {
        encode_wire(&self.wire)
    }
    pub fn project_id(&self) -> &str {
        match &self.wire {
            WireResponse::Catalog { project_id, .. }
            | WireResponse::Preview { project_id, .. }
            | WireResponse::Text { project_id, .. } => project_id,
        }
    }
    pub fn request_id(&self) -> &str {
        match &self.wire {
            WireResponse::Catalog { request_id, .. }
            | WireResponse::Preview { request_id, .. }
            | WireResponse::Text { request_id, .. } => request_id,
        }
    }
    pub fn review_digest(&self) -> &str {
        match &self.wire {
            WireResponse::Catalog { review_digest, .. }
            | WireResponse::Preview { review_digest, .. }
            | WireResponse::Text { review_digest, .. } => review_digest,
        }
    }
    pub fn catalog_status(&self) -> Option<RelayCatalogStatus> {
        match &self.wire {
            WireResponse::Catalog { status, .. } => Some(*status),
            _ => None,
        }
    }
    pub fn catalog_completeness(&self) -> Option<RelayCatalogCompleteness> {
        match &self.wire {
            WireResponse::Catalog { completeness, .. } => Some(*completeness),
            _ => None,
        }
    }
    pub fn preview_status(&self) -> Option<RelayPreviewStatus> {
        match &self.wire {
            WireResponse::Preview { status, .. } => Some(*status),
            _ => None,
        }
    }
    pub fn mock_text_status(&self) -> Option<RelayMockTextStatus> {
        match &self.wire {
            WireResponse::Text { status, .. } => Some(*status),
            _ => None,
        }
    }
    pub fn mock_usage(&self) -> Option<&RelayMockUsage> {
        match &self.wire {
            WireResponse::Text { mock_usage, .. } => mock_usage.as_ref(),
            _ => None,
        }
    }
    /// Compare untrusted response metadata to a retained preview. This is
    /// equality and bounds only, not authenticity or server consent.
    pub fn matches_preview(&self, preview: &RelayTextPreview) -> bool {
        matches!(
            self.wire,
            WireResponse::Preview { .. } | WireResponse::Text { .. }
        ) && self.project_id() == preview.project_id()
            && self.request_id() == preview.request_id()
            && self.review_digest() == preview.digest()
            && self
                .mock_usage()
                .is_none_or(|usage| usage.validate(preview.max_output_tokens()).is_ok())
    }
    fn validate(&self) -> Result<(), RelayProtocolError> {
        let version = match &self.wire {
            WireResponse::Catalog { version, .. }
            | WireResponse::Preview { version, .. }
            | WireResponse::Text { version, .. } => *version,
        };
        check_version(version)?;
        check_scope(self.project_id(), self.request_id())?;
        check_digest(self.review_digest())?;
        if let WireResponse::Catalog { .. } = &self.wire
            && catalog_review_digest(self.project_id(), self.request_id())? != self.review_digest()
        {
            return Err(RelayProtocolError::ReviewMismatch);
        }
        if let Some(usage) = self.mock_usage() {
            if !matches!(
                self.mock_text_status(),
                Some(RelayMockTextStatus::MockCompleted | RelayMockTextStatus::MockIncomplete)
            ) {
                return Err(RelayProtocolError::InvalidValue);
            }
            usage.validate(MAX_RELAY_OUTPUT_TOKENS)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PROJECT: &str = "project-1";
    const REQUEST: &str = "1234567890abcdef1234567890abcdef";
    const PROMPT: &str = "Exact Résumé 🍃\r\n\t \"quoted\"";
    fn preview() -> RelayTextPreview {
        RelayTextPreview::new(PROJECT, REQUEST, "fixture-model", PROMPT, 32).unwrap()
    }
    #[test]
    fn exact_preview_roundtrip_and_domain_binding() {
        let original = preview();
        let digest = original.digest().to_owned();
        let wire = RelayRequest::TextPreview(original).encode().unwrap();
        let parsed = RelayRequest::parse(&wire).unwrap();
        assert_eq!(parsed.operation(), RelayOperation::Text);
        let RelayRequest::TextPreview(parsed) = parsed else {
            panic!("wrong operation")
        };
        assert_eq!(parsed.prompt(), PROMPT);
        assert_eq!(parsed.digest(), digest);
        for changed in [
            RelayTextPreview::new("other", REQUEST, "fixture-model", PROMPT, 32).unwrap(),
            RelayTextPreview::new(
                PROJECT,
                "2234567890abcdef1234567890abcdef",
                "fixture-model",
                PROMPT,
                32,
            )
            .unwrap(),
            RelayTextPreview::new(PROJECT, REQUEST, "other-model", PROMPT, 32).unwrap(),
            RelayTextPreview::new(
                PROJECT,
                REQUEST,
                "fixture-model",
                &PROMPT.replace("\r\n", "\n"),
                32,
            )
            .unwrap(),
            RelayTextPreview::new(PROJECT, REQUEST, "fixture-model", PROMPT, 33).unwrap(),
        ] {
            let confirm = RelayTextConfirmation::new(PROJECT, REQUEST, &digest).unwrap();
            assert!(!confirm.matches_preview(&changed));
        }
        let confirm = RelayTextConfirmation::new(PROJECT, REQUEST, &digest).unwrap();
        assert!(confirm.matches_preview(&parsed));
        let wire = RelayRequest::TextConfirm(confirm).encode().unwrap();
        let RelayRequest::TextConfirm(parsed_confirm) = RelayRequest::parse(&wire).unwrap() else {
            panic!("wrong operation")
        };
        assert!(parsed_confirm.matches_preview(&parsed));
        assert_ne!(catalog_review_digest(PROJECT, REQUEST).unwrap(), digest);
    }

    #[test]
    fn strict_wire_rejects_unknown_duplicate_and_authority_fields() {
        let good = format!(
            r#"{{"version":1,"operation":"text_preview","project_id":"{PROJECT}","request_id":"{REQUEST}","model":"fixture-model","prompt":"hello","max_output_tokens":32}}"#
        );
        assert!(RelayRequest::parse(good.as_bytes()).is_ok());
        for bad in [
            good.replace("\"version\":1", "\"version\":2"),
            good.replace("\"version\":1", "\"version\":1,\"version\":1"),
            good.replace(
                "\"operation\":\"text_preview\"",
                "\"operation\":\"text_preview\",\"operation\":\"text_preview\"",
            ),
            good.replace(
                "\"prompt\":\"hello\"",
                "\"prompt\":\"hello\",\"prompt\":\"other\"",
            ),
            good.replace(
                "\"prompt\":\"hello\"",
                "\"prompt\":\"hello\",\"approved\":true",
            ),
            good.replace("\"prompt\":\"hello\"", "\"prompt\":\"hello\",\"tools\":[]"),
            good.replace(
                "\"prompt\":\"hello\"",
                "\"prompt\":\"hello\",\"context\":{}",
            ),
            good.replace("\"prompt\":\"hello\"", "\"prompt\":null"),
            good.replace("32}", "32.0}"),
            format!("{good} true"),
        ] {
            assert!(RelayRequest::parse(bad.as_bytes()).is_err());
        }
        let digest = preview().digest().to_owned();
        let forged = format!(
            r#"{{"version":1,"operation":"text_confirm","project_id":"{PROJECT}","request_id":"{REQUEST}","review_digest":"{digest}","consent":true}}"#
        );
        assert!(RelayRequest::parse(forged.as_bytes()).is_err());
        assert_eq!(
            RelayRequest::parse(&vec![0; MAX_RELAY_WIRE_BYTES + 1]).err(),
            Some(RelayProtocolError::TooLarge)
        );
    }

    #[test]
    fn scope_input_and_token_shape_limits_are_explicit() {
        for project in ["", "../project", "https://fixture.invalid", "ghp_fixture"] {
            assert!(RelayCatalogRequest::new(project, REQUEST).is_err());
        }
        for request in [
            "123",
            "00000000000000000000000000000000",
            "1234567890ABCDEF1234567890ABCDEF",
        ] {
            assert!(RelayCatalogRequest::new(PROJECT, request).is_err());
        }
        for prompt in [
            " ",
            "bad\0text",
            "sk-fixture",
            "github_pat_fixture",
            "Authorization: Bearer token-fixture",
            "xoxb-fixture",
            "AIzaFixture",
        ] {
            assert!(RelayTextPreview::new(PROJECT, REQUEST, "fixture-model", prompt, 32).is_err());
        }
        for cap in [0, 15, 513] {
            assert!(RelayTextPreview::new(PROJECT, REQUEST, "fixture-model", PROMPT, cap).is_err());
        }
        assert!(
            RelayTextPreview::new(PROJECT, REQUEST, "fixture-model", &"é".repeat(2049), 32)
                .is_err()
        );
        let maximum = RelayTextPreview::new(
            PROJECT,
            REQUEST,
            "fixture-model",
            &"\t".repeat(4096).replace("\t", "x"),
            512,
        )
        .unwrap();
        assert!(RelayRequest::TextPreview(maximum).encode().unwrap().len() <= MAX_RELAY_WIRE_BYTES);
    }

    #[test]
    fn standalone_mock_usage_cannot_be_deserialized_with_inconsistent_counts() {
        assert!(
            serde_json::from_str::<RelayMockUsage>(
                r#"{"input_tokens":12,"output_tokens":3,"total_tokens":999}"#
            )
            .is_err()
        );
    }

    #[test]
    fn metadata_responses_are_mock_only_and_no_text_or_authority_fields() {
        let preview = preview();
        let catalog = RelayCatalogRequest::new(PROJECT, REQUEST).unwrap();
        let response =
            RelayResponse::parse(&RelayResponse::mock_catalog(&catalog).encode().unwrap()).unwrap();
        assert_eq!(
            response.catalog_status(),
            Some(RelayCatalogStatus::MockOnly)
        );
        assert_eq!(
            response.catalog_completeness(),
            Some(RelayCatalogCompleteness::Unknown)
        );
        assert_eq!(response.review_digest(), catalog.digest());
        let response = RelayResponse::text_preview(&preview);
        let wire = response.encode().unwrap();
        let text = std::str::from_utf8(&wire).unwrap();
        assert!(!text.contains("prompt") && !text.contains("fixture-model"));
        assert_eq!(
            RelayResponse::parse(&wire).unwrap().preview_status(),
            Some(RelayPreviewStatus::PreviewOnly)
        );
        let confirm = RelayTextConfirmation::new(PROJECT, REQUEST, preview.digest()).unwrap();
        let usage = RelayMockUsage::new(12, 3, 15).unwrap();
        let response = RelayResponse::mock_text_result(
            &preview,
            &confirm,
            RelayMockTextStatus::MockCompleted,
            Some(usage),
        )
        .unwrap();
        let wire = response.encode().unwrap();
        let result = RelayResponse::parse(&wire).unwrap();
        assert_eq!(
            result.mock_text_status(),
            Some(RelayMockTextStatus::MockCompleted)
        );
        assert_eq!(result.mock_usage().unwrap().total_tokens(), 15);
        assert!(result.matches_preview(&preview));
        let mut forged: serde_json::Value = serde_json::from_slice(&wire).unwrap();
        forged["mock_usage"] =
            serde_json::json!({"input_tokens":12,"output_tokens":33,"total_tokens":45});
        let parsed = RelayResponse::parse(&serde_json::to_vec(&forged).unwrap()).unwrap();
        // Wire-level usage is bounded to protocol max; only retained exact
        // preview can enforce this specific lower cap and digest.
        assert!(!parsed.matches_preview(&preview));
        assert!(
            RelayResponse::mock_text_result(
                &preview,
                &confirm,
                RelayMockTextStatus::MockUnknown,
                Some(usage)
            )
            .is_err()
        );
        assert!(RelayMockUsage::new(12, 3, 999).is_err());
        for field in [
            "\"text\":\"private output\"",
            "\"connected\":true",
            "\"usage\":{}",
            "\"authority\":true",
        ] {
            let mut bad = String::from_utf8(wire.clone()).unwrap();
            bad.pop();
            bad.push(',');
            bad.push_str(field);
            bad.push('}');
            assert!(RelayResponse::parse(bad.as_bytes()).is_err());
        }
    }
}
