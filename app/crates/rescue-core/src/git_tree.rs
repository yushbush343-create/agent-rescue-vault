//! Read-only SHA-1 snapshot graph validation for a selected, decoded Git commit.
//! This is not checkout, a filesystem path authorization, a history traversal,
//! signature verification, or authorization to import arbitrary remote content.
use crate::{
    git_fetch::{DecodedPack, PackObjectKind},
    git_remote::is_credential_shaped_git_label,
    memory_library::{MAX_NOTE_BYTES, validate_source_path},
};
use std::{collections::HashSet, io};

pub const MAX_TREE_DEPTH: usize = 32;
pub const MAX_TREE_ENTRIES: usize = 4096;
pub const MAX_TREE_PATH_BYTES: usize = 1024;
pub const MAX_TREE_TOTAL_PATH_BYTES: usize = 512 * 1024;
pub const MAX_TREE_EXPANDED_BYTES: usize = 8 * 1024 * 1024;
const MAX_COMMIT_HEADER_BYTES: usize = 64 * 1024;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// A candidate local Markdown copy (path label, OID and byte count only).
/// All object bytes remain untrusted. Never read this label as a filepath.
pub struct MarkdownPath {
    path: String,
    object_id: String,
    byte_count: usize,
}
impl MarkdownPath {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn object_id(&self) -> &str {
        &self.object_id
    }
    pub fn byte_count(&self) -> usize {
        self.byte_count
    }
}

/// Structural validation of exactly the selected commit's root snapshot,
/// not its parents or the remaining pack contents. No content is copied.
pub struct VerifiedTreeSnapshot {
    commit_id: String,
    root_tree_id: String,
    entry_count: usize,
    expanded_bytes: usize,
    markdown: Vec<MarkdownPath>,
    skipped_markdown_count: usize,
    // Do not expose excluded paths to UI or callers. A comparison only
    // probes an already-eligible path from the other verified snapshot.
    excluded_markdown_paths: Vec<String>,
}
impl VerifiedTreeSnapshot {
    pub fn commit_id(&self) -> &str {
        &self.commit_id
    }
    pub fn root_tree_id(&self) -> &str {
        &self.root_tree_id
    }
    pub fn entry_count(&self) -> usize {
        self.entry_count
    }
    pub fn expanded_bytes(&self) -> usize {
        self.expanded_bytes
    }
    pub fn markdown(&self) -> &[MarkdownPath] {
        &self.markdown
    }
    /// Number of .md paths that cannot become bounded, valid private copies
    /// under existing local label and body constraints (e.g. hidden or credential-like labels).
    pub fn skipped_markdown_count(&self) -> usize {
        self.skipped_markdown_count
    }
    pub(crate) fn is_excluded_markdown_path(&self, path: &str) -> bool {
        self.excluded_markdown_paths
            .binary_search_by(|excluded| excluded.as_str().cmp(path))
            .is_ok()
    }
}

fn hex_oid(value: &[u8]) -> io::Result<&str> {
    if value.len() != 40
        || value.iter().all(|b| *b == b'0')
        || !value
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return Err(invalid("malformed Git SHA-1 object ID"));
    }
    std::str::from_utf8(value).map_err(|_| invalid("malformed Git SHA-1 object ID"))
}

fn raw_oid(value: &[u8]) -> io::Result<String> {
    if value.len() != 20 || value.iter().all(|b| *b == 0) {
        return Err(invalid("malformed Git tree object ID"));
    }
    // Fixed 20-byte binary SHA-1; not a path and no allocation by remote length.
    Ok(value.iter().map(|b| format!("{b:02x}")).collect())
}

fn identity(value: &[u8]) -> bool {
    let mut pieces = value.rsplitn(3, |b| *b == b' ');
    let (Some(zone), Some(time), Some(person)) = (pieces.next(), pieces.next(), pieces.next())
    else {
        return false;
    };
    let Some(start) = person.iter().position(|b| *b == b'<') else {
        return false;
    };
    zone.len() == 5
        && matches!(zone[0], b'+' | b'-')
        && zone[1..].iter().all(u8::is_ascii_digit)
        && (zone[1] - b'0') * 10 + zone[2] - b'0' <= 23
        && (zone[3] - b'0') * 10 + zone[4] - b'0' <= 59
        && std::str::from_utf8(time).is_ok_and(|s| s.parse::<i64>().is_ok())
        && start > 0
        && person[start - 1] == b' '
        && person.ends_with(b">")
        && start + 1 < person.len() - 1
        && !person[..start].contains(&b'>')
        && !person[start + 1..person.len() - 1]
            .iter()
            .any(|b| matches!(b, b'<' | b'>'))
}

