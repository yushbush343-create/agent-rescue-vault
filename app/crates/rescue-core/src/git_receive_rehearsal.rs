//! Offline, bounded Git pack-v2 encoding and local receive-pack protocol
//! rehearsal. This module never starts a process, opens a repository, contacts
//! a network, obtains credentials or updates a ref. Callers must not treat
//! fixture bytes or an accepted fixture report as permission for a real push.
//! A future separately authorized transport must establish remote identity,
//! branch protection, permissions and a fresh compare-and-swap lease.

use crate::{
    git_fetch::{MAX_OBJECT_BYTES, MAX_PACK_BYTES},
    git_remote::{MAX_ADVERTISEMENT_BYTES, is_credential_shaped_git_label},
    git_write_plan::{
        ApprovedGitWriteIntent, GitWriteLease, GitWriteObjectKind, MAX_WRITE_PLAN_BYTES,
        MAX_WRITE_PLAN_OBJECTS,
    },
};
use flate2::{Compression, write::ZlibEncoder};
use std::{
    collections::BTreeSet,
    io::{self, Write},
};

/// Reject rather than overrun this encoded mobile pack budget, even if the
/// raw plan fits. The final 20-byte SHA-1 trailer is included in the limit.
pub const MAX_ENCODED_WRITE_PACK_BYTES: usize = MAX_PACK_BYTES;
const SHA1_BYTES: usize = 20;
const MAX_REF_RECORDS: usize = 1024;
pub(crate) const MAX_REPORT_BYTES: usize = 64 * 1024;
const MAX_PACKET_LEN: usize = 65520;
const MAX_COMMAND_FRAMING_BYTES: usize = 4096;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn valid_oid(oid: &str) -> bool {
    oid.len() == 40
        && !oid.bytes().all(|b| b == b'0')
        && oid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_reference(reference: &str) -> bool {
    reference.len() <= 256
        && reference.is_ascii()
        && !reference.chars().any(char::is_control)
        && reference.starts_with("refs/")
        && gix_validate::reference::name(reference.as_bytes().into()).is_ok()
}

fn validate_update(intent: &ApprovedGitWriteIntent) -> io::Result<()> {
    let update = intent.intent();
    if update.force()
        || update.delete()
        || update.create()
        || !valid_oid(update.old_oid())
        || !valid_oid(update.new_oid())
        || update.old_oid() == update.new_oid()
        || !validate_reference(update.reference())
        || update.reference() != format!("refs/heads/{}", update.branch())
        || is_credential_shaped_git_label(update.owner())
        || is_credential_shaped_git_label(update.repo())
        || is_credential_shaped_git_label(update.branch())
    {
        return Err(invalid(
            "unsupported or malformed Git reference update intent",
        ));
    }
    Ok(())
}

fn canonical_id(kind: GitWriteObjectKind, body: &[u8]) -> io::Result<String> {
    let mut hash = gix_hash::hasher(gix_hash::Kind::Sha1);
    hash.update(format!("{} {}\0", kind.as_str(), body.len()).as_bytes());
    hash.update(body);
    Ok(hash
        .try_finalize()
        .map_err(|_| invalid("Git write object checksum error"))?
        .to_string())
}

fn validate_objects(intent: &ApprovedGitWriteIntent) -> io::Result<()> {
    let objects = intent.objects();
    if objects.len() < 3 || objects.len() > MAX_WRITE_PLAN_OBJECTS {
        return Err(invalid("invalid Git write object count"));
    }
    let mut total = 0usize;
    let mut ids = BTreeSet::new();
    let mut blob_count = 0usize;
    let mut commit_count = 0usize;
    let mut root_present = false;
    for object in objects {
        if object.as_bytes().len() > MAX_OBJECT_BYTES {
            return Err(invalid("Git write object exceeds byte limit"));
        }
        total = total
            .checked_add(object.as_bytes().len())
            .filter(|n| *n <= MAX_WRITE_PLAN_BYTES)
            .ok_or_else(|| invalid("Git write objects exceed total byte limit"))?;
        if canonical_id(object.kind(), object.as_bytes())? != object.object_id()
            || !ids.insert(object.object_id())
        {
            return Err(invalid("Git write object ID mismatched or duplicate"));
        }
        match object.kind() {
            GitWriteObjectKind::Blob => {
                blob_count += 1;
                if object.object_id() != intent.new_blob_id() {
                    return Err(invalid(
                        "Git write blob does not match approved replacement",
                    ));
                }
            }
            GitWriteObjectKind::Tree => {
                if object.object_id() == intent.root_after() {
                    root_present = true;
                }
            }
            GitWriteObjectKind::Commit => {
                commit_count += 1;
                if object.object_id() != intent.intent().new_oid() {
                    return Err(invalid("Git write commit does not match approved update"));
                }
                // Independently re-check one-parent fast-forward shape. The
                // offline write planner already validated exact replacement
                // and tree metadata before approving these private objects.
                let text = std::str::from_utf8(object.as_bytes())
                    .map_err(|_| invalid("invalid Git write commit encoding"))?;
                let (headers, _) = text
                    .split_once("\n\n")
                    .ok_or_else(|| invalid("invalid Git write commit framing"))?;
                let expected_tree = format!("tree {}", intent.root_after());
                let expected_parent = format!("parent {}", intent.intent().old_oid());
                let mut lines = headers.lines();
                if lines.next() != Some(expected_tree.as_str())
                    || lines.next() != Some(expected_parent.as_str())
                    || lines.any(|line| line.starts_with("parent ") || line.starts_with("tree "))
                {
                    return Err(invalid(
                        "Git write commit is not the approved one-parent update",
                    ));
                }
            }
        }
    }
    if blob_count != 1 || commit_count != 1 || !root_present {
        return Err(invalid("missing or excessive Git write object types"));
    }
    Ok(())
}

struct BoundedPack {
    bytes: Vec<u8>,
}
impl Write for BoundedPack {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.bytes
            .len()
            .checked_add(data.len())
            .filter(|n| *n <= MAX_ENCODED_WRITE_PACK_BYTES - SHA1_BYTES)
            .ok_or_else(|| invalid("encoded Git write pack exceeds byte limit"))?;
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn entry_header(kind: GitWriteObjectKind, size: usize) -> Vec<u8> {
    let type_bits = match kind {
        GitWriteObjectKind::Commit => 1,
        GitWriteObjectKind::Tree => 2,
        GitWriteObjectKind::Blob => 3,
    };
    let mut rest = size >> 4;
    let mut result = vec![(type_bits << 4) | (size as u8 & 0xf) | if rest != 0 { 0x80 } else { 0 }];
    while rest != 0 {
        let byte = (rest & 0x7f) as u8;
        rest >>= 7;
        result.push(byte | if rest != 0 { 0x80 } else { 0 });
    }
    result
}

/// Encode only approved new objects into deterministic non-delta Git PACK
/// version 2 with exact object count, zlib entry boundaries and SHA-1 trailer.
/// Old unchanged objects referenced by the new trees are not duplicated;
/// a receiver must already have them. No receive-pack network functionality.
pub fn encode_approved_git_pack(intent: &ApprovedGitWriteIntent) -> io::Result<Vec<u8>> {
    validate_update(intent)?;
    validate_objects(intent)?;
    let mut pack = BoundedPack { bytes: Vec::new() };
    pack.write_all(b"PACK")?;
    pack.write_all(&2u32.to_be_bytes())?;
    pack.write_all(&(intent.objects().len() as u32).to_be_bytes())?;
    for object in intent.objects() {
        pack.write_all(&entry_header(object.kind(), object.as_bytes().len()))?;
        let mut zlib = ZlibEncoder::new(&mut pack, Compression::default());
        zlib.write_all(object.as_bytes())?;
        zlib.finish()?;
    }
    let mut checksum = gix_hash::hasher(gix_hash::Kind::Sha1);
    checksum.update(&pack.bytes);
    let trailer = checksum
        .try_finalize()
        .map_err(|_| invalid("Git write pack checksum calculation failed"))?;
    // Every write retained room for this trailer.
    pack.bytes.extend_from_slice(trailer.as_slice());
    Ok(pack.bytes)
}

fn next_packet<'a>(input: &mut &'a [u8]) -> io::Result<Option<&'a [u8]>> {
    let prefix = input
        .get(..4)
        .ok_or_else(|| invalid("truncated Git pkt-line"))?;
    if !prefix.iter().all(u8::is_ascii_hexdigit) {
        return Err(invalid("invalid Git pkt-line length"));
    }
    let len = usize::from_str_radix(
        std::str::from_utf8(prefix).map_err(|_| invalid("invalid Git pkt-line length"))?,
        16,
    )
    .map_err(|_| invalid("invalid Git pkt-line length"))?;
    if len == 0 {
        *input = &input[4..];
        return Ok(None);
    }
    if !(5..=MAX_PACKET_LEN).contains(&len) {
        return Err(invalid("unsupported Git pkt-line length"));
    }
    let payload = input
        .get(4..len)
        .ok_or_else(|| invalid("truncated Git pkt-line"))?;
    *input = &input[len..];
    Ok(Some(payload))
}

