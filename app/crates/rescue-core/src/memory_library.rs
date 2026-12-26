//! User-selected Markdown copies in app-private storage; no source URI or Git sync.
use crate::{RescueError, Result, open_regular};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
pub const MAX_NOTES: usize = 16;
pub const MAX_NOTE_BYTES: usize = 64 * 1024;
const MAX_TOTAL_BYTES: usize = 1024 * 1024;
const MAX_STORE_BYTES: usize = 8 * 1024 * 1024;
const SNAPSHOT: &str = ".memory-library.json";
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryNote {
    pub id: u64,
    pub body: String,
}
#[derive(Clone, PartialEq, Eq)]
pub struct NoteSummary {
    pub id: u64,
    pub title: String,
    pub byte_count: usize,
}
impl LibraryNote {
    pub fn summary(&self) -> NoteSummary {
        let fallback = format!("Imported note {}", self.id);
        let title = self
            .body
            .trim_start_matches('\u{feff}')
            .lines()
            .find_map(|line| {
                line.trim_start()
                    .strip_prefix("# ")
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
            })
            .unwrap_or(&fallback)
            .chars()
            .take(160)
            .collect();
        NoteSummary {
            id: self.id,
            title,
            byte_count: self.body.len(),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u32,
    next_id: u64,
    notes: Vec<LibraryNote>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            version: 1,
            next_id: 1,
            notes: vec![],
        }
    }
}
fn validate_body(body: &str) -> Result<()> {
    if body.trim_start_matches('\u{feff}').trim().is_empty()
        || body.len() > MAX_NOTE_BYTES
        || body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(RescueError::Invalid("invalid Markdown copy"));
    }
    Ok(())
}
impl Snapshot {
    fn validate(&self) -> Result<()> {
        if self.version != 1 || self.next_id == 0 || self.notes.len() > MAX_NOTES {
            return Err(RescueError::Invalid("memory snapshot version or quota"));
        }
        let mut last = 0;
        let mut total = 0;
        for n in &self.notes {
            validate_body(&n.body)?;
            if n.id <= last || n.id >= self.next_id {
                return Err(RescueError::Invalid("memory note ID"));
            }
            last = n.id;
            total += n.body.len();
        }
        if total > MAX_TOTAL_BYTES {
            return Err(RescueError::Invalid("memory snapshot byte quota"));
        }
        Ok(())
    }
}
pub struct MemoryLibrary {
    root: PathBuf,
}
impl MemoryLibrary {
    /// Trust only the app's own private directory, not a provider path.
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }
    fn checked_root(&self) -> Result<PathBuf> {
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(RescueError::Invalid("memory root must be a directory"));
        }
        Ok(fs::canonicalize(&self.root)?)
    }
    fn lock(&self, root: &Path) -> Result<fs::File> {
        let file = open_regular(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false),
            &root.join(".memory-library.lock"),
        )?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if file.metadata()?.nlink() != 1 {
                return Err(RescueError::Invalid("memory lock hard link"));
            }
        }
        FileExt::lock_exclusive(&file)?;
        Ok(file)
    }
    fn load(&self, root: &Path) -> Result<Snapshot> {
        let file = match open_regular(fs::OpenOptions::new().read(true), &root.join(SNAPSHOT)) {
            Ok(f) => f,
            Err(RescueError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Snapshot::default());
            }
            Err(e) => return Err(e),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if file.metadata()?.nlink() != 1 {
                return Err(RescueError::Invalid("memory snapshot hard link"));
            }
        }
        let mut bytes = Vec::new();
        file.take(MAX_STORE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_STORE_BYTES {
            return Err(RescueError::Invalid("memory storage byte quota"));
        }
        let s: Snapshot = serde_json::from_slice(&bytes)?;
        s.validate()?;
        Ok(s)
    }
    fn save(&self, root: &Path, s: &Snapshot) -> Result<()> {
        s.validate()?;
        let bytes = serde_json::to_vec(s)?;
        if bytes.len() > MAX_STORE_BYTES {
            return Err(RescueError::Invalid("memory storage byte quota"));
        }
        let mut t = tempfile::NamedTempFile::new_in(root)?;
        t.write_all(&bytes)?;
        t.as_file().sync_all()?;
        t.persist(root.join(SNAPSHOT)).map_err(|e| e.error)?;
        #[cfg(unix)]
        fs::File::open(root)?.sync_all()?;
        Ok(())
    }
    /// Exact duplicates return the same stable ID and false (no write).
    pub fn import(&self, bytes: &[u8]) -> Result<(u64, bool)> {
        if bytes.len() > MAX_NOTE_BYTES {
            return Err(RescueError::Invalid("memory note byte quota"));
        }
        let body = std::str::from_utf8(bytes)
            .map_err(|_| RescueError::Invalid("Markdown copy must be UTF-8"))?;
        validate_body(body)?;
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let mut s = self.load(&root)?;
        if let Some(n) = s.notes.iter().find(|n| n.body == body) {
            return Ok((n.id, false));
        }
        let id = s.next_id;
        s.next_id = s
            .next_id
            .checked_add(1)
            .ok_or(RescueError::Invalid("memory note ID overflow"))?;
        s.notes.push(LibraryNote {
            id,
            body: body.into(),
        });
        self.save(&root, &s)?;
        Ok((id, true))
    }
    pub fn list(&self) -> Result<Vec<NoteSummary>> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        Ok(self
            .load(&root)?
            .notes
            .iter()
            .map(LibraryNote::summary)
            .collect())
    }
    pub fn get(&self, id: u64) -> Result<LibraryNote> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        self.load(&root)?
            .notes
            .into_iter()
            .find(|n| n.id == id)
            .ok_or(RescueError::Invalid("unknown memory note"))
    }
    pub fn remove(&self, id: u64) -> Result<()> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let mut s = self.load(&root)?;
        let pos = s
            .notes
            .iter()
            .position(|n| n.id == id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        s.notes.remove(pos);
        self.save(&root, &s)
    }
    pub fn search(&self, query: &str) -> Result<Vec<NoteSummary>> {
        let query = query.trim();
        if query.is_empty() || query.len() > 256 || query.chars().any(char::is_control) {
            return Err(RescueError::Invalid("memory search query"));
        }
        let q = query.to_lowercase();
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let s = self.load(&root)?;
        let mut ranked = s
            .notes
            .iter()
            .filter_map(|n| {
                let summary = n.summary();
                let title = summary.title.to_lowercase();
                let rank = if title == q {
                    0
                } else if title.starts_with(&q) {
                    1
                } else if title.contains(&q) {
                    2
                } else if n.body.to_lowercase().contains(&q) {
                    3
                } else {
                    return None;
                };
                Some((rank, summary))
            })
            .collect::<Vec<_>>();
        ranked.sort_by_key(|(rank, summary)| (*rank, summary.id));
        Ok(ranked.into_iter().map(|(_, summary)| summary).collect())
    }
}
#[derive(Clone, PartialEq, Eq)]
pub enum TitleResolution {
    Resolved(u64),
    Missing,
    Ambiguous(Vec<u64>),
}
#[derive(Clone, PartialEq, Eq)]
pub struct NoteLink {
    pub target: String,
    pub resolution: TitleResolution,
}
#[derive(Clone, PartialEq, Eq)]
pub struct LinkReport {
    pub links: Vec<NoteLink>,
    pub truncated: bool,
}
fn explicit_heading(body: &str) -> Option<&str> {
    body.trim_start_matches('\u{feff}')
        .lines()
        .find_map(|line| {
            line.trim_start()
                .strip_prefix("# ")
                .map(str::trim)
                .filter(|t| !t.is_empty())
        })
}
fn eligible_title(target: &str) -> bool {
    !target.is_empty() && target.len() <= 256 && !target.starts_with('.') && !target.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '[' | ']' | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) && Path::new(target).extension().is_none()
}
fn title_links(body: &str) -> (Vec<String>, bool) {
    let mut links: Vec<String> = vec![];
    let mut truncated = false;
    let mut fenced: Option<&str> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if fenced == Some(marker) {
                fenced = None;
            } else if fenced.is_none() {
                fenced = Some(marker);
            }
            continue;
        }
        if fenced.is_some() {
            continue;
        }
        let mut start = 0;
        while let Some(at) = line[start..].find("[[") {
            let at = start + at;
            let inner_start = at + 2;
            let Some(end) = line[inner_start..].find("]]") else {
                break;
            };
            let end = inner_start + end;
            let raw = &line[inner_start..end];
            if let Some(nested) = raw.rfind("[[") {
                start = inner_start + nested;
                continue;
            }
            start = end + 2;
            if line[..at].ends_with('!') || line[..at].ends_with('\\') {
                continue;
            }
            let target = raw
                .split('|')
                .next()
                .unwrap_or("")
                .split('#')
                .next()
                .unwrap_or("")
                .trim();
            if !eligible_title(target) || links.iter().any(|l| l == target) {
                continue;
            }
            if links.len() == 64 {
                truncated = true;
                return (links, truncated);
            }
            links.push(target.into());
        }
    }
    (links, truncated)
}
fn heading_index(s: &Snapshot) -> std::collections::BTreeMap<&str, Vec<u64>> {
    let mut index = std::collections::BTreeMap::<&str, Vec<u64>>::new();
    for note in &s.notes {
        if let Some(title) = explicit_heading(&note.body) {
            index.entry(title).or_default().push(note.id);
        }
    }
    index
}
fn resolve_title(
    index: &std::collections::BTreeMap<&str, Vec<u64>>,
    target: &str,
) -> TitleResolution {
    match index.get(target).map(Vec::as_slice).unwrap_or_default() {
        [] => TitleResolution::Missing,
        [id] => TitleResolution::Resolved(*id),
        ids => TitleResolution::Ambiguous(ids.to_vec()),
    }
}
impl MemoryLibrary {
    /// Resolve exact case-sensitive headings among local copies; never paths or remote URLs.
    pub fn links(&self, id: u64) -> Result<LinkReport> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let s = self.load(&root)?;
        let note = s
            .notes
            .iter()
            .find(|n| n.id == id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        let (targets, truncated) = title_links(&note.body);
        let index = heading_index(&s);
        let links = targets
            .into_iter()
            .map(|target| NoteLink {
                resolution: resolve_title(&index, &target),
                target,
            })
            .collect();
        Ok(LinkReport { links, truncated })
    }
    /// Return only unique, explicitly resolved references to this note.
    pub fn backlinks(&self, id: u64) -> Result<Vec<NoteSummary>> {
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let s = self.load(&root)?;
        let note = s
            .notes
            .iter()
            .find(|n| n.id == id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        let Some(heading) = explicit_heading(&note.body) else {
            return Ok(vec![]);
        };
        if resolve_title(&heading_index(&s), heading) != TitleResolution::Resolved(id) {
            return Ok(vec![]);
        }
        Ok(s.notes
            .iter()
            .filter(|n| {
                n.id != id
                    && title_links(&n.body)
                        .0
                        .iter()
                        .any(|target| target == heading)
            })
            .map(LibraryNote::summary)
            .collect())
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteComparison {
    pub exact_equal: bool,
    pub left_lines: usize,
    pub right_lines: usize,
    pub common_prefix_lines: usize,
    pub common_suffix_lines: usize,
    pub left_changed_lines: usize,
    pub right_changed_lines: usize,
    pub left_possible_markers: usize,
    pub right_possible_markers: usize,
}
fn marker_count(lines: &[&str]) -> usize {
    lines
        .iter()
        .filter(|line| {
            let line = line.trim_end_matches(['\r', '\n']);
            let Some(marker) = line.as_bytes().first().copied() else {
                return false;
            };
            if !matches!(marker, b'<' | b'|' | b'=' | b'>') {
                return false;
            }
            let width = line.as_bytes().iter().take_while(|c| **c == marker).count();
            if width < 7 {
                return false;
            }
            let rest = &line[width..];
            if marker == b'=' {
                rest.is_empty()
            } else {
                rest.is_empty() || rest.starts_with(' ')
            }
        })
        .count()
}
impl MemoryLibrary {
    /// Compare two selected private snapshots without writing or merging.
    /// The middle spans are not a minimal edit-distance diff.
    pub fn compare(&self, left_id: u64, right_id: u64) -> Result<NoteComparison> {
        if left_id == right_id {
            return Err(RescueError::Invalid("select two distinct copies"));
        }
        let root = self.checked_root()?;
        let _lock = self.lock(&root)?;
        let s = self.load(&root)?;
        let left = s
            .notes
            .iter()
            .find(|n| n.id == left_id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        let right = s
            .notes
            .iter()
            .find(|n| n.id == right_id)
            .ok_or(RescueError::Invalid("unknown memory note"))?;
        Ok(compare_bodies(&left.body, &right.body))
    }
}
fn compare_bodies(left: &str, right: &str) -> NoteComparison {
    let a: Vec<_> = left.split_inclusive('\n').collect();
    let b: Vec<_> = right.split_inclusive('\n').collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    NoteComparison {
        exact_equal: left == right,
        left_lines: a.len(),
        right_lines: b.len(),
        common_prefix_lines: prefix,
        common_suffix_lines: suffix,
        left_changed_lines: a.len() - prefix - suffix,
        right_changed_lines: b.len() - prefix - suffix,
        left_possible_markers: marker_count(&a),
        right_possible_markers: marker_count(&b),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_summarizes_middle_without_mutating_or_double_counting() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let left = b"# Plan\nsame\nold\ntail\n";
        let right = b"# Plan\nsame\nnew\nextra\ntail\n";
        let a = lib.import(left).unwrap().0;
        let b = lib.import(right).unwrap().0;
        let c = lib.compare(a, b).unwrap();
        assert!(!c.exact_equal);
        assert_eq!(
            (
                c.left_lines,
                c.right_lines,
                c.common_prefix_lines,
                c.common_suffix_lines,
                c.left_changed_lines,
                c.right_changed_lines
            ),
            (4, 5, 2, 1, 1, 2)
        );
        assert_eq!(lib.get(a).unwrap().body.as_bytes(), left);
        assert_eq!(lib.get(b).unwrap().body.as_bytes(), right);
        assert!(lib.compare(a, a).is_err());
        lib.remove(b).unwrap();
        assert!(lib.compare(a, b).is_err());
    }
    #[test]
    fn comparison_preserves_newlines_and_labels_only_possible_markers() {
        let equal = compare_bodies("a\n", "a\n");
        assert!(equal.exact_equal);
        assert_eq!(
            (
                equal.common_prefix_lines,
                equal.common_suffix_lines,
                equal.left_changed_lines
            ),
            (1, 0, 0)
        );
        let ending = compare_bodies("a\n", "a");
        assert!(!ending.exact_equal);
        assert_eq!(
            (ending.left_changed_lines, ending.right_changed_lines),
            (1, 1)
        );
        let inserted = compare_bodies("a\nb\n", "a\nb\nc\n");
        assert_eq!(
            (inserted.left_changed_lines, inserted.right_changed_lines),
            (0, 1)
        );
        let markers = compare_bodies(
            "<<<<<<< HEAD\r\nold\r\n=======\r\nnew\r\n>>>>>>> branch\r\n",
            "# Plan\n",
        );
        assert_eq!(markers.left_possible_markers, 3);
        assert_eq!(markers.right_possible_markers, 0);
        assert!(!compare_bodies("日本語\r\n", "日本語\n").exact_equal);
        assert_eq!(
            compare_bodies("========\n", "# note").left_possible_markers,
            1
        );
        let huge = "a\n".repeat(32768);
        assert!(compare_bodies(&huge, &huge).exact_equal);
    }
    #[test]
    fn title_links_exact_aliases_ambiguity_and_removal() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let a=lib.import(b"# A\n[[Guide|label]] [[Guide#Part]] [[Missing]] [[Twin]] [[guide]] [[#local]] ![[Guide]] [[Folder/Guide]] [[https://evil.test]]\n```\n[[Code]]\n```").unwrap().0;
        let g = lib.import(b"# Guide\nRead [[A]]").unwrap().0;
        let x = lib.import(b"# Twin\nOne").unwrap().0;
        let y = lib.import(b"# Twin\nTwo").unwrap().0;
        let report = lib.links(a).unwrap();
        assert!(!report.truncated);
        assert_eq!(report.links.len(), 4);
        assert!(report.links[0].resolution == TitleResolution::Resolved(g));
        assert!(report.links[1].resolution == TitleResolution::Missing);
        assert!(report.links[2].resolution == TitleResolution::Ambiguous(vec![x, y]));
        assert!(report.links[3].resolution == TitleResolution::Missing);
        assert_eq!(lib.backlinks(g).unwrap()[0].id, a);
        assert_eq!(lib.backlinks(a).unwrap()[0].id, g);
        lib.remove(x).unwrap();
        assert!(lib.links(a).unwrap().links[2].resolution == TitleResolution::Resolved(y));
        lib.remove(g).unwrap();
        assert!(lib.links(a).unwrap().links[0].resolution == TitleResolution::Missing);
    }
    #[test]
    fn title_link_cap_is_explicit() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let body = (0..65)
            .map(|i| format!("[[Note {i}]]"))
            .collect::<Vec<_>>()
            .join(" ");
        let id = lib.import(body.as_bytes()).unwrap().0;
        let report = lib.links(id).unwrap();
        assert!(report.truncated);
        assert_eq!(report.links.len(), 64);
    }
    #[test]
    fn selected_copies_persist_search_and_remove_without_reusing_ids() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        let bytes = "# Café\nPrivate text".as_bytes();
        let (a, true) = lib.import(bytes).unwrap() else {
            panic!()
        };
        assert_eq!(lib.import(bytes).unwrap(), (a, false));
        let lib = MemoryLibrary::new(root.path());
        assert_eq!(lib.search("CAFÉ").unwrap()[0].title, "Café");
        assert_eq!(lib.get(a).unwrap().body.as_bytes(), bytes);
        lib.remove(a).unwrap();
        assert!(lib.get(a).is_err());
        assert!(lib.import(b"Revised").unwrap().0 > a);
    }
    #[test]
    fn quotas_and_invalid_imports_preserve_existing_copies() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        assert!(lib.import(&[0xff]).is_err());
        assert!(lib.import(b"\0").is_err());
        assert!(lib.import(b" ").is_err());
        assert!(lib.import(&vec![b'a'; MAX_NOTE_BYTES + 1]).is_err());
        for i in 0..MAX_NOTES {
            let mut bytes = vec![b'a'; MAX_NOTE_BYTES];
            bytes[0] = b'A' + i as u8;
            lib.import(&bytes).unwrap();
        }
        assert!(lib.import(b"x").is_err());
        assert_eq!(lib.list().unwrap().len(), MAX_NOTES);
        lib.remove(1).unwrap();
        assert!(lib.import(b"x").is_ok());
    }
    #[test]
    fn concurrent_admission_never_exceeds_quota() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        for i in 0..MAX_NOTES - 1 {
            lib.import(format!("note {i}").as_bytes()).unwrap();
        }
        let barrier = std::sync::Barrier::new(2);
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| {
                barrier.wait();
                lib.import(b"writer one").is_ok()
            });
            let b = scope.spawn(|| {
                barrier.wait();
                lib.import(b"writer two").is_ok()
            });
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_ne!(a, b);
        assert_eq!(lib.list().unwrap().len(), MAX_NOTES);
    }
    #[test]
    fn corrupt_snapshot_fails_closed() {
        let root = tempfile::tempdir().unwrap();
        let lib = MemoryLibrary::new(root.path());
        fs::write(root.path().join(SNAPSHOT), b"{}").unwrap();
        assert!(lib.list().is_err());
        assert!(lib.import(b"x").is_err());
        assert_eq!(fs::read(root.path().join(SNAPSHOT)).unwrap(), b"{}");
    }
    #[cfg(unix)]
    #[test]
    fn symlink_and_hardlink_snapshots_rejected() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let external = other.path().join("note");
        fs::write(&external, b"{}").unwrap();
        symlink(&external, root.path().join(SNAPSHOT)).unwrap();
        let lib = MemoryLibrary::new(root.path());
        assert!(lib.import(b"x").is_err());
        fs::remove_file(root.path().join(SNAPSHOT)).unwrap();
        fs::hard_link(&external, root.path().join(SNAPSHOT)).unwrap();
        assert!(lib.import(b"x").is_err());
        assert_eq!(fs::read(&external).unwrap(), b"{}");
    }
}
