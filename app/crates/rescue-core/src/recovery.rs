//! Portable, non-executing recovery context for one interrupted task.
//! Packages are integrity checked, not authenticated. Import never restores files,
//! executes text, assigns agents, or grants a distributed lease. Use trusted,
//! app-private storage and omit secrets from all caller-supplied text.
use super::{Project, RescueError, Result, TaskState, validate_id, validate_title};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const RECOVERY_SCHEMA: u32 = 1;
pub const MAX_PACKAGE_BYTES: usize = 128 * 1024;
const MAX_TEXT_BYTES: usize = 4096;
const MAX_ITEMS: usize = 32;

/// A content reference, not a filename, executable command or network URL.
/// The digest describes claimed content; this module never fetches or verifies
/// referenced bytes. Callers must check them independently before use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub id: String,
    /// Lowercase hexadecimal BLAKE3 digest of the expected bytes.
    pub digest: String,
}

/// Descriptive, caller-supplied context; importing this text does not authorize
/// any action. Do not include credentials or private reasoning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryContext {
    pub summary: String,
    pub next_action: String,
    pub remaining_work: Vec<String>,
    pub attempted_solutions: Vec<String>,
    pub evidence: Vec<Reference>,
    pub artifacts: Vec<Reference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecoveryBody {
    schema: u32,
    project_id: String,
    project_revision: u64,
    project_digest: String,
    task_id: String,
    task_title: String,
    assignee: Option<String>,
    status: TaskState,
    context: RecoveryContext,
}

/// Immutable recovery package. It binds descriptive context to a project
/// snapshot, but does not prove authorship, verify external references, or
/// confer permission to resume. Check with a freshly loaded local project
/// under the normal revision guard before an authorized handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryPackage {
    body: RecoveryBody,
    checksum: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPackage {
    body: RecoveryBody,
    checksum: String,
}

fn digest<T: Serialize>(value: &T) -> Result<String> {
    Ok(blake3::hash(&serde_json::to_vec(value)?)
        .to_hex()
        .to_string())
}

fn validate_digest(value: &str) -> Result<()> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(RescueError::Invalid("recovery digest"));
    }
    Ok(())
}

fn validate_text(value: &str) -> Result<()> {
    if value.trim().is_empty()
        || value.len() > MAX_TEXT_BYTES
        || value
            .chars()
            .any(|c| c.is_control() && c != '\t' && c != '\n')
    {
        return Err(RescueError::Invalid("recovery text"));
    }
    Ok(())
}

impl RecoveryContext {
    fn validate(&self) -> Result<()> {
        validate_text(&self.summary)?;
        validate_text(&self.next_action)?;
        for items in [&self.remaining_work, &self.attempted_solutions] {
            if items.len() > MAX_ITEMS {
                return Err(RescueError::Invalid("recovery context item limit"));
            }
            for item in items {
                validate_text(item)?;
            }
        }
        for items in [&self.evidence, &self.artifacts] {
            if items.len() > MAX_ITEMS {
                return Err(RescueError::Invalid("recovery reference limit"));
            }
            let mut seen = HashSet::new();
            for item in items {
                validate_id(&item.id)?;
                validate_digest(&item.digest)?;
                if !seen.insert(&item.id) {
                    return Err(RescueError::Invalid("duplicate recovery reference"));
                }
            }
        }
        Ok(())
    }
}

impl RecoveryBody {
    fn validate(&self) -> Result<()> {
        if self.schema != RECOVERY_SCHEMA
            || self.project_revision == 0
            || self.status != TaskState::Interrupted
        {
            return Err(RescueError::Invalid("recovery schema, revision or state"));
        }
        validate_id(&self.project_id)?;
        validate_digest(&self.project_digest)?;
        validate_id(&self.task_id)?;
        validate_title(&self.task_title)?;
        if let Some(assignee) = &self.assignee {
            validate_id(assignee)?;
        }
        self.context.validate()
    }
}