/// Parse a genuine local receive-pack v0 advertisement (no smart-HTTP
/// service prelude). Require exactly one advertised ref record for the
/// reviewed branch, report-status and explicit SHA-1 object format. Ignore
/// other unrequested capabilities, but reject malformed framing/ref IDs.
pub(crate) fn observe_receive_ref(
    mut advertisement: &[u8],
    reference: &str,
    reject_label: &impl Fn(&str) -> bool,
) -> io::Result<Option<String>> {
    if advertisement.len() > MAX_ADVERTISEMENT_BYTES {
        return Err(invalid("Git receive advertisement exceeds byte limit"));
    }
    let mut count = 0usize;
    let mut refs = BTreeSet::new();
    let mut observed = None;
    while let Some(packet) = next_packet(&mut advertisement)? {
        if count >= MAX_REF_RECORDS {
            return Err(invalid("Git receive advertisement exceeds ref limit"));
        }
        count += 1;
        let line = std::str::from_utf8(packet)
            .map_err(|_| invalid("malformed Git receive advertisement"))?
            .strip_suffix('\n')
            .ok_or_else(|| invalid("malformed Git receive advertisement"))?;
        let refline = if count == 1 {
            let (refline, caps) = line
                .split_once('\0')
                .ok_or_else(|| invalid("missing Git receive capabilities"))?;
            if caps.is_empty() || !caps.is_ascii() || caps.chars().any(char::is_control) {
                return Err(invalid("malformed Git receive capabilities"));
            }
            let mut report = false;
            let mut format = false;
            for cap in caps.split_ascii_whitespace() {
                if cap == "report-status" {
                    if report {
                        return Err(invalid("duplicate Git receive report capability"));
                    }
                    report = true;
                } else if let Some(value) = cap.strip_prefix("object-format=") {
                    if format || value != "sha1" {
                        return Err(invalid("unsupported Git receive object format"));
                    }
                    format = true;
                }
            }
            if !report || !format {
                return Err(invalid("required Git receive capability missing"));
            }
            refline
        } else {
            if line.contains('\0') {
                return Err(invalid("unexpected Git receive capabilities"));
            }
            line
        };
        let (oid, name) = refline
            .split_once(' ')
            .ok_or_else(|| invalid("malformed Git receive ref advertisement"))?;
        if !valid_oid(oid)
            || !validate_reference(name)
            || !refs.insert(name)
            || reject_label(oid)
            || reject_label(name)
        {
            return Err(invalid("invalid or duplicate Git receive ref"));
        }
        if name == reference {
            observed = Some(oid.to_owned());
        }
    }
    if count == 0 || !advertisement.is_empty() {
        return Err(invalid("Git receive advertisement malformed"));
    }
    Ok(observed)
}

