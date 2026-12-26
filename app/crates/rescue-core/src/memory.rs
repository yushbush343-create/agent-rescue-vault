//! Bounded, read-only Markdown indexing. Only use a user-approved local vault.
//! No network access, secret extraction, or writes to the source vault.
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path},
};

const MAX_QUERY_BYTES: usize = 256;
const MAX_SEARCH_RESULTS: usize = 100;
const MAX_LINKS_PER_NOTE: usize = 4096;

/// Resource caps apply to one snapshot. They cannot exceed the hard limits.
#[derive(Debug, Clone, Copy)]
pub struct IndexLimits {
    pub max_notes: usize,
    pub max_note_bytes: usize,
    pub max_total_bytes: usize,
    pub max_entries: usize,
    pub max_depth: usize,
}

impl Default for IndexLimits {
    fn default() -> Self {
        Self {
            max_notes: 1024,
            max_note_bytes: 128 * 1024,
            max_total_bytes: 16 * 1024 * 1024,
            max_entries: 8192,
            max_depth: 16,
        }
    }
}

impl IndexLimits {
    fn validate(self) -> io::Result<Self> {
        if self.max_notes == 0
            || self.max_notes > 4096
            || self.max_note_bytes == 0
            || self.max_note_bytes > 1024 * 1024
            || self.max_total_bytes == 0
            || self.max_total_bytes > 32 * 1024 * 1024
            || self.max_entries == 0
            || self.max_entries > 32768
            || self.max_depth == 0
            || self.max_depth > 32
        {
            return Err(invalid("invalid vault index limits"));
        }
        Ok(self)
    }
}

/// An issue says which entry was skipped without returning possibly sensitive content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexIssue {
    pub path: String,
    pub reason: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    path: String,
    title: String,
    body: String,
    links: Vec<String>,
}

impl Note {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn body(&self) -> &str {
        &self.body
    }
    pub fn links(&self) -> &[String] {
        &self.links
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Resolved(String),
    Ambiguous(Vec<String>),
    Missing,
    Invalid,
}

#[derive(Debug)]
pub struct MemoryIndex {
    notes: BTreeMap<String, Note>,
    issues: Vec<IndexIssue>,
    truncated: bool,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// Paths use forward slashes and are relative to the vault. Reject ambiguous
/// components rather than normalizing traversal or Windows drive prefixes.
fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && !path
            .chars()
            .any(|c| c.is_control() || c == '\\' || c == ':')
        && path
            .split('/')
            .all(|c| !c.is_empty() && !c.starts_with('.') && c.len() <= 255)
}

fn note_path(relative: &Path) -> Option<String> {
    let mut segments = Vec::new();
    for part in relative.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        segments.push(part.to_str()?);
    }
    let result = segments.join("/");
    safe_path(&result).then_some(result)
}

