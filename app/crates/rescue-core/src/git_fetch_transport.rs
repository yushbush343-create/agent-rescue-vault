//! Explicit anonymous, read-only Git smart HTTP object fetch.
//!
//! This only admits a bounded, checksummed pack envelope. It does not decode
//! objects, verify ancestry/completeness, write files, checkout or synchronize.
use crate::{
    git_fetch::{
        BranchFetchRequest, MAX_PACK_BYTES, PackEnvelope, prepare_branch_fetch,
        verify_fetch_envelope,
    },
    git_remote::{
        RemoteRefs, fetch_public_advertisement, parse_advertisement, public_github_endpoint,
    },
};
use std::io;

pub struct PublicFetchRequest {
    endpoint: String,
    request: BranchFetchRequest,
}
impl PublicFetchRequest {
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
    pub fn request(&self) -> &BranchFetchRequest {
        &self.request
    }
}
/// The caller must supply the reviewed branch tip. A change to the advertised
/// ref requires another review; no fallback branch or object is requested.
pub fn prepare_public_fetch_request(
    owner: &str,
    repo: &str,
    refs: &RemoteRefs,
    branch: &str,
    reviewed_oid: &str,
) -> io::Result<PublicFetchRequest> {
    let discovery = public_github_endpoint(owner, repo)?;
    let prefix = discovery
        .strip_suffix("/info/refs?service=git-upload-pack")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid Git endpoint"))?;
    let request = prepare_branch_fetch(refs, branch)?;
    if request.object_id() != reviewed_oid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "advertised branch changed; review the current tip",
        ));
    }
    Ok(PublicFetchRequest {
        endpoint: format!("{prefix}/git-upload-pack"),
        request,
    })
}
pub struct PublicFetchResponse {
    request: BranchFetchRequest,
    response: Vec<u8>,
}
impl PublicFetchResponse {
    pub fn request(&self) -> &BranchFetchRequest {
        &self.request
    }
    pub fn envelope(&self) -> io::Result<PackEnvelope<'_>> {
        verify_fetch_envelope(&self.request, &self.response)
    }
}
/// Make a fresh ref discovery then a single read-only upload-pack RPC for the
/// explicitly reviewed public SHA-1 branch tip. Both requests retain ordinary
/// TLS verification, reject redirects, have bounded response size/time, and
/// never supply repository credentials. GitHub may refuse unsupported or large
/// repositories. Success is only envelope validation, not a trusted object set.
pub fn fetch_public_pack(
    owner: &str,
    repo: &str,
    branch: &str,
    reviewed_oid: &str,
) -> Result<PublicFetchResponse, Box<dyn std::error::Error>> {
    // Validate destination before initiating any request.
    public_github_endpoint(owner, repo)?;
    if branch.is_empty()
        || branch.len() > 245
        || !branch.is_ascii()
        || branch.chars().any(char::is_control)
        || gix_validate::reference::name(format!("refs/heads/{branch}").as_bytes().into()).is_err()
        || reviewed_oid.len() != 40
        || reviewed_oid.bytes().all(|b| b == b'0')
        || !reviewed_oid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("invalid reviewed Git branch or SHA-1 tip".into());
    }
    let refs = parse_advertisement(&fetch_public_advertisement(owner, repo)?)?;
    let prepared = prepare_public_fetch_request(owner, repo, &refs, branch, reviewed_oid)?;
    let config = ureq::Agent::config_builder();
    #[cfg(not(target_os = "android"))]
    let config = config.tls_config(
        ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build(),
    );
    let agent: ureq::Agent = config
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let mut response = agent
        .post(prepared.endpoint())
        .header("Accept", "application/x-git-upload-pack-result")
        .header("Content-Type", "application/x-git-upload-pack-request")
        .header("Cache-Control", "no-cache")
        .header("User-Agent", "Agent-Rescue-Preview")
        .send(prepared.request.as_bytes())
        .map_err(|_| "anonymous Git upload-pack request failed")?;
    let result_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok());
    if response.status().as_u16() != 200
        || !result_type
            .is_some_and(|v| v.eq_ignore_ascii_case("application/x-git-upload-pack-result"))
    {
        return Err("unsupported Git upload-pack response".into());
    }
    // The supported protocol shape has exactly an eight-byte NAK pkt-line.
    let bytes = response
        .body_mut()
        .with_config()
        .limit((MAX_PACK_BYTES + 8) as u64)
        .read_to_vec()
        .map_err(|_| "Git upload-pack response unavailable or exceeds bound")?;
    verify_fetch_envelope(&prepared.request, &bytes)?;
    Ok(PublicFetchResponse {
        request: prepared.request,
        response: bytes,
    })
}
