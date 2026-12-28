//! Consuming reviews for explicitly requested local simulated mutations.
//!
//! These are not execution leases, identities, or grants. A review borrows one
//! trusted app-private store and holds the exact project snapshot. Every edit
//! invalidates the review, even one unrelated to the selected task. The existing
//! SQLite compare-and-swap and stopped handoff transaction remain authoritative.
//! No provider, remote agent, or external task is contacted by this module.

use crate::{
    Project, RescueError, Result,
    database::{DatabaseStore, HandoffReceipt},
    recovery::RecoveryPackage,
    simulation, validate_id,
};

fn load_revision(store: &DatabaseStore, project: &str, expected: u64) -> Result<Project> {
    let loaded = store.load(project)?;
    if loaded.revision() != expected {
        return Err(RescueError::Conflict {
            expected: Some(expected),
            actual: Some(loaded.revision()),
        });
    }
    Ok(loaded)
}

fn reload_exact(store: &DatabaseStore, reviewed: &Project) -> Result<Project> {
    let loaded = load_revision(store, reviewed.id(), reviewed.revision())?;
    if loaded != *reviewed {
        return Err(RescueError::Invalid("reviewed local project changed"));
    }
    Ok(loaded)
}

/// Review an existing running local simulation at one exact persisted revision.
/// This type cannot be deserialized, cloned, or redirected to another store;
/// completion consumes it. Merely reviewing does not change task state.
pub struct ReviewedLocalClaim<'a> {
    store: &'a DatabaseStore,
    snapshot: Project,
    task: String,
    owner: String,
}

impl<'a> ReviewedLocalClaim<'a> {
    pub fn review(
        store: &'a DatabaseStore,
        project: &str,
        task: &str,
        owner: &str,
        expected_revision: u64,
    ) -> Result<Self> {
        validate_id(project)?;
        validate_id(task)?;
        validate_id(owner)?;
        let snapshot = load_revision(store, project, expected_revision)?;
        // Validate assignment, running state and simulated Working status on a
        // disposable candidate. Never substitute a caller-reported agent state.
        let mut candidate = snapshot.clone();
        simulation::complete(&mut candidate, task, owner)?;
        Ok(Self {
            store,
            snapshot,
            task: task.into(),
            owner: owner.into(),
        })
    }

    /// Complete the same local simulated assignment if its exact project
    /// snapshot is still current. Concurrent saves lose the store's CAS.
    /// This never dispatches a task or accepts an external execution result.
    pub fn complete(self) -> Result<Project> {
        let mut current = reload_exact(self.store, &self.snapshot)?;
        simulation::complete(&mut current, &self.task, &self.owner)?;
        self.store.save(&current, Some(self.snapshot.revision()))
    }
}

/// Review one exact stored recovery checkpoint for a stopped local simulation
/// and a specific destination agent. The context is taken from the immutable
/// checkpoint, never from a mutable caller string at dispatch time.
pub struct ReviewedLocalHandoff<'a> {
    store: &'a DatabaseStore,
    snapshot: Project,
    task: String,
    from: String,
    to: String,
    package: RecoveryPackage,
}

impl<'a> ReviewedLocalHandoff<'a> {
    pub fn review(
        store: &'a DatabaseStore,
        project: &str,
        task: &str,
        from: &str,
        to: &str,
        expected_revision: u64,
        checkpoint_checksum: &str,
    ) -> Result<Self> {
        validate_id(project)?;
        validate_id(task)?;
        validate_id(from)?;
        validate_id(to)?;
        if checkpoint_checksum.len() != 64
            || !checkpoint_checksum
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(RescueError::Invalid("recovery checksum"));
        }
        let snapshot = load_revision(store, project, expected_revision)?;
        let package = store.recovery_checkpoint(project, task, expected_revision)?;
        package.validate_against(&snapshot)?;
        if package.checksum() != checkpoint_checksum {
            return Err(RescueError::Invalid("reviewed recovery checkpoint changed"));
        }
        // A disconnect or an agent label never proves that execution stopped.
        // The existing local simulation API checks Interrupted/Recovering,
        // current owner, and available simulated destination.
        let mut candidate = snapshot.clone();
        simulation::reassign(&mut candidate, task, from, to)?;
        Ok(Self {
            store,
            snapshot,
            task: task.into(),
            from: from.into(),
            to: to.into(),
            package,
        })
    }

    /// Perform only the previously reviewed stopped handoff, including the
    /// exact stored checkpoint context. Ownership is transferred but the task
    /// remains interrupted; resumption is a separate explicit operation.
    pub fn handoff(self) -> Result<(Project, HandoffReceipt)> {
        let current = reload_exact(self.store, &self.snapshot)?;
        let checkpoint = self.store.recovery_checkpoint(
            self.snapshot.id(),
            &self.task,
            self.snapshot.revision(),
        )?;
        checkpoint.validate_against(&current)?;
        if checkpoint != self.package {
            return Err(RescueError::Invalid("reviewed recovery checkpoint changed"));
        }
        self.store.handoff_simulated(
            self.snapshot.id(),
            &self.task,
            &self.from,
            &self.to,
            self.snapshot.revision(),
            self.package.context().clone(),
        )
    }
}