impl RecoveryPackage {
    /// Create from the interrupted task's saved project snapshot. Caller must
    /// obtain the current snapshot from Store after ensuring execution stopped.
    pub fn create(project: &Project, task_id: &str, context: RecoveryContext) -> Result<Self> {
        project.validate()?;
        let task = project
            .tasks()
            .iter()
            .find(|task| task.id() == task_id)
            .ok_or(RescueError::Invalid("unknown recovery task"))?;
        let body = RecoveryBody {
            schema: RECOVERY_SCHEMA,
            project_id: project.id().into(),
            project_revision: project.revision(),
            project_digest: digest(project)?,
            task_id: task.id().into(),
            task_title: task.title().into(),
            assignee: project.agents().assignee(task_id).map(str::to_owned),
            status: task.state(),
            context,
        };
        body.validate()?;
        let package = Self {
            checksum: digest(&body)?,
            body,
        };
        package.to_json()?;
        Ok(package)
    }

    pub fn project_id(&self) -> &str {
        &self.body.project_id
    }
    pub fn project_revision(&self) -> u64 {
        self.body.project_revision
    }
    pub fn task_id(&self) -> &str {
        &self.body.task_id
    }
    pub fn task_title(&self) -> &str {
        &self.body.task_title
    }
    pub fn assignee(&self) -> Option<&str> {
        self.body.assignee.as_deref()
    }
    pub fn status(&self) -> TaskState {
        self.body.status
    }
    pub fn context(&self) -> &RecoveryContext {
        &self.body.context
    }
    pub fn checksum(&self) -> &str {
        &self.checksum
    }

    fn validate(&self) -> Result<()> {
        self.body.validate()?;
        validate_digest(&self.checksum)?;
        if digest(&self.body)? != self.checksum {
            return Err(RescueError::Integrity);
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() > MAX_PACKAGE_BYTES {
            return Err(RescueError::Invalid("recovery package size"));
        }
        Ok(bytes)
    }

    /// Parse untrusted package data with a fixed byte bound. The unkeyed
    /// checksum detects accidental corruption only; an attacker can recompute
    /// it. This never reads external files or changes project state.
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_PACKAGE_BYTES {
            return Err(RescueError::Invalid("recovery package size"));
        }
        let raw: RawPackage = serde_json::from_slice(bytes)?;
        let package = Self {
            body: raw.body,
            checksum: raw.checksum,
        };
        package.validate()?;
        Ok(package)
    }

