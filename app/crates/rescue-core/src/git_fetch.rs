//! Offline, bounded Git protocol v0 upload-pack request and transport-envelope
//! inspection. This module performs no network or filesystem operations.
//!
//! A checksummed pack is not a trusted object database: its compressed objects,
//! deltas, requested tip, graph completeness and tree contents remain unverified.
//! Never extract or checkout bytes returned by this module directly.
use crate::git_remote::RemoteRefs;
use std::{fmt, io};

/// Small Android-first envelope cap. Larger repositories are not supported by
/// this initial, whole-history negotiation primitive.
pub const MAX_PACK_BYTES: usize = 2 * 1024 * 1024;
const MAX_DECLARED_OBJECTS: u32 = 4096;
const NAK: &[u8] = b"0008NAK\n";

#[derive(Debug)]
pub struct BranchFetchRequest {
    oid: String,
    bytes: Vec<u8>,
}

impl BranchFetchRequest {
    pub fn object_id(&self) -> &str {
        &self.oid
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Request exactly the selected branch tip that the caller previously
/// discovered. This is SHA-1 protocol-v0 only, with no capabilities requested:
/// no sideband, thin-pack, shallow clone, haves, tags, or additional wants.
/// The refs are caller-provided metadata, not authentication or freshness proof.
pub fn prepare_branch_fetch(refs: &RemoteRefs, branch: &str) -> io::Result<BranchFetchRequest> {
    if branch.is_empty()
        || branch.len() > 245
        || !branch.is_ascii()
        || branch.chars().any(char::is_control)
        || gix_validate::reference::name(format!("refs/heads/{branch}").as_bytes().into()).is_err()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid Git branch",
        ));
    }
    let oid = refs.branches.get(branch).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Git branch was not advertised")
    })?;
    if oid.len() != 40
        || oid.bytes().all(|b| b == b'0')
        || !oid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsupported or malformed Git object ID",
        ));
    }
    let bytes = format!("0032want {oid}\n00000009done\n").into_bytes();
    Ok(BranchFetchRequest {
        oid: oid.clone(),
        bytes,
    })
}

/// A borrowed, bounded, checksummed **envelope only**, not verified Git objects.
/// Access to the byte slice is intended solely for a later object validator.
pub struct PackEnvelope<'a> {
    bytes: &'a [u8],
    declared_object_count: u32,
    version: u32,
}

impl fmt::Debug for PackEnvelope<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PackEnvelope")
            .field("byte_len", &self.bytes.len())
            .field("declared_object_count", &self.declared_object_count)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl<'a> PackEnvelope<'a> {
    pub fn as_bytes(&self) -> &'a [u8] {
        self.bytes
    }
    pub fn declared_object_count(&self) -> u32 {
        self.declared_object_count
    }
    pub fn version(&self) -> u32 {
        self.version
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Check exact non-sideband NAK framing, PACK v2/v3 magic, declared count and
/// SHA-1 trailer. `request` ensures callers use the supported request shape; the
/// returned envelope does not establish that it actually contains its tip.
/// Callers must limit bytes while reading transport, before calling this API.
pub fn verify_fetch_envelope<'a>(
    _request: &BranchFetchRequest,
    response: &'a [u8],
) -> io::Result<PackEnvelope<'a>> {
    let packet = response
        .strip_prefix(NAK)
        .ok_or_else(|| invalid("unsupported Git upload-pack response framing"))?;
    let kind = gix_hash::Kind::Sha1;
    let trailer_len = kind.len_in_bytes();
    if packet.len() > MAX_PACK_BYTES || packet.len() < 12 + trailer_len {
        return Err(invalid("Git pack exceeds limit or is incomplete"));
    }
    if &packet[..4] != b"PACK" {
        return Err(invalid("missing Git PACK header"));
    }
    let version = u32::from_be_bytes(packet[4..8].try_into().unwrap());
    if !(2..=3).contains(&version) {
        return Err(invalid("unsupported Git pack version"));
    }
    let declared_object_count = u32::from_be_bytes(packet[8..12].try_into().unwrap());
    // At least an object header and some zlib data must exist per entry.
    // This weak feasibility check does not inspect compression or entry boundaries.
    let payload_len = packet.len() - 12 - trailer_len;
    if declared_object_count == 0
        || declared_object_count > MAX_DECLARED_OBJECTS
        || declared_object_count as usize > payload_len / 2
    {
        return Err(invalid(
            "Git pack declares an invalid or excessive object count",
        ));
    }
    let (body, trailer) = packet.split_at(packet.len() - trailer_len);
    let mut hasher = gix_hash::hasher(kind);
    hasher.update(body);
    let hash = hasher
        .try_finalize()
        .map_err(|_| invalid("Git pack checksum error"))?;
    if hash.as_slice() != trailer {
        return Err(invalid("Git pack checksum mismatch"));
    }
    Ok(PackEnvelope {
        bytes: packet,
        declared_object_count,
        version,
    })
}