fn is_markdown(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

fn title_for(path: &str, body: &str) -> String {
    let heading = body.lines().find_map(|line| {
        line.trim_start()
            .strip_prefix("# ")
            .map(str::trim)
            .filter(|h| !h.is_empty())
    });
    heading
        .unwrap_or_else(|| {
            Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(path)
        })
        .chars()
        .take(256)
        .collect()
}

fn wiki_links(body: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut start = 0;
    while let Some(at) = body[start..].find("[[") {
        let at = start + at;
        let inner_start = at + 2;
        let Some(end) = body[inner_start..].find("]]") else {
            break;
        };
        let end = inner_start + end;
        let embedded = body[..at].ends_with('!');
        let target = body[inner_start..end]
            .split('|')
            .next()
            .unwrap_or("")
            .trim();
        let target = target.split('#').next().unwrap_or("").trim();
        // Attachment embeds are not note links. Explicit .md links and
        // extensionless wiki links are retained. Ignore other file types.
        if !embedded
            && safe_path(target)
            && (Path::new(target).extension().is_none() || is_markdown(target))
            && !links.iter().any(|s| s == target)
        {
            links.push(target.to_owned());
            if links.len() == MAX_LINKS_PER_NOTE {
                break;
            }
        }
        start = end + 2;
    }
    links
}

impl MemoryIndex {
    pub fn build(root: impl AsRef<Path>, limits: IndexLimits) -> io::Result<Self> {
        let limits = limits.validate()?;
        let root = root.as_ref();
        let metadata = fs::symlink_metadata(root)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(invalid("vault must be a real directory"));
        }
        let root = root.canonicalize()?;
        let mut index = Self {
            notes: BTreeMap::new(),
            issues: Vec::new(),
            truncated: false,
        };
        let mut stack = vec![(root.clone(), 0usize)];
        let mut visited = 0usize;
        let mut consumed = 0usize;

        'walk: while let Some((directory, depth)) = stack.pop() {
            let mut entries = Vec::new();
            for entry in fs::read_dir(&directory)? {
                if visited >= limits.max_entries {
                    index.truncated = true;
                    break;
                }
                visited += 1;
                entries.push(entry?);
            }
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let file = entry.path();
                let relative = file
                    .strip_prefix(&root)
                    .map_err(|_| invalid("outside vault"))?;
                let Some(path) = note_path(relative) else {
                    continue;
                };
                let kind = entry.file_type()?;
                if kind.is_symlink() {
                    index.issues.push(IndexIssue {
                        path,
                        reason: "symlink skipped",
                    });
                    continue;
                }
                if kind.is_dir() {
                    if depth < limits.max_depth {
                        stack.push((file, depth + 1));
                    } else {
                        index.truncated = true;
                        index.issues.push(IndexIssue {
                            path,
                            reason: "depth limit",
                        });
                    }
                    continue;
                }
                if !kind.is_file() || !is_markdown(&path) {
                    continue;
                }
                if index.notes.len() >= limits.max_notes || consumed >= limits.max_total_bytes {
                    index.truncated = true;
                    break 'walk;
                }
                // Enumerating only regular files prevents FIFO/device hangs.
                // Canonicalization is a containment check, not a concurrent
                // attacker sandbox. The caller must own/control this vault.
                let metadata = fs::symlink_metadata(&file)?;
                if !metadata.is_file()
                    || metadata.file_type().is_symlink()
                    || !file.canonicalize()?.starts_with(&root)
                {
                    index.issues.push(IndexIssue {
                        path,
                        reason: "unsafe file skipped",
                    });
                    continue;
                }
                let remaining = limits.max_total_bytes - consumed;
                let cap = limits.max_note_bytes.min(remaining);
                if metadata.len() > cap as u64 {
                    if remaining < limits.max_note_bytes {
                        index.truncated = true
                    }
                    index.issues.push(IndexIssue {
                        path,
                        reason: "note exceeds byte budget",
                    });
                    continue;
                }
                let mut bytes = Vec::new();
                File::open(&file)?
                    .take(cap as u64 + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() > cap {
                    index.issues.push(IndexIssue {
                        path,
                        reason: "note exceeds byte budget",
                    });
                    continue;
                }
                // Count every byte read, including invalid UTF-8.
                consumed += bytes.len();
                let Ok(body) = String::from_utf8(bytes) else {
                    index.issues.push(IndexIssue {
                        path,
                        reason: "invalid UTF-8",
                    });
                    continue;
                };
                let title = title_for(&path, &body);
                let links = wiki_links(&body);
                index.notes.insert(
                    path.clone(),
                    Note {
                        path,
                        title,
                        body,
                        links,
                    },
                );
            }
            if visited >= limits.max_entries && !stack.is_empty() {
                index.truncated = true;
                break;
            }
        }
        Ok(index)
    }

    pub fn notes(&self) -> &BTreeMap<String, Note> {
        &self.notes
    }
    pub fn issues(&self) -> &[IndexIssue] {
        &self.issues
    }
    pub fn truncated(&self) -> bool {
        self.truncated
    }
    pub fn get(&self, path: &str) -> Option<&Note> {
        if !safe_path(path) {
            return None;
        }
        self.notes.get(path)
    }

    /// Deterministic lexical path order. An empty query is not an implicit vault dump.
    pub fn search(&self, query: &str, limit: usize) -> io::Result<Vec<&Note>> {
        let query = query.trim();
        if query.is_empty()
            || query.len() > MAX_QUERY_BYTES
            || limit == 0
            || limit > MAX_SEARCH_RESULTS
        {
            return Err(invalid("invalid search query or limit"));
        }
        let query = query.to_lowercase();
        Ok(self
            .notes
            .values()
            .filter(|n| {
                n.title.to_lowercase().contains(&query) || n.body.to_lowercase().contains(&query)
            })
            .take(limit)
            .collect())
    }

    /// Exact vault-relative path first (for explicit folders); otherwise
    /// prefer a sibling note and surface ambiguity instead of choosing a guess.
    pub fn resolve_link(&self, source: &str, target: &str) -> LinkTarget {
        if self.get(source).is_none() || !safe_path(target) {
            return LinkTarget::Invalid;
        }
        let target = if is_markdown(target) {
            target.to_string()
        } else {
            format!("{target}.md")
        };
        if target.contains('/') {
            return if self.notes.contains_key(&target) {
                LinkTarget::Resolved(target)
            } else {
                LinkTarget::Missing
            };
        }
        if let Some((parent, _)) = source.rsplit_once('/') {
            let sibling = format!("{parent}/{target}");
            if self.notes.contains_key(&sibling) {
                return LinkTarget::Resolved(sibling);
            }
        }
        if self.notes.contains_key(&target) {
            return LinkTarget::Resolved(target);
        }
        let candidates: Vec<_> = self
            .notes
            .keys()
            .filter(|p| p.rsplit('/').next() == Some(target.as_str()))
            .cloned()
            .collect();
        match candidates.len() {
            0 => LinkTarget::Missing,
            1 => LinkTarget::Resolved(candidates.into_iter().next().unwrap()),
            _ => LinkTarget::Ambiguous(candidates),
        }
    }
}

