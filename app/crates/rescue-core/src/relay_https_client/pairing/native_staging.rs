//! Portable native two-stage enrollment gate. No network, persistence,
//! provider credentials or self-certifying metadata. The platform must
//! obtain the expected endpoint digest independently from its trusted
//! operator, and supply its actual current workspace project.
use super::*;
use std::fmt::Write as _;

/// Immutable public metadata review, consumed by a separate secret-code
/// submission. Non-cloneable, ephemeral random stage digest and expiry.
/// Equality proves scope, not operator/channel provenance.
pub struct NativePairingStaging {
    reviewed: ReviewedRelayEnrollment,
    metadata: RelayEnrollmentMetadata,
    expires: Instant,
    digest: String,
}
impl NativePairingStaging {
    pub fn review(
        metadata: &[u8],
        expected_endpoint_digest: &str,
        current_project: &str,
        ttl: Duration,
    ) -> Result<Self, RelayClientError> {
        if ttl.is_zero() || ttl > MAX_CATALOG_REVIEW_TTL {
            return Err(RelayClientError::Expired);
        }
        let expires = Instant::now()
            .checked_add(ttl)
            .ok_or(RelayClientError::Expired)?;
        let metadata = RelayEnrollmentMetadata::parse(metadata)?;
        let reviewed = metadata
            .config()?
            .review(expected_endpoint_digest, current_project)?;
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(|_| RelayClientError::ReviewUnavailable)?;
        if nonce.iter().all(|b| *b == 0) {
            return Err(RelayClientError::ReviewUnavailable);
        }
        let mut hash = blake3::Hasher::new();
        hash.update(b"agent-rescue/native-pairing-metadata-review/v1\0");
        for field in [expected_endpoint_digest, current_project] {
            hash.update(&(field.len() as u64).to_le_bytes());
            hash.update(field.as_bytes());
        }
        hash.update(&nonce);
        hash.update(&ttl.as_nanos().to_le_bytes());
        let digest = hash.finalize().to_hex().to_string();
        if Instant::now() >= expires {
            return Err(RelayClientError::Expired);
        }
        Ok(Self {
            reviewed,
            metadata,
            expires,
            digest,
        })
    }
    pub fn endpoint(&self) -> &RelayEndpointReview {
        &self.reviewed.0.endpoint
    }
    pub fn project_id(&self) -> &str {
        &self.reviewed.0.project
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn remaining(&self) -> Duration {
        self.expires.saturating_duration_since(Instant::now())
    }
    /// Own the byte allocation; validation rejection and stale stage drop
    /// zeroize it. The native boundary must bound the JNI byte array before
    /// allocating/copying; no Java String is necessary.
    pub fn prepare_code(
        self,
        retained_stage_digest: &str,
        current_project: &str,
        code: Vec<u8>,
    ) -> Result<RelayPairingReview, RelayClientError> {
        let code = PairingCode::from_owned_bytes(code)
            .map_err(|_| RelayClientError::InvalidPairingCode)?;
        self.prepare_pairing(retained_stage_digest, current_project, code)
    }
    /// Consume exact independently reviewed stage and typed secret. Fresh
    /// random request ID, never caller authority. A changed project/token/
    /// expiry rejects without opening a socket. Separate pairing review and
    /// confirmation/send still required.
    pub fn prepare_pairing(
        self,
        retained_stage_digest: &str,
        current_project: &str,
        code: PairingCode,
    ) -> Result<RelayPairingReview, RelayClientError> {
        if self.digest != retained_stage_digest || self.project_id() != current_project {
            return Err(RelayClientError::ReviewMismatch);
        }
        if self.remaining().is_zero() {
            return Err(RelayClientError::Expired);
        }
        self.metadata.reject_pairing_code_echo(&code)?;
        code.rejects_metadata(&[
            &self.digest,
            current_project,
            self.endpoint().digest(),
            self.endpoint().ca_digest(),
            self.endpoint().server_name(),
            &self.endpoint().address().to_string(),
        ])
        .map_err(|_| RelayClientError::CredentialEcho)?;
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| RelayClientError::ReviewUnavailable)?;
        if bytes.iter().all(|b| *b == 0) {
            return Err(RelayClientError::ReviewUnavailable);
        }
        let mut request_id = String::with_capacity(32);
        for b in bytes {
            write!(&mut request_id, "{b:02x}").map_err(|_| RelayClientError::ReviewUnavailable)?;
        }
        let remaining = self.remaining();
        if remaining.is_zero() {
            return Err(RelayClientError::Expired);
        }
        let mut review = self
            .reviewed
            .prepare_pairing(&request_id, code, remaining)?;
        // Preparing the second review never refreshes the metadata deadline.
        review.expires = review.expires.min(self.expires);
        if review.remaining().is_zero() {
            return Err(RelayClientError::Expired);
        }
        Ok(review)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const CA: &[u8] = include_bytes!("../../../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
    fn fixture(project: &str) -> (Vec<u8>, String) {
        let address = "127.0.0.1:9".parse().unwrap();
        let metadata = RelayEnrollmentMetadata::new(address, "localhost", CA, project)
            .unwrap()
            .encode()
            .unwrap();
        let fingerprint = RelayEndpointReview::prepare(address, "localhost", CA)
            .unwrap()
            .digest()
            .to_owned();
        (metadata, fingerprint)
    }
    #[test]
    fn actual_encoded_certificate_hex_code_echo_denied_at_even_and_odd_offsets() {
        let (metadata, fingerprint) = fixture("project");
        let encoded = CA
            .iter()
            .take(18)
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        for offset in [0, 1] {
            let stage = NativePairingStaging::review(
                &metadata,
                &fingerprint,
                "project",
                Duration::from_secs(30),
            )
            .unwrap();
            let token = stage.digest().to_owned();
            let code = encoded.as_bytes()[offset..offset + 32].to_vec();
            assert!(matches!(
                stage.prepare_code(&token, "project", code),
                Err(RelayClientError::CredentialEcho)
            ));
        }
    }

    #[test]
    fn malformed_untrusted_metadata_never_echoes_credentials_in_errors() {
        let (metadata, fp) = fixture("project");
        let secret = "sk-synthetic-fixture-only";
        let base = std::str::from_utf8(&metadata).unwrap();
        let unknown = base.replacen("{", &format!("{{\"authorization\":\"{secret}\","), 1);
        let duplicate = base.replacen("{", "{\"version\":1,", 1);
        let escaped = base.replace("\"project\"", "\"pro\\u006aect\"");
        let mut invalid_utf8 = metadata.clone();
        invalid_utf8.push(0xff);
        for raw in [
            unknown.into_bytes(),
            duplicate.into_bytes(),
            escaped.into_bytes(),
            invalid_utf8,
        ] {
            let result =
                NativePairingStaging::review(&raw, &fp, "project", Duration::from_secs(30));
            let error = match result {
                Err(error) => error,
                Ok(_) => panic!("malformed enrollment accepted"),
            };
            assert!(!error.to_string().contains(secret));
        }
    }

    #[test]
    fn loopback_observes_no_connections_before_explicit_send() {
        use std::{io::ErrorKind, net::TcpListener};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let metadata = RelayEnrollmentMetadata::new(address, "localhost", CA, "project")
            .unwrap()
            .encode()
            .unwrap();
        let fp = RelayEndpointReview::prepare(address, "localhost", CA)
            .unwrap()
            .digest()
            .to_owned();
        let no_connection =
            || assert!(matches!(listener.accept(),Err(e) if e.kind()==ErrorKind::WouldBlock));
        let stage =
            NativePairingStaging::review(&metadata, &fp, "project", Duration::from_secs(30))
                .unwrap();
        no_connection();
        let token = stage.digest().to_owned();
        let review = stage
            .prepare_code(&token, "project", vec![b'a'; 32])
            .unwrap();
        no_connection();
        let approved = review.digest().to_owned();
        let authorized = review.confirm(&approved).unwrap();
        no_connection();
        assert!(authorized.cancellation().cancel());
        drop(authorized);
        no_connection();
    }

    #[test]
    fn strict_independent_stage_and_fresh_request_id_without_network() {
        let (metadata, fingerprint) = fixture("project");
        let make = || {
            NativePairingStaging::review(
                &metadata,
                &fingerprint,
                "project",
                Duration::from_secs(30),
            )
            .unwrap()
        };
        assert!(
            NativePairingStaging::review(
                &metadata,
                &"f".repeat(64),
                "project",
                Duration::from_secs(30)
            )
            .is_err()
        );
        assert!(
            NativePairingStaging::review(&metadata, &fingerprint, "other", Duration::from_secs(30))
                .is_err()
        );
        assert!(
            NativePairingStaging::review(&metadata, &fingerprint, "project", Duration::ZERO)
                .is_err()
        );
        assert!(
            NativePairingStaging::review(
                &vec![0; MAX_ENROLLMENT_METADATA_BYTES + 1],
                &fingerprint,
                "project",
                Duration::from_secs(30)
            )
            .is_err()
        );
        let a = make();
        let stale = a.digest().to_owned();
        let b = make();
        assert_ne!(a.digest(), b.digest());
        assert!(b.prepare_code(&stale, "project", vec![b'a'; 32]).is_err());
        let a_token = a.digest().to_owned();
        assert!(a.prepare_code(&a_token, "other", vec![b'a'; 32]).is_err());
        let a = make();
        let b = make();
        let at = a.digest().to_owned();
        let bt = b.digest().to_owned();
        let ar = a.prepare_code(&at, "project", vec![b'a'; 32]).unwrap();
        let br = b.prepare_code(&bt, "project", vec![b'a'; 32]).unwrap();
        assert_ne!(ar.request_id(), br.request_id());
        assert_eq!(ar.request_id().len(), 32);
        assert_eq!(ar.project_id(), "project");
        assert_eq!(ar.endpoint().digest(), fingerprint);
        assert!(ar.confirm("wrong").is_err()); // No network until separate approval.
    }
    #[test]
    fn strict_wire_metadata_and_digest_echo_are_denied() {
        let (metadata, fingerprint) = fixture("project");
        let mut wire: serde_json::Value = serde_json::from_slice(&metadata).unwrap();
        wire["pairing_code"] = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into();
        let invalid = serde_json::to_vec(&wire).unwrap();
        assert!(
            NativePairingStaging::review(
                &invalid,
                &fingerprint,
                "project",
                Duration::from_secs(30)
            )
            .is_err()
        );
        let stage = NativePairingStaging::review(
            &metadata,
            &fingerprint,
            "project",
            Duration::from_secs(30),
        )
        .unwrap();
        let token = stage.digest().to_owned();
        let code = token.as_bytes()[..32].to_vec();
        assert!(matches!(
            stage.prepare_code(&token, "project", code),
            Err(RelayClientError::CredentialEcho)
        ));
        let stage = NativePairingStaging::review(
            &metadata,
            &fingerprint,
            "project",
            Duration::from_secs(30),
        )
        .unwrap();
        let token = stage.digest().to_owned();
        let code = fingerprint.as_bytes()[..32].to_vec();
        assert!(matches!(
            stage.prepare_code(&token, "project", code),
            Err(RelayClientError::CredentialEcho)
        ));
        let code = "b".repeat(32);
        let name = format!("{code}.invalid");
        let address = "127.0.0.1:9".parse().unwrap();
        let metadata = RelayEnrollmentMetadata::new(address, &name, CA, "project")
            .unwrap()
            .encode()
            .unwrap();
        let fp = RelayEndpointReview::prepare(address, &name, CA)
            .unwrap()
            .digest()
            .to_owned();
        let stage =
            NativePairingStaging::review(&metadata, &fp, "project", Duration::from_secs(30))
                .unwrap();
        let token = stage.digest().to_owned();
        assert!(matches!(
            stage.prepare_code(&token, "project", code.into_bytes()),
            Err(RelayClientError::CredentialEcho)
        ));
    }
    #[test]
    fn code_echo_stage_and_expired_stage_never_prepare() {
        let code = "a".repeat(32);
        let project = format!("project-{code}");
        let (metadata, fingerprint) = fixture(&project);
        let stage = NativePairingStaging::review(
            &metadata,
            &fingerprint,
            &project,
            Duration::from_secs(30),
        )
        .unwrap();
        let token = stage.digest().to_owned();
        assert!(matches!(
            stage.prepare_code(&token, &project, code.into_bytes()),
            Err(RelayClientError::CredentialEcho)
        ));
        let (metadata, fingerprint) = fixture("project");
        let mut stage = NativePairingStaging::review(
            &metadata,
            &fingerprint,
            "project",
            Duration::from_secs(30),
        )
        .unwrap();
        let token = stage.digest().to_owned();
        stage.expires = Instant::now();
        assert!(matches!(
            stage.prepare_code(&token, "project", vec![b'a'; 32]),
            Err(RelayClientError::Expired)
        ));
    }
    #[test]
    fn byte_owner_rejects_malformed_and_oversized_without_secret_error() {
        for bytes in [
            vec![],
            vec![b'a'; 31],
            vec![b'a'; 33],
            vec![b'0'; 32],
            vec![0xff; 32],
            vec![b'A'; 32],
        ] {
            assert!(PairingCode::from_owned_bytes(bytes).is_err());
        }
        let bytes = vec![b'a'; 32];
        let allocation = bytes.as_ptr();
        let code = PairingCode::from_owned_bytes(bytes).unwrap();
        assert_eq!(code.as_str().as_ptr(), allocation);
    }
}
