//! Offline, bounded Git protocol v0 upload-pack request and transport-envelope
//! inspection and non-delta object decoding. No network or filesystem operations.
//!
//! Even a decoded pack is not a trusted object database: object content is
//! untrusted, graph completeness and paths remain unverified. Never extract
//! or checkout bytes returned by this module directly.
use crate::git_remote::RemoteRefs;
use flate2::{Decompress, FlushDecompress, Status};
use std::{collections::BTreeMap, fmt, io};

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

/// Maximum inflated bytes in any one Git object. Includes git trees and commits.
pub const MAX_OBJECT_BYTES: usize = 2 * 1024 * 1024;
/// Maximum sum of inflated object contents in one decoded pack.
pub const MAX_INFLATED_PACK_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackObjectKind {
    Commit,
    Tree,
    Blob,
    Tag,
}
impl PackObjectKind {
    fn name(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Tree => "tree",
            Self::Blob => "blob",
            Self::Tag => "tag",
        }
    }
}
/// Content-addressed, inflated bytes. These are still untrusted Git data;
/// no semantic decoding of trees, commits or tags has been performed.
pub struct PackObject {
    kind: PackObjectKind,
    bytes: Vec<u8>,
}

impl fmt::Debug for PackObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PackObject")
            .field("kind", &self.kind)
            .field("byte_len", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

impl PackObject {
    pub fn kind(&self) -> PackObjectKind {
        self.kind
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// A bounded collection of SHA-1-addressed non-delta Git objects, including
/// the selected commit. Completeness, semantics, authorization and safety for
/// extraction are not established.
pub struct DecodedPack {
    objects: BTreeMap<String, PackObject>,
    wanted_commit: String,
}

impl fmt::Debug for DecodedPack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecodedPack")
            .field("object_count", &self.objects.len())
            .field("wanted_commit", &self.wanted_commit)
            .finish_non_exhaustive()
    }
}

impl DecodedPack {
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }
    pub fn wanted_commit(&self) -> &str {
        &self.wanted_commit
    }
    pub fn get(&self, oid: &str) -> Option<&PackObject> {
        self.objects.get(oid)
    }
}

fn next_byte(input: &mut &[u8]) -> io::Result<u8> {
    let (&byte, remainder) = input
        .split_first()
        .ok_or_else(|| invalid("truncated Git packed object header"))?;
    *input = remainder;
    Ok(byte)
}

fn read_object_header(input: &mut &[u8]) -> io::Result<(PackObjectKind, usize)> {
    let mut byte = next_byte(input)?;
    let kind = match (byte >> 4) & 7 {
        1 => PackObjectKind::Commit,
        2 => PackObjectKind::Tree,
        3 => PackObjectKind::Blob,
        4 => PackObjectKind::Tag,
        6 | 7 => return Err(invalid("Git delta object unsupported")),
        _ => return Err(invalid("unsupported Git packed object type")),
    };
    let mut size = (byte & 15) as usize;
    let mut shift = 4;
    while byte & 0x80 != 0 {
        // Our 2 MiB quota fits in four header bytes. Reject longer or
        // noncanonical representations as well as numeric overflow.
        if shift >= 25 {
            return Err(invalid("excessive Git packed object size"));
        }
        byte = next_byte(input)?;
        size |= ((byte & 0x7f) as usize) << shift;
        if size > MAX_OBJECT_BYTES || byte == 0 {
            return Err(invalid("invalid or excessive Git packed object size"));
        }
        shift += 7;
    }
    Ok((kind, size))
}

/// Decode exactly one entry at a time using zlib's reported consumed bytes.
/// Allocate no unbounded data based on the compressed stream. The extra byte
/// lets the inflater distinguish an exact fit from larger-than-declared output.
fn inflate_object(input: &mut &[u8], size: usize) -> io::Result<Vec<u8>> {
    let mut output = vec![0; size + 1];
    let mut decoder = Decompress::new(true);
    let status = decoder
        .decompress(input, &mut output, FlushDecompress::Finish)
        .map_err(|_| invalid("corrupt Git packed object zlib stream"))?;
    let consumed = usize::try_from(decoder.total_in())
        .map_err(|_| invalid("invalid Git packed object stream boundary"))?;
    if status != Status::StreamEnd
        || decoder.total_out() != size as u64
        || consumed == 0
        || consumed > input.len()
    {
        return Err(invalid(
            "Git packed object size or zlib stream boundary mismatch",
        ));
    }
    *input = &input[consumed..];
    output.truncate(size);
    Ok(output)
}

/// Decode a previously checked pack envelope and verify its selected tip.
/// Every object's SHA-1 is computed with Git's canonical type/size prefix,
/// and duplicate IDs, missing wanted commit, deltas, trailing bytes or
/// object-count mismatches are rejected. This is NOT yet a graph validator.
pub fn decode_fetch_pack(
    request: &BranchFetchRequest,
    envelope: &PackEnvelope<'_>,
) -> io::Result<DecodedPack> {
    // The immutable envelope guarantees the header/trailer bounds.
    let mut input = &envelope.bytes[12..envelope.bytes.len() - 20];
    let mut objects = BTreeMap::new();
    let mut total = 0usize;
    for _ in 0..envelope.declared_object_count {
        let (kind, size) = read_object_header(&mut input)?;
        total = total
            .checked_add(size)
            .filter(|n| *n <= MAX_INFLATED_PACK_BYTES)
            .ok_or_else(|| invalid("Git pack inflated bytes exceed limit"))?;
        let bytes = inflate_object(&mut input, size)?;
        let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
        hasher.update(format!("{} {}\0", kind.name(), bytes.len()).as_bytes());
        hasher.update(&bytes);
        let oid = hasher
            .try_finalize()
            .map_err(|_| invalid("Git object checksum error"))?
            .to_string();
        if objects.insert(oid, PackObject { kind, bytes }).is_some() {
            return Err(invalid("duplicate Git packed object"));
        }
    }
    if !input.is_empty() {
        return Err(invalid("Git packed object count or trailing data mismatch"));
    }
    if !objects
        .get(request.object_id())
        .is_some_and(|obj| obj.kind == PackObjectKind::Commit)
    {
        return Err(invalid("wanted Git commit missing"));
    }
    Ok(DecodedPack {
        objects,
        wanted_commit: request.object_id().to_owned(),
    })
}