/// Ranked, bounded page of notes in this snapshot.
#[derive(Debug)]
pub struct SearchPage<'a> {
    pub matches: Vec<&'a Note>,
    pub total: usize,
}
impl MemoryIndex {
    pub fn search_page(
        &self,
        query: &str,
        offset: usize,
        limit: usize,
    ) -> io::Result<SearchPage<'_>> {
        let query = query.trim();
        if query.is_empty()
            || query.len() > MAX_QUERY_BYTES
            || query.chars().any(char::is_control)
            || limit == 0
            || limit > MAX_SEARCH_RESULTS
        {
            return Err(invalid("invalid search query or limit"));
        }
        let query = query.to_lowercase();
        let mut ranked: Vec<_> = self
            .notes
            .values()
            .filter_map(|n| {
                let title = n.title.to_lowercase();
                let rank = if title == query {
                    0
                } else if title.starts_with(&query) {
                    1
                } else if title.contains(&query) {
                    2
                } else if n.path.to_lowercase().contains(&query) {
                    3
                } else if n.body.to_lowercase().contains(&query) {
                    4
                } else {
                    return None;
                };
                Some((rank, n))
            })
            .collect();
        ranked.sort_by_key(|(rank, _)| *rank);
        let total = ranked.len();
        let matches = ranked
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(_, note)| note)
            .collect();
        Ok(SearchPage { matches, total })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };
    static COUNT: AtomicU64 = AtomicU64::new(0);
    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "rescue-memory-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
        fn add(&self, path: &str, data: impl AsRef<[u8]>) {
            let p = self.0.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn ranked_search_matches_paths_and_paginates_without_duplicates() {
        let f = Fixture::new();
        f.add("Z.md", "# Café\nExact title");
        f.add("B.md", "# Café notes");
        f.add("A.md", "# Café notes");
        f.add("Café/Plan.md", "# Plan");
        f.add("0.md", "# Other\nCafé body");
        let i = MemoryIndex::build(&f.0, IndexLimits::default()).unwrap();
        let a = i.search_page("CAFÉ", 0, 2).unwrap();
        let b = i.search_page("CAFÉ", 2, 3).unwrap();
        assert_eq!(a.total, 5);
        assert_eq!(b.total, 5);
        assert_eq!(
            a.matches.iter().map(|n| n.path()).collect::<Vec<_>>(),
            vec!["Z.md", "A.md"]
        );
        assert_eq!(
            b.matches.iter().map(|n| n.path()).collect::<Vec<_>>(),
            vec!["B.md", "Café/Plan.md", "0.md"]
        );
        assert!(
            i.search_page("café", usize::MAX, 1)
                .unwrap()
                .matches
                .is_empty()
        );
        assert!(i.search_page(" ", 0, 1).is_err());
        assert!(i.search_page("x\0", 0, 1).is_err());
        assert!(i.search_page("x", 0, 101).is_err());
    }
    #[test]
    fn entry_cap_preserves_collected_notes() {
        let f = Fixture::new();
        f.add("A.md", "# A");
        let limits = IndexLimits {
            max_entries: 1,
            ..IndexLimits::default()
        };
        let i = MemoryIndex::build(&f.0, limits).unwrap();
        assert_eq!(i.notes().len(), 1);
        assert!(!i.truncated());
        f.add("B.md", "# B");
        let i = MemoryIndex::build(&f.0, limits).unwrap();
        assert_eq!(i.notes().len(), 1);
        assert!(i.truncated());
    }

    #[test]
    fn indexes_only_markdown_and_resolves_links() {
        let f = Fixture::new();
        f.add(
            "Start.md",
            "# Welcome\n[[Nested/Guide|Guide]]\n![[diagram.png]]\n[[Missing]]",
        );
        f.add("Nested/Guide.md", "# Guide\nNotes");
        f.add("data.txt", "secret");
        f.add(".obsidian/Secrets.md", "secret");
        f.add(".git/Internal.md", "secret");
        let index = MemoryIndex::build(&f.0, IndexLimits::default()).unwrap();
        assert_eq!(index.notes().len(), 2);
        let n = index.get("Start.md").unwrap();
        assert_eq!(n.title(), "Welcome");
        assert_eq!(n.links(), &["Nested/Guide", "Missing"]);
        assert_eq!(
            index.resolve_link("Start.md", "Nested/Guide"),
            LinkTarget::Resolved("Nested/Guide.md".into())
        );
        assert_eq!(
            index.resolve_link("Start.md", "Missing"),
            LinkTarget::Missing
        );
    }

    #[test]
    fn disambiguates_basename_and_prefers_local_note() {
        let f = Fixture::new();
        f.add("A/Source.md", "[[Guide]]");
        f.add("A/Guide.md", "A");
        f.add("B/Guide.md", "B");
        f.add("Top.md", "[[Guide]]");
        let index = MemoryIndex::build(&f.0, IndexLimits::default()).unwrap();
        assert_eq!(
            index.resolve_link("A/Source.md", "Guide"),
            LinkTarget::Resolved("A/Guide.md".into())
        );
        assert_eq!(
            index.resolve_link("Top.md", "Guide"),
            LinkTarget::Ambiguous(vec!["A/Guide.md".into(), "B/Guide.md".into()])
        );
        assert_eq!(
            index.resolve_link("Top.md", "../Guide"),
            LinkTarget::Invalid
        );
    }

    #[test]
    fn safe_paths_and_limited_search() {
        let f = Fixture::new();
        f.add("B.md", "Café task");
        f.add("A.md", "Café task");
        let index = MemoryIndex::build(&f.0, IndexLimits::default()).unwrap();
        assert!(index.get("../A.md").is_none());
        assert!(index.get("/A.md").is_none());
        assert!(index.get("nested\\A.md").is_none());
        let matches = index.search("CAFÉ", 1).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].path(), "A.md");
        assert!(index.search("", 1).is_err());
    }

    #[test]
    fn rejects_oversized_and_invalid_utf8_notes_without_reading_binary_content() {
        let f = Fixture::new();
        f.add("Large.md", "x".repeat(40));
        f.add("Invalid.md", [0xff, 0xff]);
        f.add("Good.md", "# Small");
        let index = MemoryIndex::build(
            &f.0,
            IndexLimits {
                max_note_bytes: 32,
                ..IndexLimits::default()
            },
        )
        .unwrap();
        assert_eq!(index.notes().len(), 1);
        assert_eq!(index.issues().len(), 2);
    }

    #[test]
    fn reports_truncated_snapshots_and_rejects_unbounded_limits() {
        let f = Fixture::new();
        f.add("A.md", "alpha");
        f.add("B.md", "beta");
        let index = MemoryIndex::build(
            &f.0,
            IndexLimits {
                max_notes: 1,
                ..IndexLimits::default()
            },
        )
        .unwrap();
        assert!(index.truncated());
        assert_eq!(index.notes().keys().collect::<Vec<_>>(), vec!["A.md"]);
        assert!(
            MemoryIndex::build(
                &f.0,
                IndexLimits {
                    max_total_bytes: usize::MAX,
                    ..IndexLimits::default()
                }
            )
            .is_err()
        );
        assert!(index.search("alpha", 101).is_err());
    }

    #[test]
    fn preserves_original_content_and_removes_link_alias_and_fragment() {
        let f = Fixture::new();
        let data = "# Top level\n[[Guide#Heading|Read more]] [[Guide]]";
        f.add("A.md", data);
        f.add("Guide.md", "Guide");
        let index = MemoryIndex::build(&f.0, IndexLimits::default()).unwrap();
        let note = index.get("A.md").unwrap();
        assert_eq!(note.body(), data);
        assert_eq!(note.links(), &["Guide"]);
        assert_eq!(fs::read_to_string(f.0.join("A.md")).unwrap(), data);
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinked_paths() {
        let f = Fixture::new();
        let outside = Fixture::new();
        outside.add("Outside.md", "private");
        std::os::unix::fs::symlink(outside.0.join("Outside.md"), f.0.join("Linked.md")).unwrap();
        std::os::unix::fs::symlink(&outside.0, f.0.join("LinkedDir")).unwrap();
        let index = MemoryIndex::build(&f.0, IndexLimits::default()).unwrap();
        assert!(index.notes().is_empty());
        assert_eq!(index.issues().len(), 2);
    }
}