fn check_local_advertisement(
    advertisement: &[u8],
    reference: &str,
    old_oid: &str,
) -> io::Result<()> {
    let observed = observe_receive_ref(advertisement, reference, &|_| false)?;
    if observed.as_deref() != Some(old_oid) {
        return Err(invalid(
            "Git rehearsal branch absent or old branch lease changed",
        ));
    }
    Ok(())
}

/// Exact one-ref local protocol bytes. No Debug/Serialize, no executable
/// transport or real-remote identity evidence. The immutable old/new IDs and
/// reviewed plan digest label this fixture rehearsal only.
pub struct LocalReceivePackRehearsal {
    reference: String,
    old_oid: String,
    new_oid: String,
    approval_digest: String,
    request: Vec<u8>,
    pack_offset: usize,
}
impl LocalReceivePackRehearsal {
    pub fn reference(&self) -> &str {
        &self.reference
    }
    pub fn old_oid(&self) -> &str {
        &self.old_oid
    }
    pub fn new_oid(&self) -> &str {
        &self.new_oid
    }
    pub fn approval_digest(&self) -> &str {
        &self.approval_digest
    }
    pub fn request_bytes(&self) -> &[u8] {
        &self.request
    }
    pub fn pack_bytes(&self) -> &[u8] {
        &self.request[self.pack_offset..]
    }
}

/// Consume an already reviewed intent and compare the same labels/old OID
/// again to the caller's local fixture observation and actual advertisement.
/// Build exactly one command pkt-line, report-status only, flush and pack.
/// No force/delete/create, push-options, alternate branch or retry.
pub fn prepare_local_receive_pack_rehearsal(
    intent: ApprovedGitWriteIntent,
    lease: GitWriteLease<'_>,
    local_advertisement: &[u8],
) -> io::Result<LocalReceivePackRehearsal> {
    prepare_receive_pack_bytes(intent, lease, local_advertisement)
}

