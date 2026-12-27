//! Bounded, read-only Git smart-HTTP ref advertisement parser.
//! No networking, credential access, file writes, or Git object fetch here.
use std::{collections::BTreeMap, io};

pub const MAX_ADVERTISEMENT_BYTES: usize = 256 * 1024;
const MAX_REFS: usize = 1024;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRefs {
    pub head: Option<String>,
    pub default_branch: Option<String>,
    pub branches: BTreeMap<String, String>,
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or unsupported Git ref advertisement",
    )
}
/// Reject token-shaped destination metadata before creating credentialed
/// requests or write intents. This is a conservative prefix check, not a
/// general secret scanner or proof that a string contains no credentials.
pub(crate) fn is_credential_shaped_git_label(label: &str) -> bool {
    const PREFIXES: &[&str] = &["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];
    label.split('/').any(|component| {
        PREFIXES.iter().any(|prefix| {
            component
                .get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        })
    })
}

/// Syntax-only validation for explicitly local, non-attested source labels.
/// Never use this helper alone to authorize a network destination.
pub(crate) fn validate_github_repository_labels(owner: &str, repo: &str) -> io::Result<()> {
    let component = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && !s.starts_with('.')
            && !s.ends_with(".git")
            && !s.contains("..")
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    };
    if !component(owner) || !component(repo) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "enter GitHub owner and repository name only",
        ));
    }
    Ok(())
}

/// Restrict network destinations to explicit repository names, rejecting
/// credential-shaped labels before constructing any anonymous/authenticated URL.
pub fn public_github_endpoint(owner: &str, repo: &str) -> io::Result<String> {
    validate_github_repository_labels(owner, repo)?;
    if is_credential_shaped_git_label(owner) || is_credential_shaped_git_label(repo) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "credential-like Git repository label",
        ));
    }
    Ok(format!(
        "https://github.com/{owner}/{repo}.git/info/refs?service=git-upload-pack"
    ))
}
fn next_packet<'a>(data: &mut &'a [u8]) -> io::Result<Option<&'a [u8]>> {
    let hex = data.get(..4).ok_or_else(invalid)?;
    if !hex.iter().all(u8::is_ascii_hexdigit) {
        return Err(invalid());
    }
    let len = usize::from_str_radix(std::str::from_utf8(hex).map_err(|_| invalid())?, 16)
        .map_err(|_| invalid())?;
    if len == 0 {
        *data = &data[4..];
        return Ok(None);
    }
    if !(5..=65520).contains(&len) {
        return Err(invalid());
    }
    let packet = data.get(4..len).ok_or_else(invalid)?;
    *data = &data[len..];
    Ok(Some(packet))
}
fn valid_ref(name: &str) -> bool {
    name.len() <= 256
        && name.is_ascii()
        && !name.chars().any(char::is_control)
        && name.starts_with("refs/")
        && gix_validate::reference::name(name.as_bytes().into()).is_ok()
}
pub fn parse_advertisement(data: &[u8]) -> io::Result<RemoteRefs> {
    parse_advertisement_capabilities(data, &|_| false).map(|(refs, _, _)| refs)
}

/// Validate the entire advertisement and require exactly the shallow
/// capability token; do not infer shallow support from deepen-* or text.
pub(crate) fn parse_shallow_advertisement(data: &[u8]) -> io::Result<RemoteRefs> {
    let (refs, shallow, _) = parse_advertisement_capabilities(data, &|_| false)?;
    if !shallow {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Git server did not advertise shallow fetch",
        ));
    }
    Ok(refs)
}

/// Internal credentialed reader can refuse sensitive labels even on refs
/// that would otherwise be omitted from the public branch summary.
#[cfg(feature = "authenticated-git")]
pub(crate) fn parse_guarded_advertisement(
    data: &[u8],
    reject_label: &impl Fn(&str) -> bool,
) -> io::Result<RemoteRefs> {
    parse_advertisement_capabilities(data, reject_label).map(|(refs, _, _)| refs)
}

#[cfg(feature = "authenticated-git")]
pub(crate) fn parse_guarded_sha1_advertisement(
    data: &[u8],
    reject_label: &impl Fn(&str) -> bool,
) -> io::Result<RemoteRefs> {
    let (refs, _, hash_len) = parse_advertisement_capabilities(data, reject_label)?;
    if hash_len != 40 {
        return Err(invalid());
    }
    Ok(refs)
}