/// Parse only bounded commit headers; parent IDs are syntax-checked but never
/// resolved or asserted present. Author/committer syntax is not identity proof.
fn root_tree(body: &[u8]) -> io::Result<&str> {
    let end = body
        .windows(2)
        .take(MAX_COMMIT_HEADER_BYTES)
        .position(|w| w == b"\n\n")
        .ok_or_else(|| invalid("Git commit missing bounded header separator"))?;
    let header = &body[..end];
    if header.iter().any(|b| matches!(b, 0 | b'\r')) {
        return Err(invalid("invalid Git commit header bytes"));
    }
    let mut lines = header.split(|b| *b == b'\n');
    let first = lines
        .next()
        .and_then(|l| l.strip_prefix(b"tree "))
        .ok_or_else(|| invalid("Git commit must start with tree header"))?;
    let root = hex_oid(first)?;
    let mut author = false;
    let mut committer = false;
    let mut continuation = false;
    for line in lines {
        if line.starts_with(b" ") {
            if !continuation {
                return Err(invalid("invalid Git commit continuation"));
            }
            continue;
        }
        let split = line
            .iter()
            .position(|b| *b == b' ')
            .ok_or_else(|| invalid("malformed Git commit header"))?;
        let (name, data) = (&line[..split], &line[split + 1..]);
        continuation = false;
        if name.is_empty()
            || !name
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        {
            return Err(invalid("invalid Git commit header name"));
        }
        match name {
            b"tree" => return Err(invalid("duplicate Git commit tree header")),
            b"parent" if !author && !committer => {
                hex_oid(data)?;
            }
            b"author" if !author && !committer && identity(data) => author = true,
            b"committer" if author && !committer && identity(data) => committer = true,
            b"author" | b"committer" | b"parent" => {
                return Err(invalid("malformed or reordered Git commit identity/parent"));
            }
            _ if committer => continuation = true,
            _ => return Err(invalid("unsupported Git commit header ordering")),
        }
    }
    if !author || !committer {
        return Err(invalid("Git commit missing author or committer"));
    }
    Ok(root)
}

