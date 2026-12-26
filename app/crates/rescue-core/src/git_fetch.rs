//! Offline, bounded Git protocol v0 upload-pack request and transport-envelope
//! inspection and bounded object decoding. No network or filesystem operations.
//!
//! Even a decoded pack is not a trusted object database: object content is
//! untrusted, graph completeness and paths remain unverified. Never extract
//! or checkout bytes returned by this module directly.
use crate::git_remote::{RemoteRefs, parse_shallow_advertisement};
use flate2::{Decompress, FlushDecompress, Status};
use std::{collections::BTreeMap, fmt, io};

/// Small Android-first envelope cap. Larger repositories are not supported by
/// this bounded negotiation primitive (including shallow snapshots).
pub const MAX_PACK_BYTES: usize = 2 * 1024 * 1024;
const MAX_DECLARED_OBJECTS: u32 = 4096;
const NAK: &[u8] = b"0008NAK\n";
/// Max supported shallow marker pkt-line including optional LF, flush and NAK.
pub const MAX_SHALLOW_RESPONSE_OVERHEAD: usize = 65;

#[derive(Debug)]
pub struct BranchFetchRequest {
    oid: String,
    bytes: Vec<u8>,
    shallow: bool,
}

impl BranchFetchRequest {
    pub fn object_id(&self) -> &str {
        &self.oid
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn is_shallow(&self) -> bool {
        self.shallow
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
        shallow: false,
    })
}

/// Explicit depth-one SHA-1 retrieval of a selected branch. Require the
/// complete, validated advertisement to carry the exact shallow capability.
/// There is no fallback to a whole-history request or any other branch.
pub fn prepare_shallow_branch_fetch(
    advertisement: &[u8],
    branch: &str,
) -> io::Result<BranchFetchRequest> {
    let refs = parse_shallow_advertisement(advertisement)?;
    let mut request = prepare_branch_fetch(&refs, branch)?;
    request.bytes = format!(
        "003awant {} shallow\n000ddeepen 1\n00000009done\n",
        request.oid
    )
    .into_bytes();
    request.shallow = true;
    Ok(request)
}

/// A borrowed, bounded, checksummed **envelope only**, not verified Git objects.
/// Access to the byte slice is intended solely for a later object validator.
pub struct PackEnvelope<'a> {
    bytes: &'a [u8],
    declared_object_count: u32,
    version: u32,
    shallow_tip: Option<&'a str>,
}

impl fmt::Debug for PackEnvelope<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PackEnvelope")
            .field("byte_len", &self.bytes.len())
            .field("declared_object_count", &self.declared_object_count)
            .field("version", &self.version)
            .field("shallow_tip", &self.shallow_tip)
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
    /// Explicit server-declared depth-one boundary; not proof of history closure.
    pub fn shallow_tip(&self) -> Option<&str> {
        self.shallow_tip
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Check exact non-sideband NAK framing, PACK v2/v3 magic, declared count and
/// SHA-1 trailer. `request` ensures callers use the supported request shape; the
/// returned envelope does not establish that it actually contains its tip.
/// For a depth-one request require exactly one shallow pkt-line naming the
/// selected tip, with optional LF (Git emits no LF), then flush and NAK.
/// Callers must limit bytes while reading transport, before calling this API.
pub fn verify_fetch_envelope<'a>(
    request: &BranchFetchRequest,
    response: &'a [u8],
) -> io::Result<PackEnvelope<'a>> {
    let (shallow_tip, payload) = if request.shallow {
        let marker_len = if response.starts_with(b"0034") {
            52
        } else if response.starts_with(b"0035") {
            53
        } else {
            return Err(invalid("missing or unsupported Git shallow boundary"));
        };
        let marker = response
            .get(4..marker_len)
            .and_then(|p| p.strip_prefix(b"shallow "))
            .ok_or_else(|| invalid("invalid Git shallow boundary"))?;
        let oid = if marker_len == 53 {
            marker
                .strip_suffix(b"\n")
                .ok_or_else(|| invalid("invalid Git shallow boundary"))?
        } else {
            marker
        };
        if oid != request.oid.as_bytes() {
            return Err(invalid("Git shallow boundary does not match selected tip"));
        }
        let oid = std::str::from_utf8(oid).map_err(|_| invalid("invalid Git shallow ID"))?;
        // No other shallow/unshallow pkt-lines or continuation negotiation.
        let payload = response[marker_len..]
            .strip_prefix(b"0000")
            .ok_or_else(|| invalid("invalid Git shallow flush"))?;
        (Some(oid), payload)
    } else {
        (None, response)
    };
    let packet = payload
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
        shallow_tip,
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
    delta_depth: usize,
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