fn parse_advertisement_capabilities(
    mut data: &[u8],
    reject_label: &impl Fn(&str) -> bool,
) -> io::Result<(RemoteRefs, bool, usize)> {
    if data.len() > MAX_ADVERTISEMENT_BYTES {
        return Err(invalid());
    }
    if next_packet(&mut data)? != Some(b"# service=git-upload-pack\n")
        || next_packet(&mut data)?.is_some()
    {
        return Err(invalid());
    }
    let mut head = None;
    let mut default_branch = None;
    let mut branches = BTreeMap::new();
    let mut ids = std::collections::BTreeSet::new();
    let mut count = 0;
    let mut hash_len = 40;
    let mut empty = false;
    let mut previous_ref = None;
    let mut shallow = false;
    while let Some(packet) = next_packet(&mut data)? {
        if count >= MAX_REFS || empty {
            return Err(invalid());
        }
        count += 1;
        let line = std::str::from_utf8(packet)
            .map_err(|_| invalid())?
            .strip_suffix('\n')
            .ok_or_else(invalid)?;
        let (refline, caps) = match line.split_once('\0') {
            Some((refline, caps)) if count == 1 => (refline, Some(caps)),
            Some(_) => return Err(invalid()),
            None if count != 1 => (line, None),
            None => return Err(invalid()),
        };
        if let Some(caps) = caps {
            if caps.trim().is_empty() || !caps.is_ascii() || caps.chars().any(char::is_control) {
                return Err(invalid());
            }
            let mut format_seen = false;
            for cap in caps.split_ascii_whitespace() {
                if cap == "shallow" {
                    if shallow {
                        return Err(invalid());
                    }
                    shallow = true;
                } else if let Some(format) = cap.strip_prefix("object-format=") {
                    if format_seen {
                        return Err(invalid());
                    }
                    format_seen = true;
                    hash_len = match format {
                        "sha1" => 40,
                        "sha256" => 64,
                        _ => return Err(invalid()),
                    };
                } else if let Some(target) = cap.strip_prefix("symref=HEAD:") {
                    if default_branch.is_some() || !valid_ref(target) || reject_label(target) {
                        return Err(invalid());
                    }
                    default_branch = Some(
                        target
                            .strip_prefix("refs/heads/")
                            .ok_or_else(invalid)?
                            .to_owned(),
                    );
                }
            }
        }
        let (oid, name) = refline.split_once(' ').ok_or_else(invalid)?;
        if reject_label(oid) || reject_label(name.strip_suffix("^{}").unwrap_or(name)) {
            return Err(invalid());
        }
        if oid.len() != hash_len
            || !oid
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid());
        }
        let zero = oid.bytes().all(|b| b == b'0');
        if name == "capabilities^{}" && count == 1 && zero {
            empty = true;
            continue;
        }
        if zero || !ids.insert(name.to_owned()) {
            return Err(invalid());
        }
        if name == "HEAD" {
            if count != 1 {
                return Err(invalid());
            }
            head = Some(oid.to_owned());
        } else {
            let peeled = name.strip_suffix("^{}");
            if !valid_ref(peeled.unwrap_or(name))
                || (peeled.is_some() && (!name.starts_with("refs/tags/") || peeled != previous_ref))
            {
                return Err(invalid());
            }
            if let Some(branch) = name.strip_prefix("refs/heads/") {
                branches.insert(branch.to_owned(), oid.to_owned());
            }
        }
        previous_ref = Some(name);
    }
    if count == 0 || !data.is_empty() {
        return Err(invalid());
    }
    if let Some(branch) = &default_branch
        && (head.is_none() || branches.get(branch) != head.as_ref())
    {
        return Err(invalid());
    }
    Ok((
        RemoteRefs {
            head,
            default_branch,
            branches,
        },
        shallow,
        hash_len,
    ))
}
#[cfg(feature = "remote-https")]
pub fn fetch_public_advertisement(
    owner: &str,
    repo: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let url = public_github_endpoint(owner, repo)?;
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
        .get(&url)
        .header("Accept", "application/x-git-upload-pack-advertisement")
        .header("Cache-Control", "no-cache")
        .header("User-Agent", "Agent-Rescue-Preview")
        .call()
        .map_err(|error| match error {
            ureq::Error::Rustls(_) | ureq::Error::Tls(_) => {
                "GitHub TLS verification or handshake failed"
            }
            ureq::Error::Timeout(_) => "GitHub request timed out",
            ureq::Error::StatusCode(_) => "GitHub rejected the anonymous request",
            ureq::Error::ConnectProxyFailed(_) | ureq::Error::InvalidProxyUrl => {
                "GitHub HTTPS proxy connection failed"
            }
            ureq::Error::HostNotFound => "GitHub hostname could not be resolved",
            ureq::Error::Io(ref e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                "GitHub HTTPS connection was refused"
            }
            ureq::Error::Io(ref e) if e.kind() == io::ErrorKind::ConnectionReset => {
                "GitHub HTTPS connection was reset"
            }
            ureq::Error::Protocol(_) => "GitHub HTTPS response protocol failed",
            _ => "GitHub read-only HTTPS connection failed",
        })?;
    if response.status().as_u16() != 200
        || !response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| {
                value.eq_ignore_ascii_case("application/x-git-upload-pack-advertisement")
            })
    {
        return Err("GitHub did not return a supported Git ref advertisement".into());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_ADVERTISEMENT_BYTES as u64)
        .read_to_vec()
        .map_err(|_| "Git advertisement unreadable or exceeds byte limit")?;
    parse_advertisement(&bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(data: &str) -> String {
        format!("{:04x}{data}", data.len() + 4)
    }
    fn ad(lines: &[String]) -> Vec<u8> {
        let mut text = packet("# service=git-upload-pack\n");
        text.push_str("0000");
        for line in lines {
            text.push_str(&packet(line));
        }
        text.push_str("0000");
        text.into_bytes()
    }
    #[test]
    fn public_endpoint_rejects_url_injection() {
        assert_eq!(
            public_github_endpoint("owner", "repo").unwrap(),
            "https://github.com/owner/repo.git/info/refs?service=git-upload-pack"
        );
        for bad in [
            "../repo",
            "evil.test/repo",
            "x?token=y",
            "https://x",
            "x@evil",
            "%2f",
            "x.git",
            "..",
        ] {
            assert!(public_github_endpoint("owner", bad).is_err());
        }
    }
    #[test]
    fn reads_head_and_branches_without_tags_or_capability_output() {
        let oid = "a".repeat(40);
        let other = "b".repeat(40);
        let data = ad(&[
            format!("{oid} HEAD\0multi_ack symref=HEAD:refs/heads/main object-format=sha1\n"),
            format!("{oid} refs/heads/main\n"),
            format!("{other} refs/heads/feature/test\n"),
            format!("{other} refs/tags/v1\n"),
        ]);
        let report = parse_advertisement(&data).unwrap();
        assert_eq!(report.head.as_deref(), Some(oid.as_str()));
        assert_eq!(report.default_branch.as_deref(), Some("main"));
        assert_eq!(report.branches.len(), 2);
        assert_eq!(report.branches["feature/test"], other);
    }
    #[test]
    fn malformed_duplicate_or_inconsistent_refs_are_rejected() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        for data in [
            ad(&[
                format!("{a} HEAD\0symref=HEAD:refs/heads/main\n"),
                format!("{b} refs/heads/main\n"),
            ]),
            ad(&[
                format!("{a} refs/heads/main\0multi_ack\n"),
                format!("{b} refs/heads/main\n"),
            ]),
            ad(&[format!("{a} refs/heads/../main\0multi_ack\n")]),
            ad(&[format!("{a} refs/heads/main\0object-format=sha256\n")]),
            b"001e# service=git-upload-pack\n000000ff".to_vec(),
            vec![b'x'; MAX_ADVERTISEMENT_BYTES + 1],
        ] {
            assert!(parse_advertisement(&data).is_err());
        }
    }
    #[test]
    fn actual_git_upload_pack_advertisement_matches_repository() {
        use std::process::Command;
        let repo = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let result = Command::new("git")
                .current_dir(repo.path())
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_AUTHOR_NAME", "QA")
                .env("GIT_AUTHOR_EMAIL", "qa@example.invalid")
                .env("GIT_COMMITTER_NAME", "QA")
                .env("GIT_COMMITTER_EMAIL", "qa@example.invalid")
                .env_remove("GIT_PROTOCOL")
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            result.stdout
        };
        git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
        git(&["commit", "--allow-empty", "-qm", "fixture"]);
        git(&["branch", "other"]);
        let oid = String::from_utf8(git(&["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned();
        let advert = git(&["upload-pack", "--stateless-rpc", "--advertise-refs", "."]);
        let mut body = b"001e# service=git-upload-pack\n0000".to_vec();
        body.extend(advert);
        let report = parse_advertisement(&body).unwrap();
        assert_eq!(report.head.as_deref(), Some(oid.as_str()));
        assert_eq!(report.default_branch.as_deref(), Some("main"));
        assert_eq!(report.branches["other"], oid);
    }
    #[test]
    fn empty_repo_and_sha256() {
        let empty = ad(&[format!(
            "{} capabilities^{{}}\0object-format=sha1\n",
            "0".repeat(40)
        )]);
        assert!(parse_advertisement(&empty).unwrap().branches.is_empty());
        let oid = "a".repeat(64);
        let data = ad(&[format!("{oid} refs/heads/main\0object-format=sha256\n")]);
        assert_eq!(parse_advertisement(&data).unwrap().branches["main"], oid);
    }
}
