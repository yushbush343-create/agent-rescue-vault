//! Synthetic local enrollment and catalog fixture; no credential output.
use crate::{OperatorTlsRelay, ServeOutcome};
use rescue_core::{
    relay_enrollment_journal::EnrollmentObservation, relay_https_client::RelayEnrollmentConfig,
    relay_pairing_protocol::PairingCode, relay_protocol::RelayCatalogStatus,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::{path::Path, time::Duration};

const PROJECT: &str = "fixture-project";
const PAIR_ID: &str = "11111111111111111111111111111111";
const CATALOG_ID: &str = "22222222222222222222222222222222";
const TTL: Duration = Duration::from_secs(30);
const FAILED: &str = "Local TLS pairing fixture failed";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperatorMockSummary {
    pub pairing_responses: usize,
    pub catalog_responses: usize,
    pub denied_requests: usize,
    pub observed_enrollment_actions: usize,
}

pub fn exercise_operator_tls_fixture(
    root: &Path,
    ca: &[u8],
    certificate: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
) -> Result<OperatorMockSummary, &'static str> {
    let server = OperatorTlsRelay::bind(root, ca, vec![certificate], key).map_err(|_| FAILED)?;
    let addr = server.local_addr().map_err(|_| FAILED)?;
    // The fixture owner independently reviewed this exact endpoint/CA/project.
    let config = || {
        RelayEnrollmentConfig::prepare(addr, "127.0.0.1", ca, PROJECT)
            .map_err(|_| FAILED)?
            .review(server.endpoint_digest(), PROJECT)
            .map_err(|_| FAILED)
    };
    let (code, _) = server
        .issue_pairing(PROJECT, server.endpoint_digest(), TTL)
        .map_err(|_| FAILED)?
        .into_parts();
    let transfer = code.into_transfer();
    let pair = |raw: &str, request_id: &str| {
        let review = config()?
            .prepare_pairing(
                request_id,
                PairingCode::from_transfer(raw.to_owned()).map_err(|_| FAILED)?,
                TTL,
            )
            .map_err(|_| FAILED)?;
        let digest = review.digest().to_owned();
        review.confirm(&digest).map_err(|_| FAILED)
    };
    let (session, delivery) = std::thread::scope(|scope| {
        let peer = scope.spawn(|| server.serve_once());
        let client = pair(transfer.as_str(), PAIR_ID)?.send().map_err(|_| FAILED);
        let outcome = peer.join().map_err(|_| FAILED)?.map_err(|_| FAILED)?;
        if outcome.outcome() != ServeOutcome::Handled {
            return Err(FAILED);
        }
        Ok((client?, outcome.into_revocation().ok_or(FAILED)?))
    })?;
    let review = session
        .review_catalog(CATALOG_ID, TTL)
        .map_err(|_| FAILED)?;
    let digest = review.digest().to_owned();
    let catalog = review.confirm(&digest).map_err(|_| FAILED)?;
    let observation = std::thread::scope(|scope| {
        let peer = scope.spawn(|| server.serve_once());
        let client = catalog.send().map_err(|_| FAILED);
        let result = peer.join().map_err(|_| FAILED)?.map_err(|_| FAILED)?;
        if result.outcome() != ServeOutcome::Handled || result.into_revocation().is_some() {
            return Err(FAILED);
        }
        client
    })?;
    if observation.catalog_status() != Some(RelayCatalogStatus::MockOnly) {
        return Err(FAILED);
    }
    // Even with a fresh local review the same pairing code is already spent.
    std::thread::scope(|scope| {
        let peer = scope.spawn(|| server.serve_once());
        let client = pair(transfer.as_str(), PAIR_ID)?.send();
        let result = peer.join().map_err(|_| FAILED)?.map_err(|_| FAILED)?;
        if client.is_ok()
            || result.outcome() != ServeOutcome::Rejected
            || result.into_revocation().is_some()
        {
            return Err(FAILED);
        }
        Ok(())
    })?;
    server.revoke_session(delivery).map_err(|_| FAILED)?;
    // A fresh valid pairing is revoked before its first catalog dispatch.
    let (fresh, _) = server
        .issue_pairing(PROJECT, server.endpoint_digest(), TTL)
        .map_err(|_| FAILED)?
        .into_parts();
    let fresh = fresh.into_transfer();
    let (session, handle) = std::thread::scope(|scope| {
        let peer = scope.spawn(|| server.serve_once());
        let client = pair(fresh.as_str(), "33333333333333333333333333333333")?
            .send()
            .map_err(|_| FAILED);
        let result = peer.join().map_err(|_| FAILED)?.map_err(|_| FAILED)?;
        if result.outcome() != ServeOutcome::Handled {
            return Err(FAILED);
        }
        Ok((client?, result.into_revocation().ok_or(FAILED)?))
    })?;
    server.revoke_session(handle).map_err(|_| FAILED)?;
    let review = session
        .review_catalog("44444444444444444444444444444444", TTL)
        .map_err(|_| FAILED)?;
    let digest = review.digest().to_owned();
    let catalog = review.confirm(&digest).map_err(|_| FAILED)?;
    std::thread::scope(|scope| {
        let peer = scope.spawn(|| server.serve_once());
        let client = catalog.send();
        let result = peer.join().map_err(|_| FAILED)?.map_err(|_| FAILED)?;
        if client.is_ok() || result.outcome() != ServeOutcome::Rejected {
            return Err(FAILED);
        }
        Ok(())
    })?;
    let history = server.enrollment_history().map_err(|_| FAILED)?;
    let observed = history
        .iter()
        .filter(|r| r.observation() == EnrollmentObservation::LocalActionObserved)
        .count();
    if history.len() != 6 || observed != 6 {
        return Err(FAILED);
    }
    Ok(OperatorMockSummary {
        pairing_responses: 2,
        catalog_responses: 1,
        denied_requests: 2,
        observed_enrollment_actions: observed,
    })
}