/// A bounded collection of SHA-1-addressed Git objects, including
/// the selected commit. Completeness, semantics, authorization and safety for
/// extraction are not established.
pub struct DecodedPack {
    objects: BTreeMap<String, PackObject>,
    wanted_commit: String,
    shallow: bool,
}

impl fmt::Debug for DecodedPack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecodedPack")
            .field("object_count", &self.objects.len())
            .field("wanted_commit", &self.wanted_commit)
            .field("shallow", &self.shallow)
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
    /// A shallow snapshot does not establish that parent commits are present.
    pub fn shallow_tip(&self) -> Option<&str> {
        self.shallow.then_some(&self.wanted_commit)
    }
}

fn next_byte(input: &mut &[u8]) -> io::Result<u8> {
    let (&byte, remainder) = input
        .split_first()
        .ok_or_else(|| invalid("truncated Git packed object header"))?;
    *input = remainder;
    Ok(byte)
}

#[derive(Clone, Copy)]
enum EntryType {
    Base(PackObjectKind),
    OfsDelta,
    RefDelta,
}

fn read_object_header(input: &mut &[u8]) -> io::Result<(EntryType, usize)> {
    let mut byte = next_byte(input)?;
    let kind = match (byte >> 4) & 7 {
        1 => EntryType::Base(PackObjectKind::Commit),
        2 => EntryType::Base(PackObjectKind::Tree),
        3 => EntryType::Base(PackObjectKind::Blob),
        4 => EntryType::Base(PackObjectKind::Tag),
        6 => EntryType::OfsDelta,
        7 => EntryType::RefDelta,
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

/// Maximum links in any resolved Git delta chain.
const MAX_DELTA_DEPTH: usize = 16;
/// Bound work from repeatedly referencing large source objects. Charge source,
/// instruction and output bytes for each successful reconstruction, even when
/// tiny instructions/outputs need a large base. Independent of the compressed
/// and inflated input/output allocation quotas.
const MAX_DELTA_WORK: usize = 32 * 1024 * 1024;

enum DeltaBase {
    Offset(usize),
    Ref(String),
}

struct PendingDelta {
    offset: usize,
    base: DeltaBase,
    program: Vec<u8>,
}

/// Git OFS_DELTA distances use a big-endian variable-byte representation
/// where continuation groups add one before shifting. Only earlier exact
/// entry boundaries in this pack may be used as bases.
fn read_ofs_base(input: &mut &[u8], offset: usize) -> io::Result<usize> {
    let mut byte = next_byte(input)?;
    let mut distance = (byte & 0x7f) as usize;
    while byte & 0x80 != 0 {
        byte = next_byte(input)?;
        distance = distance
            .checked_add(1)
            .and_then(|n| n.checked_mul(128))
            .and_then(|n| n.checked_add((byte & 0x7f) as usize))
            .filter(|n| *n < offset)
            .ok_or_else(|| invalid("invalid Git delta base offset"))?;
    }
    if distance == 0 {
        return Err(invalid("invalid Git delta base offset"));
    }
    offset
        .checked_sub(distance)
        .filter(|base| *base >= 12)
        .ok_or_else(|| invalid("invalid Git delta base offset"))
}

fn read_ref_base(input: &mut &[u8]) -> io::Result<String> {
    let raw = input
        .get(..20)
        .ok_or_else(|| invalid("truncated Git delta base ID"))?;
    let oid =
        gix_hash::ObjectId::try_from(raw).map_err(|_| invalid("invalid Git delta base ID"))?;
    *input = &input[20..];
    Ok(oid.to_string())
}

/// Delta program source/result sizes are little-endian 7-bit groups, unlike
/// the pack entry header. Clamp before allocation or application.
fn read_delta_size(input: &mut &[u8]) -> io::Result<usize> {
    let mut size = 0usize;
    for shift in [0, 7, 14, 21] {
        let byte = next_byte(input)?;
        size |= ((byte & 0x7f) as usize) << shift;
        if size > MAX_OBJECT_BYTES || (shift != 0 && byte == 0) {
            return Err(invalid("invalid or excessive Git delta object size"));
        }
        if byte & 0x80 == 0 {
            return Ok(size);
        }
    }
    Err(invalid("excessive Git delta object size"))
}

fn charge_bytes(
    total: &mut usize,
    size: usize,
    limit: usize,
    error: &'static str,
) -> io::Result<()> {
    *total = total
        .checked_add(size)
        .filter(|n| *n <= limit)
        .ok_or_else(|| invalid(error))?;
    Ok(())
}

/// Apply a delta entirely within explicitly limited byte slices. The result
/// kind is inherited from its already-verified base. Reserved opcodes,
/// incomplete parameters, source/result mismatches and overflows fail closed.
fn apply_delta(
    base: &PackObject,
    mut program: &[u8],
    reconstructed_total: &mut usize,
    work: &mut usize,
) -> io::Result<PackObject> {
    let program_len = program.len();
    let source_size = read_delta_size(&mut program)?;
    let result_size = read_delta_size(&mut program)?;
    if source_size != base.bytes.len() {
        return Err(invalid("Git delta source size mismatch"));
    }
    let depth = base.delta_depth + 1;
    if depth > MAX_DELTA_DEPTH {
        return Err(invalid("Git delta depth exceeds limit"));
    }
    charge_bytes(
        reconstructed_total,
        result_size,
        MAX_INFLATED_PACK_BYTES,
        "Git pack reconstructed bytes exceed limit",
    )?;
    // All three lengths were independently bounded before this addition.
    charge_bytes(
        work,
        source_size + program_len + result_size,
        MAX_DELTA_WORK,
        "Git delta work exceeds limit",
    )?;
    let mut result = Vec::with_capacity(result_size);
    while !program.is_empty() {
        let opcode = next_byte(&mut program)?;
        let data = if opcode & 0x80 != 0 {
            let mut offset = 0u32;
            let mut len = 0u32;
            for i in 0..4 {
                if opcode & (1 << i) != 0 {
                    offset |= u32::from(next_byte(&mut program)?) << (i * 8);
                }
            }
            for i in 0..3 {
                if opcode & (1 << (i + 4)) != 0 {
                    len |= u32::from(next_byte(&mut program)?) << (i * 8);
                }
            }
            let start = offset as usize;
            // Git's implicit copy size is 64 KiB when all size bytes are zero.
            let len = if len == 0 { 0x10000 } else { len as usize };
            let end = start
                .checked_add(len)
                .ok_or_else(|| invalid("Git delta copy range overflow"))?;
            base.bytes
                .get(start..end)
                .ok_or_else(|| invalid("Git delta copy outside base"))?
        } else {
            let len = opcode as usize;
            if len == 0 {
                return Err(invalid("reserved Git delta opcode"));
            }
            let data = program
                .get(..len)
                .ok_or_else(|| invalid("truncated Git delta insertion"))?;
            program = &program[len..];
            data
        };
        if data.len() > result_size - result.len() {
            return Err(invalid("Git delta exceeds declared result size"));
        }
        result.extend_from_slice(data);
    }
    if result.len() != result_size {
        return Err(invalid("Git delta result size mismatch"));
    }
    Ok(PackObject {
        kind: base.kind,
        bytes: result,
        delta_depth: depth,
    })
}

fn insert_object(
    objects: &mut BTreeMap<String, PackObject>,
    object: PackObject,
) -> io::Result<String> {
    let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
    hasher.update(format!("{} {}\0", object.kind.name(), object.bytes.len()).as_bytes());
    hasher.update(&object.bytes);
    let oid = hasher
        .try_finalize()
        .map_err(|_| invalid("Git object checksum error"))?
        .to_string();
    if objects.insert(oid.clone(), object).is_some() {
        return Err(invalid("duplicate Git packed object"));
    }
    Ok(oid)
}

/// Decode a previously checked pack envelope and verify its selected tip.
/// Resolve only in-pack REF/OFS deltas; reject thin/external bases, unresolved
/// cycles, overlong chains, excessive work, and exact-size/boundary failures.
/// Compute every canonical Git object ID, including reconstructed objects.
/// This is NOT yet a graph validator.
pub fn decode_fetch_pack(
    request: &BranchFetchRequest,
    envelope: &PackEnvelope<'_>,
) -> io::Result<DecodedPack> {
    if envelope.shallow_tip != request.shallow.then_some(request.object_id()) {
        return Err(invalid("Git shallow request and envelope do not match"));
    }
    // The immutable envelope guarantees header/trailer bounds. Pending delta
    // programs and realized object bytes have separate 8 MiB aggregate quotas;
    // no base is cloned, and all offsets are actual checked entry boundaries.
    let body_end = envelope.bytes.len() - 20;
    let mut input = &envelope.bytes[12..body_end];
    let mut objects = BTreeMap::new();
    let mut offsets = BTreeMap::<usize, Option<String>>::new();
    let mut pending = Vec::new();
    let mut inflated_total = 0usize;
    let mut reconstructed_total = 0usize;
    for _ in 0..envelope.declared_object_count {
        let offset = body_end - input.len();
        let (kind, size) = read_object_header(&mut input)?;
        charge_bytes(
            &mut inflated_total,
            size,
            MAX_INFLATED_PACK_BYTES,
            "Git pack inflated bytes exceed limit",
        )?;
        match kind {
            EntryType::Base(kind) => {
                let bytes = inflate_object(&mut input, size)?;
                charge_bytes(
                    &mut reconstructed_total,
                    size,
                    MAX_INFLATED_PACK_BYTES,
                    "Git pack reconstructed bytes exceed limit",
                )?;
                let oid = insert_object(
                    &mut objects,
                    PackObject {
                        kind,
                        bytes,
                        delta_depth: 0,
                    },
                )?;
                offsets.insert(offset, Some(oid));
            }
            EntryType::RefDelta | EntryType::OfsDelta => {
                let base = match kind {
                    EntryType::RefDelta => DeltaBase::Ref(read_ref_base(&mut input)?),
                    EntryType::OfsDelta => {
                        let base_offset = read_ofs_base(&mut input, offset)?;
                        if !offsets.contains_key(&base_offset) {
                            return Err(invalid("Git delta base is not a pack entry"));
                        }
                        DeltaBase::Offset(base_offset)
                    }
                    _ => unreachable!(),
                };
                let program = inflate_object(&mut input, size)?;
                offsets.insert(offset, None);
                pending.push(PendingDelta {
                    offset,
                    base,
                    program,
                });
            }
        }
    }
    if !input.is_empty() {
        return Err(invalid("Git packed object count or trailing data mismatch"));
    }
    // REF_DELTA may point forward. Bounded passes permit that order without
    // recursion or arbitrary lookups. A pass with no resolution means an
    // absent external base or unresolved cycle; never complete a partial pack.
    let mut work = 0usize;
    for _ in 0..=MAX_DELTA_DEPTH {
        if pending.is_empty() {
            break;
        }
        let previous_count = pending.len();
        let mut unresolved = Vec::new();
        for delta in pending {
            let oid = match &delta.base {
                DeltaBase::Offset(offset) => offsets.get(offset).and_then(|oid| oid.as_ref()),
                DeltaBase::Ref(oid) => Some(oid),
            };
            if let Some(base) = oid.and_then(|oid| objects.get(oid)) {
                let result =
                    apply_delta(base, &delta.program, &mut reconstructed_total, &mut work)?;
                let oid = insert_object(&mut objects, result)?;
                offsets.insert(delta.offset, Some(oid));
            } else {
                unresolved.push(delta);
            }
        }
        pending = unresolved;
        if pending.len() == previous_count {
            return Err(invalid("Git delta base missing or cyclic"));
        }
    }
    if !pending.is_empty() {
        return Err(invalid("Git delta depth exceeds limit"));
    }
    if !objects
        .get(request.object_id())
        .is_some_and(|obj| obj.kind == PackObjectKind::Commit)
    {
        return Err(invalid("wanted Git commit missing"));
    }
    if request.shallow
        && objects
            .values()
            .filter(|obj| obj.kind == PackObjectKind::Commit)
            .count()
            != 1
    {
        return Err(invalid(
            "depth-one Git pack contains additional commit history",
        ));
    }
    Ok(DecodedPack {
        objects,
        wanted_commit: request.object_id().to_owned(),
        shallow: request.shallow,
    })
}