/// Internal protocol builder. An independently authorized transport must
/// validate fresh origin, credentials and the exact lease before calling.
pub(crate) fn prepare_receive_pack_bytes(
    intent: ApprovedGitWriteIntent,
    lease: GitWriteLease<'_>,
    local_advertisement: &[u8],
) -> io::Result<LocalReceivePackRehearsal> {
    validate_update(&intent)?;
    let update = intent.intent();
    if update.owner() != lease.owner
        || update.repo() != lease.repo
        || update.branch() != lease.branch
        || update.old_oid() != lease.observed_tip
    {
        return Err(invalid(
            "Git rehearsal destination or old branch lease changed",
        ));
    }
    check_local_advertisement(local_advertisement, update.reference(), update.old_oid())?;
    let pack = encode_approved_git_pack(&intent)?;
    let command = format!(
        "{} {} {}\0report-status\n",
        update.old_oid(),
        update.new_oid(),
        update.reference()
    );
    let packet_len = command.len() + 4;
    if packet_len + 4 > MAX_COMMAND_FRAMING_BYTES {
        return Err(invalid("Git rehearsal command exceeds framing limit"));
    }
    let mut request = Vec::with_capacity(packet_len + 4 + pack.len());
    request.extend_from_slice(format!("{packet_len:04x}").as_bytes());
    request.extend_from_slice(command.as_bytes());
    request.extend_from_slice(b"0000");
    let pack_offset = request.len();
    request.extend_from_slice(&pack);
    Ok(LocalReceivePackRehearsal {
        reference: update.reference().to_owned(),
        old_oid: update.old_oid().to_owned(),
        new_oid: update.new_oid().to_owned(),
        approval_digest: intent.digest().to_owned(),
        request,
        pack_offset,
    })
}

/// What the supplied local fixture report claims, not verified ref state or
/// actual remote execution. Rejection details are never returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalReceivePackStatus {
    ReportedAccepted,
    ReportedRejected,
}

fn report_line<'a>(input: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let line = next_packet(input)?
        .and_then(|line| line.strip_suffix(b"\n"))
        .ok_or_else(|| invalid("malformed Git receive report line"))?;
    if line.iter().any(u8::is_ascii_control) {
        return Err(invalid("malformed Git receive report line"));
    }
    Ok(line)
}

/// Parse only the bounded local report-status v1 shape: unpack status, a
/// single status for the exact reviewed ref and flush. Do not accept extra
/// refs, sideband frames, report-status-v2, trailing bytes or provider text
/// as authority. A test must still observe the actual local fixture ref.
pub fn verify_local_receive_pack_report(
    rehearsal: &LocalReceivePackRehearsal,
    response: &[u8],
) -> io::Result<LocalReceivePackStatus> {
    verify_receive_pack_report(rehearsal, response)
}

pub(crate) fn verify_receive_pack_report(
    rehearsal: &LocalReceivePackRehearsal,
    mut response: &[u8],
) -> io::Result<LocalReceivePackStatus> {
    if response.len() > MAX_REPORT_BYTES {
        return Err(invalid("Git receive report exceeds byte limit"));
    }
    let unpack = report_line(&mut response)?;
    let status = report_line(&mut response)?;
    if next_packet(&mut response)?.is_some() || !response.is_empty() {
        return Err(invalid("unexpected additional Git receive reports"));
    }
    let unpack_ok = unpack == b"unpack ok";
    let unpack_error = unpack
        .strip_prefix(b"unpack ")
        .is_some_and(|reason| !reason.is_empty() && !unpack_ok);
    let ok = format!("ok {}", rehearsal.reference);
    let ng = format!("ng {} ", rehearsal.reference);
    if unpack_ok && status == ok.as_bytes() {
        Ok(LocalReceivePackStatus::ReportedAccepted)
    } else if (unpack_ok || unpack_error)
        && status
            .strip_prefix(ng.as_bytes())
            .is_some_and(|reason| !reason.is_empty())
    {
        Ok(LocalReceivePackStatus::ReportedRejected)
    } else {
        Err(invalid(
            "unexpected Git receive report for reviewed reference",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_writer_reserves_checksum_and_varint_headers_are_exact() {
        let mut pack = BoundedPack { bytes: Vec::new() };
        pack.write_all(&vec![0; MAX_ENCODED_WRITE_PACK_BYTES - SHA1_BYTES])
            .unwrap();
        assert!(pack.write_all(&[0]).is_err());
        assert_eq!(entry_header(GitWriteObjectKind::Blob, 15), [0x3f]);
        assert_eq!(entry_header(GitWriteObjectKind::Tree, 16), [0xa0, 1]);
        assert_eq!(
            entry_header(GitWriteObjectKind::Commit, 2048),
            [0x90, 0x80, 1]
        );
    }
}
