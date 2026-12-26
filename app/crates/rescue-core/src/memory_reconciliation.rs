//! Read-only reconciliation review of explicitly selected private project copies.
//! A caller-entered vault label and matching relative paths do not establish
//! actual shared vault origin, Git ancestry, or live source status.
use crate::{
    RescueError, Result,
    memory_library::{ContextLibraryIdentity, MemoryLibrary, validate_source_path},
    note_reconciliation::{
        NoteIdentity, NoteVersion, ReconciliationKind, ReconciliationPlan, plan,
    },
};
#[derive(Clone, PartialEq, Eq)]
pub enum PrivateObservation {
    Copy(u64),
    /// Caller explicitly observed absence. A missing file or unknown state is
    /// never represented as absence automatically.
    KnownAbsent(String),
}
struct ResolvedObservation {
    revision: String,
    body: Option<String>,
}
pub struct PrivateReconciliationReview {
    library_identity: ContextLibraryIdentity,
    project_id: String,
    vault_label: String,
    path: String,
    observations: [PrivateObservation; 3],
    plan: ReconciliationPlan,
}
fn resolve(
    library: &MemoryLibrary,
    project_id: &str,
    path: &str,
    observations: &[PrivateObservation; 3],
) -> Result<(ContextLibraryIdentity, [ResolvedObservation; 3])> {
    crate::validate_id(project_id)?;
    validate_source_path(path)?;
    let ids = observations
        .iter()
        .filter_map(|v| match v {
            PrivateObservation::Copy(id) => Some(*id),
            PrivateObservation::KnownAbsent(_) => None,
        })
        .collect::<Vec<_>>();
    let (identity, notes) = library.context_notes(project_id, &ids)?;
    let mut resolved = Vec::with_capacity(3);
    for observation in observations {
        match observation {
            PrivateObservation::Copy(id) => {
                let note = notes
                    .iter()
                    .find(|n| n.id == *id)
                    .ok_or(RescueError::Invalid("selected copy unavailable"))?;
                if note.source_path.as_deref() != Some(path) {
                    return Err(RescueError::Invalid(
                        "selected copy does not have the exact relative path label",
                    ));
                }
                // Bind metadata and body privately, not only the note ID.
                let encoded = serde_json::to_vec(note)?;
                let hash = blake3::hash(&encoded).to_hex();
                resolved.push(ResolvedObservation {
                    revision: format!("copy:{id}:{hash}"),
                    body: Some(note.body.clone()),
                });
            }
            PrivateObservation::KnownAbsent(revision) => {
                if revision.is_empty() || revision.len() > 120 {
                    return Err(RescueError::Invalid("explicit absence observation label"));
                }
                resolved.push(ResolvedObservation {
                    revision: format!("absent:{revision}"),
                    body: None,
                });
            }
        }
    }
    let resolved: [ResolvedObservation; 3] = resolved
        .try_into()
        .map_err(|_| RescueError::Invalid("three observations required"))?;
    Ok((identity, resolved))
}
fn versions<'a>(
    vault: &'a str,
    path: &'a str,
    observations: &'a [ResolvedObservation; 3],
) -> [NoteVersion<'a>; 3] {
    std::array::from_fn(|index| NoteVersion {
        identity: NoteIdentity {
            vault_id: vault,
            path,
        },
        revision: &observations[index].revision,
        content: observations[index].body.as_ref().map(|s| s.as_bytes()),
    })
}
impl PrivateReconciliationReview {
    pub fn prepare(
        library: &MemoryLibrary,
        project_id: &str,
        vault_label: &str,
        path: &str,
        observations: [PrivateObservation; 3],
    ) -> Result<Self> {
        crate::validate_id(vault_label)?;
        let (library_identity, resolved) = resolve(library, project_id, path, &observations)?;
        let v = versions(vault_label, path, &resolved);
        let plan = plan(&v[0], &v[1], &v[2])?;
        Ok(Self {
            library_identity,
            project_id: project_id.to_owned(),
            vault_label: vault_label.to_owned(),
            path: path.to_owned(),
            observations,
            plan,
        })
    }
    pub fn kind(&self) -> ReconciliationKind {
        self.plan.kind()
    }
    pub fn verify_current(&self, library: &MemoryLibrary) -> Result<()> {
        let (identity, resolved) =
            resolve(library, &self.project_id, &self.path, &self.observations)?;
        if identity != self.library_identity {
            return Err(RescueError::Invalid("private memory root changed"));
        }
        let v = versions(&self.vault_label, &self.path, &resolved);
        self.plan.verify_current(&v[0], &v[1], &v[2])
    }
}
