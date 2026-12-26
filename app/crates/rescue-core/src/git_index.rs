//! Read-only, bounded inspection of user-selected Git index snapshots.
//! Does not open a repository, follow entry paths, run Git, or sync anything.
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Read},
    path::Path,
};

pub const MAX_INDEX_BYTES: usize = 2 * 1024 * 1024;
const MAX_CONFLICT_PATHS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectFormat {
    Sha1,
    Sha256,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictPath {
    /// Exact UTF-8 repository-relative path (never opened or interpreted).
    pub path: String,
    pub base: bool,
    pub ours: bool,
    pub theirs: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictReport {
    pub entries: usize,
    pub conflicts: Vec<ConflictPath>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

// Validate the entry envelope before handing it to Gitoxide. Version 4
// paths are delta-compressed, so bounding only the on-disk bytes is not enough.
fn bounded_entries(data: &[u8], hash_len: usize) -> io::Result<usize> {
    const MAX_PATH: usize = 2048;
    const MAX_EXPANDED: usize = 4 * 1024 * 1024;
    let invalid_entry = || invalid("malformed index entry");
    if data.get(..4) != Some(b"DIRC") {
        return Err(invalid("not a Git index"));
    }
    let version = u32::from_be_bytes(data[4..8].try_into().unwrap());
    if !(2..=4).contains(&version) {
        return Err(invalid("unsupported index version"));
    }
    let count = u32::from_be_bytes(data[8..12].try_into().unwrap()) as usize;
    let mut offset = 12;
    let mut previous_path_len = 0usize;
    let mut total = 0usize;
    if count > data.len() / (42 + hash_len) {
        return Err(invalid_entry());
    }
    for _ in 0..count {
        let start = offset;
        offset += 40 + hash_len;
        let flags = u16::from_be_bytes(
            data.get(offset..offset + 2)
                .ok_or_else(invalid_entry)?
                .try_into()
                .unwrap(),
        );
        offset += 2;
        if flags & 0x4000 != 0 {
            if version == 2 {
                return Err(invalid_entry());
            }
            data.get(offset..offset + 2).ok_or_else(invalid_entry)?;
            offset += 2;
        }
        let prefix = if version == 4 {
            let mut b = *data.get(offset).ok_or_else(invalid_entry)?;
            offset += 1;
            let mut strip = (b & 0x7f) as usize;
            while b & 0x80 != 0 {
                b = *data.get(offset).ok_or_else(invalid_entry)?;
                offset += 1;
                strip = strip
                    .checked_add(1)
                    .and_then(|n| n.checked_mul(128))
                    .and_then(|n| n.checked_add((b & 0x7f) as usize))
                    .ok_or_else(invalid_entry)?;
            }
            previous_path_len
                .checked_sub(strip)
                .ok_or_else(invalid_entry)?
        } else {
            0
        };
        let tail = data.get(offset..).ok_or_else(invalid_entry)?;
        let suffix = tail
            .iter()
            .take(MAX_PATH + 1)
            .position(|b| *b == 0)
            .ok_or_else(|| invalid("index path length exceeds limit or is unterminated"))?;
        let path_len = prefix + suffix;
        if path_len == 0 || path_len > MAX_PATH {
            return Err(invalid("index path length exceeds limit or is empty"));
        }
        total = total.checked_add(path_len).ok_or_else(invalid_entry)?;
        if total > MAX_EXPANDED {
            return Err(invalid("expanded index paths exceed memory limit"));
        }
        if flags & 0x0fff != path_len as u16 {
            return Err(invalid_entry());
        }
        previous_path_len = path_len;
        offset += suffix + 1;
        if version != 4 {
            let padded = start + (offset - start).next_multiple_of(8);
            if !data
                .get(offset..padded)
                .ok_or_else(invalid_entry)?
                .iter()
                .all(|b| *b == 0)
            {
                return Err(invalid_entry());
            }
            offset = padded;
        }
    }
    let entries_end = offset;
    // We need only conflict stages. Git's optional extensions (uppercase
    // first byte) can be ignored; fail closed for every mandatory extension,
    // including split/sparse. Do not decode attacker-controlled cache trees.
    while offset < data.len() {
        let header = data
            .get(offset..offset + 8)
            .ok_or_else(|| invalid("truncated index extension"))?;
        if !header[0].is_ascii_uppercase() {
            return Err(invalid(
                "unsupported mandatory index extension (split or sparse index)",
            ));
        }
        let len = u32::from_be_bytes(header[4..8].try_into().unwrap()) as usize;
        offset = offset
            .checked_add(8)
            .and_then(|n| n.checked_add(len))
            .filter(|end| *end <= data.len())
            .ok_or_else(|| invalid("truncated index extension"))?;
    }
    Ok(entries_end)
}

pub fn inspect_bytes(bytes: &[u8], format: ObjectFormat) -> io::Result<ConflictReport> {
    inspect_checked_index(bytes, format).map(|(report, _)| report)
}

/// Internal read-only projection for explicitly selected checkout inspections.
/// The same envelope/checksum/order/path/stage checks apply as conflict reports.
pub(crate) fn inspect_checked_index(
    bytes: &[u8],
    format: ObjectFormat,
) -> io::Result<(ConflictReport, gix_index::State)> {
    let kind = match format {
        ObjectFormat::Sha1 => gix_hash::Kind::Sha1,
        ObjectFormat::Sha256 => gix_hash::Kind::Sha256,
    };
    if bytes.len() < 12 + kind.len_in_bytes() || bytes.len() > MAX_INDEX_BYTES {
        return Err(invalid("index exceeds size limit or is incomplete"));
    }
    let (data, trailer) = bytes.split_at(bytes.len() - kind.len_in_bytes());
    let mut hasher = gix_hash::hasher(kind);
    hasher.update(data);
    let digest = hasher
        .try_finalize()
        .map_err(|_| invalid("index hash calculation failed"))?;
    if digest.as_slice() != trailer {
        return Err(invalid(
            "index checksum missing or invalid; verify the object format",
        ));
    }
    let entries_end = bounded_entries(data, kind.len_in_bytes())?;
    // Feed Gitoxide just the validated entries, with a fresh checksum for the
    // internal projection. The original full checksum was verified above.
    let mut projection = data[..entries_end].to_vec();
    let mut projected_hasher = gix_hash::hasher(kind);
    projected_hasher.update(&projection);
    projection.extend(
        projected_hasher
            .try_finalize()
            .map_err(|_| invalid("index hash calculation failed"))?
            .as_slice(),
    );
    // No worktree, object store, refs or network are opened.
    let options = gix_index::decode::Options {
        thread_limit: Some(1),
        alloc_limit_bytes: Some(4 * MAX_INDEX_BYTES),
        ..Default::default()
    };
    let (state, _) =
        gix_index::State::from_bytes(&projection, filetime::FileTime::zero(), kind, options)
            .map_err(|_| invalid("malformed or unsupported Git index"))?;
    if state.link().is_some() || state.is_sparse() {
        return Err(invalid(
            "split or sparse Git index is unsupported; no result",
        ));
    }
    state
        .verify_entries()
        .map_err(|_| invalid("invalid index entry ordering"))?;
    let mut grouped = BTreeMap::<&[u8], u8>::new();
    let mut previous: Option<(&[u8], u32)> = None;
    for entry in state.entries() {
        let stage = entry.stage_raw();
        let path: &[u8] = entry.path(&state).as_ref();
        // Gitoxide verifies stage ordering, not repository-relative path shape.
        // Validate even ordinary stage-zero entries before declaring a snapshot clean.
        if path
            .split(|b| *b == b'/')
            .any(|part| part.is_empty() || matches!(part, b"." | b".." | b".git"))
        {
            return Err(invalid("invalid repository-relative index path"));
        }
        if let Some((prior, prior_stage)) = previous
            && prior == path
            && (prior_stage == 0 || stage == 0)
        {
            return Err(invalid("mixed stages for one index path"));
        }
        previous = Some((path, stage));
        if stage > 0 {
            if !grouped.contains_key(path) && grouped.len() == MAX_CONFLICT_PATHS {
                return Err(invalid("too many conflict paths to report safely"));
            }
            *grouped.entry(path).or_default() |= 1 << stage;
        }
    }
    let conflicts = grouped
        .into_iter()
        .map(|(raw, stages)| {
            let path = std::str::from_utf8(raw)
                .map_err(|_| invalid("conflict path is not valid UTF-8"))?
                .to_owned();
            Ok(ConflictPath {
                path,
                base: stages & 2 != 0,
                ours: stages & 4 != 0,
                theirs: stages & 8 != 0,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok((
        ConflictReport {
            entries: state.entries().len(),
            conflicts,
        },
        state,
    ))
}

/// Inspect one explicit local index copy; no implicit repository discovery.
pub fn inspect_file(path: &Path, format: ObjectFormat) -> io::Result<ConflictReport> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_INDEX_BYTES as u64 {
        return Err(invalid("select a bounded regular index file"));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let opened = file.metadata()?;
    if !opened.is_file() || opened.len() > MAX_INDEX_BYTES as u64 {
        return Err(invalid("select a bounded regular index file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_INDEX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    inspect_bytes(&bytes, format)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(version: u32, count: u32) -> Vec<u8> {
        let mut data = b"DIRC".to_vec();
        data.extend(version.to_be_bytes());
        data.extend(count.to_be_bytes());
        data
    }
    fn sign(mut data: Vec<u8>) -> Vec<u8> {
        let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
        hasher.update(&data);
        data.extend(hasher.try_finalize().unwrap().as_slice());
        data
    }
    fn entry(data: &mut Vec<u8>, path: &[u8], stage: u16, v4_strip: Option<u8>) {
        let start = data.len();
        let mut stat = [0u8; 40];
        stat[24..28].copy_from_slice(&0o100644u32.to_be_bytes());
        data.extend(stat);
        data.extend([1; 20]);
        data.extend(((stage << 12) | path.len().min(4095) as u16).to_be_bytes());
        if let Some(strip) = v4_strip {
            data.push(strip);
            data.extend(path);
            data.push(0);
        } else {
            data.extend(path);
            data.push(0);
            while !(data.len() - start).is_multiple_of(8) {
                data.push(0);
            }
        }
    }

    #[test]
    fn rejects_excessive_expanded_v4_path_before_decoding() {
        let mut data = header(4, 2);
        entry(&mut data, &vec![b'a'; 2500], 0, Some(0));
        entry(&mut data, b"z", 0, Some(0));
        let error = inspect_bytes(&sign(data), ObjectFormat::Sha1).unwrap_err();
        assert!(error.to_string().contains("path length"));
    }

    #[test]
    fn refuses_mixed_stage_zero_and_unmerged_entries() {
        let mut data = header(2, 2);
        entry(&mut data, b"note.md", 0, None);
        entry(&mut data, b"note.md", 2, None);
        let error = inspect_bytes(&sign(data), ObjectFormat::Sha1).unwrap_err();
        assert!(error.to_string().contains("mixed stages"));
    }

    #[test]
    fn malformed_extension_length_is_not_a_clean_snapshot() {
        let mut data = header(2, 1);
        entry(&mut data, b"note.md", 0, None);
        data.extend(b"UNTR");
        data.extend(100u32.to_be_bytes());
        data.extend([0; 4]);
        assert!(inspect_bytes(&sign(data), ObjectFormat::Sha1).is_err());
    }
}