fn safe_name(bytes: &[u8]) -> io::Result<&str> {
    let name = std::str::from_utf8(bytes).map_err(|_| invalid("non-UTF-8 Git tree name"))?;
    let folded = name.to_lowercase();
    let reserved = folded.split('.').next().unwrap_or_default();
    if name.is_empty()
        || name.len() > 255
        || name.trim() != name
        || name.ends_with('.')
        || name == "."
        || name == ".."
        || matches!(folded.as_str(), ".git" | "git~1" | ".git~1")
        || matches!(
            reserved,
            "con"
                | "prn"
                | "aux"
                | "nul"
                | "com1"
                | "com2"
                | "com3"
                | "com4"
                | "com5"
                | "com6"
                | "com7"
                | "com8"
                | "com9"
                | "lpt1"
                | "lpt2"
                | "lpt3"
                | "lpt4"
                | "lpt5"
                | "lpt6"
                | "lpt7"
                | "lpt8"
                | "lpt9"
        )
        || name.chars().any(|c| {
            c.is_control()
                || matches!(c,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' |
            '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
            '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' |
            '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
        })
    {
        return Err(invalid("unsafe Git tree name"));
    }
    Ok(name)
}

fn sort_key(name: &[u8], tree: bool) -> Vec<u8> {
    let mut key = name.to_vec();
    // Git compares tree basenames as if directory names ended in '/'.
    key.push(if tree { b'/' } else { 0 });
    key
}

fn note_candidate(path: &str, body: &[u8]) -> bool {
    body.len() <= MAX_NOTE_BYTES
        && validate_source_path(path).is_ok()
        && !is_credential_shaped_git_label(path)
        && std::str::from_utf8(body).is_ok_and(|text| {
            !text.trim_start_matches('\u{feff}').trim().is_empty()
                && !text
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        })
}

struct Walker<'a> {
    pack: &'a DecodedPack,
    result: VerifiedTreeSnapshot,
    active: HashSet<String>,
    path_bytes: usize,
}
impl Walker<'_> {
    fn charge_bytes(&mut self, len: usize) -> io::Result<()> {
        self.result.expanded_bytes = self
            .result
            .expanded_bytes
            .checked_add(len)
            .filter(|sum| *sum <= MAX_TREE_EXPANDED_BYTES)
            .ok_or_else(|| invalid("Git snapshot expanded bytes exceed limit"))?;
        Ok(())
    }

    fn walk(&mut self, oid: &str, prefix: &str, depth: usize) -> io::Result<()> {
        if depth >= MAX_TREE_DEPTH {
            return Err(invalid("Git tree depth exceeds limit"));
        }
        if !self.active.insert(oid.to_owned()) {
            return Err(invalid("Git tree cycle"));
        }
        let object = self
            .pack
            .get(oid)
            .filter(|o| o.kind() == PackObjectKind::Tree)
            .ok_or_else(|| invalid("missing or wrong-kind Git tree"))?;
        let mut remaining = object.as_bytes();
        self.charge_bytes(remaining.len())?;
        let mut seen_names = HashSet::new();
        let mut previous_key: Option<Vec<u8>> = None;
        while !remaining.is_empty() {
            self.result.entry_count = self
                .result
                .entry_count
                .checked_add(1)
                .filter(|n| *n <= MAX_TREE_ENTRIES)
                .ok_or_else(|| invalid("Git tree entry count exceeds limit"))?;
            let split = remaining
                .iter()
                .position(|b| *b == b' ')
                .ok_or_else(|| invalid("Git tree mode separator missing"))?;
            let is_tree = match &remaining[..split] {
                b"40000" => true,
                b"100644" | b"100755" => false,
                _ => {
                    return Err(invalid(
                        "unsupported Git tree mode (symlinks/submodules are not allowed)",
                    ));
                }
            };
            remaining = &remaining[split + 1..];
            let end = remaining
                .iter()
                .position(|b| *b == 0)
                .ok_or_else(|| invalid("Git tree name separator missing"))?;
            let name = safe_name(&remaining[..end])?;
            let key = sort_key(name.as_bytes(), is_tree);
            if previous_key.as_ref().is_some_and(|prev| *prev >= key)
                || !seen_names.insert(name.to_lowercase())
            {
                return Err(invalid("duplicate or unsorted Git tree names"));
            }
            previous_key = Some(key);
            remaining = &remaining[end + 1..];
            let raw = remaining
                .get(..20)
                .ok_or_else(|| invalid("truncated Git tree object ID"))?;
            let id = raw_oid(raw)?;
            remaining = &remaining[20..];
            let path = if prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{prefix}/{name}")
            };
            if path.len() > MAX_TREE_PATH_BYTES {
                return Err(invalid("Git tree path exceeds limit"));
            }
            self.path_bytes = self
                .path_bytes
                .checked_add(path.len())
                .filter(|n| *n <= MAX_TREE_TOTAL_PATH_BYTES)
                .ok_or_else(|| invalid("Git tree total path bytes exceed limit"))?;
            if is_tree {
                // A previously eligible note may now be a directory with the
                // same name. Track exact presence privately, not its contents.
                if path.ends_with(".md") {
                    self.result.excluded_markdown_paths.push(path.clone());
                }
                self.walk(&id, &path, depth + 1)?;
            } else {
                let blob = self
                    .pack
                    .get(&id)
                    .filter(|o| o.kind() == PackObjectKind::Blob)
                    .ok_or_else(|| invalid("missing or wrong-kind Git blob"))?;
                let body = blob.as_bytes();
                self.charge_bytes(body.len())?;
                if path.ends_with(".md") {
                    if note_candidate(&path, body) {
                        self.result.markdown.push(MarkdownPath {
                            path,
                            object_id: id,
                            byte_count: body.len(),
                        });
                    } else {
                        self.result.skipped_markdown_count += 1;
                        self.result.excluded_markdown_paths.push(path);
                    }
                }
            }
        }
        self.active.remove(oid);
        Ok(())
    }
}

/// Validate canonical tree entry framing, modes, names/order, duplicate names,
/// active-path cycles, all reachable tree/blob types and expanded budgets.
/// Repeated DAG subtrees are allowed but charged per path, not just unique OID.
/// Unsafe entries fail the entire snapshot; no partial candidate list is exposed.
pub fn validate_wanted_tree(pack: &DecodedPack) -> io::Result<VerifiedTreeSnapshot> {
    let wanted = hex_oid(pack.wanted_commit().as_bytes())?;
    let commit = pack
        .get(wanted)
        .filter(|o| o.kind() == PackObjectKind::Commit)
        .ok_or_else(|| invalid("wanted Git commit missing"))?;
    let tree = root_tree(commit.as_bytes())?;
    let mut walker = Walker {
        pack,
        result: VerifiedTreeSnapshot {
            commit_id: wanted.to_owned(),
            root_tree_id: tree.to_owned(),
            entry_count: 0,
            expanded_bytes: 0,
            markdown: vec![],
            skipped_markdown_count: 0,
            excluded_markdown_paths: vec![],
        },
        active: HashSet::new(),
        path_bytes: 0,
    };
    walker.charge_bytes(commit.as_bytes().len())?;
    walker.walk(tree, "", 0)?;
    walker
        .result
        .markdown
        .sort_unstable_by(|a, b| a.path.cmp(&b.path));
    walker.result.excluded_markdown_paths.sort_unstable();
    Ok(walker.result)
}