    /// Requires the exact source snapshot. A package becomes stale after any
    /// project edit (including an authorized handoff), but stays readable as
    /// history via from_json. This is not a distributed lock or lease.
    pub fn validate_against(&self, project: &Project) -> Result<()> {
        self.validate()?;
        project.validate()?;
        if project.id() != self.project_id() {
            return Err(RescueError::Invalid("recovery project identity"));
        }
        if project.revision() != self.project_revision() {
            return Err(RescueError::Conflict {
                expected: Some(self.project_revision()),
                actual: Some(project.revision()),
            });
        }
        if digest(project)? != self.body.project_digest {
            return Err(RescueError::Invalid("recovery snapshot changed"));
        }
        let task = project
            .tasks()
            .iter()
            .find(|task| task.id() == self.task_id())
            .ok_or(RescueError::Invalid("unknown recovery task"))?;
        if task.title() != self.task_title()
            || task.state() != self.status()
            || project.agents().assignee(task.id()) != self.assignee()
        {
            return Err(RescueError::Invalid("recovery task mismatch"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Store,
        agents::{AgentKind, AgentRole},
    };

    fn fixture() -> Project {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut p = Project::new("p", "Project").unwrap();
        p.add_task("t", "Task").unwrap();
        p.register_agent("a", "Alice", AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
        p.assign("t", "a").unwrap();
        p.transition("t", TaskState::Running).unwrap();
        p.transition("t", TaskState::Interrupted).unwrap();
        store.save(&p, None).unwrap()
    }

    fn context() -> RecoveryContext {
        RecoveryContext {
            summary: "Stopped after a failing test".into(),
            next_action: "Review the recorded failure".into(),
            remaining_work: vec!["Fix the regression".into()],
            attempted_solutions: vec!["Reproduced with fixture".into()],
            evidence: vec![Reference {
                id: "test-log".into(),
                digest: "a".repeat(64),
            }],
            artifacts: vec![],
        }
    }

    #[test]
    fn round_trip_is_scoped_and_non_executing() {
        let p = fixture();
        let package = RecoveryPackage::create(&p, "t", context()).unwrap();
        let bytes = package.to_json().unwrap();
        let restored = RecoveryPackage::from_json(&bytes).unwrap();
        assert_eq!(restored, package);
        assert_eq!(restored.project_id(), "p");
        assert_eq!(restored.task_id(), "t");
        assert_eq!(restored.assignee(), Some("a"));
        assert_eq!(restored.status(), TaskState::Interrupted);
        assert_eq!(restored.project_revision(), 1);
        restored.validate_against(&p).unwrap();
        assert_eq!(p.tasks()[0].state(), TaskState::Interrupted);
        let mut edited = p.clone();
        edited.add_task("other", "Other").unwrap();
        assert!(restored.validate_against(&edited).is_err());
        let mut other = p.clone();
        other.id = "other".into();
        assert!(restored.validate_against(&other).is_err());
        let mut newer = p.clone();
        newer.revision += 1;
        assert!(matches!(
            restored.validate_against(&newer),
            Err(RescueError::Conflict { .. })
        ));
    }

    #[test]
    fn rejects_invalid_states_and_context() {
        let mut p = fixture();
        p.revision = 0;
        assert!(RecoveryPackage::create(&p, "t", context()).is_err());
        p.revision = 1;
        assert!(RecoveryPackage::create(&p, "unknown", context()).is_err());
        let mut bad = context();
        bad.summary = "a".repeat(MAX_TEXT_BYTES + 1);
        assert!(RecoveryPackage::create(&p, "t", bad).is_err());
        let mut bad = context();
        bad.artifacts.push(Reference {
            id: "../../secret".into(),
            digest: "a".repeat(64),
        });
        assert!(RecoveryPackage::create(&p, "t", bad).is_err());
        let mut bad = context();
        bad.evidence.push(bad.evidence[0].clone());
        assert!(RecoveryPackage::create(&p, "t", bad).is_err());
        p.transition("t", TaskState::Running).unwrap();
        assert!(RecoveryPackage::create(&p, "t", context()).is_err());
    }

    #[test]
    fn rejects_forged_metadata_and_aggregate_overflow() {
        let p = fixture();
        let mut forged = RecoveryPackage::create(&p, "t", context()).unwrap();
        forged.body.schema = 999;
        forged.checksum = digest(&forged.body).unwrap();
        let raw = serde_json::to_vec(&forged).unwrap();
        assert!(RecoveryPackage::from_json(&raw).is_err());

        forged.body.schema = RECOVERY_SCHEMA;
        forged.body.assignee = Some("other".into());
        forged.checksum = digest(&forged.body).unwrap();
        let raw = serde_json::to_vec(&forged).unwrap();
        let parsed = RecoveryPackage::from_json(&raw).unwrap();
        assert!(parsed.validate_against(&p).is_err());

        let mut large = context();
        large.remaining_work = vec!["r".repeat(MAX_TEXT_BYTES); MAX_ITEMS];
        assert!(RecoveryPackage::create(&p, "t", large).is_err());

        let mut bad = context();
        bad.evidence[0].digest = "A".repeat(64);
        assert!(RecoveryPackage::create(&p, "t", bad).is_err());
    }

    #[test]
    fn rejects_tampering_invalid_schema_and_oversized_json() {
        let p = fixture();
        let package = RecoveryPackage::create(&p, "t", context()).unwrap();
        let mut raw: serde_json::Value =
            serde_json::from_slice(&package.to_json().unwrap()).unwrap();
        raw["body"]["context"]["summary"] = "Changed".into();
        assert!(matches!(
            RecoveryPackage::from_json(&serde_json::to_vec(&raw).unwrap()),
            Err(RescueError::Integrity)
        ));
        raw["body"]["schema"] = 999.into();
        assert!(RecoveryPackage::from_json(&serde_json::to_vec(&raw).unwrap()).is_err());
        assert!(RecoveryPackage::from_json(&vec![b' '; MAX_PACKAGE_BYTES + 1]).is_err());
        raw["password"] = "not accepted".into();
        assert!(RecoveryPackage::from_json(&serde_json::to_vec(&raw).unwrap()).is_err());
    }
}
