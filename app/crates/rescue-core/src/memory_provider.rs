//! One-shot provider-relative evidence for an explicitly selected SAF note.
//! No raw provider identifiers are stored. Evidence describes the reviewed
//! copy, not live source contents or Git/Obsidian vault registration.
use crate::{RescueError, Result, open_regular};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const KEY_FILE: &str = ".memory-provider-key";
type Key = [u8; 32];

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProviderEvidence {
    root_fingerprint: String,
    document_fingerprint: String,
    binding: String,
}

fn invalid() -> RescueError {
    RescueError::Invalid("invalid provider note evidence")
}

fn hash_fields(key: &Key, domain: &[u8], fields: &[&[u8]]) -> String {
    let mut hash = blake3::Hasher::new_keyed(key);
    hash.update(domain);
    for field in fields {
        hash.update(&(field.len() as u64).to_le_bytes());
        hash.update(field);
    }
    hash.finalize().to_hex().to_string()
}

fn valid_fingerprint(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

impl ProviderEvidence {
    pub(crate) fn prepare(
        key: &Key,
        authority: &str,
        root_id: &str,
        document_id: &str,
        path: &str,
        body: &str,
    ) -> Result<Self> {
        validate_ids(authority, root_id, document_id)?;
        let root_fingerprint = hash_fields(
            key,
            b"agent-rescue/provider-root/v1\0",
            &[authority.as_bytes(), root_id.as_bytes()],
        );
        let document_fingerprint = hash_fields(
            key,
            b"agent-rescue/provider-document/v1\0",
            &[
                authority.as_bytes(),
                root_id.as_bytes(),
                document_id.as_bytes(),
            ],
        );
        let mut evidence = Self {
            root_fingerprint,
            document_fingerprint,
            binding: String::new(),
        };
        // ID zero is reserved for an ephemeral review, and never valid for
        // a stored note. Consuming the review replaces it with a note-specific MAC.
        evidence.bind(key, 0, path, body);
        Ok(evidence)
    }

    pub(crate) fn bind(&mut self, key: &Key, id: u64, path: &str, body: &str) {
        self.binding = self.current_binding(key, id, path, body);
    }

    fn current_binding(&self, key: &Key, id: u64, path: &str, body: &str) -> String {
        hash_fields(
            key,
            b"agent-rescue/provider-copy-binding/v1\0",
            &[
                &id.to_le_bytes(),
                self.root_fingerprint.as_bytes(),
                self.document_fingerprint.as_bytes(),
                path.as_bytes(),
                body.as_bytes(),
            ],
        )
    }

    pub(crate) fn verify(&self, key: &Key, id: u64, path: &str, body: &str) -> Result<()> {
        if !valid_fingerprint(&self.root_fingerprint)
            || !valid_fingerprint(&self.document_fingerprint)
            || !valid_fingerprint(&self.binding)
            || self.binding != self.current_binding(key, id, path, body)
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub(crate) fn same_vault(&self, other: &Self) -> bool {
        self.root_fingerprint == other.root_fingerprint
    }
    pub(crate) fn same_document(&self, other: &Self) -> bool {
        self.same_vault(other) && self.document_fingerprint == other.document_fingerprint
    }
}

pub(crate) fn validate_ids(authority: &str, root_id: &str, document_id: &str) -> Result<()> {
    // Opaque provider IDs may contain separators and non-ASCII; they are not
    // parsed or opened as filesystem paths. Match Android's 4096 UTF-16 units.
    let valid_id =
        |id: &str| !id.is_empty() && id.len() <= 16_384 && id.encode_utf16().count() <= 4096;
    if authority.is_empty()
        || authority.len() > 255
        || !authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        || !valid_id(root_id)
        || !valid_id(document_id)
        || root_id == document_id
    {
        return Err(invalid());
    }
    Ok(())
}

fn read_key(root: &Path) -> Result<Key> {
    let file = open_regular(OpenOptions::new().read(true), &root.join(KEY_FILE))?;
    let metadata = file.metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 || metadata.mode() & 0o077 != 0 {
            return Err(invalid());
        }
    }
    if metadata.len() != 32 {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    file.take(33).read_to_end(&mut bytes)?;
    bytes.try_into().map_err(|_| invalid())
}

/// Caller holds the existing library lock. A new key is allowed only after
/// loading and validating the entire snapshot, including any existing evidence.
pub(crate) fn load_or_create_key(root: &Path) -> Result<Key> {
    match read_key(root) {
        Ok(key) => Ok(key),
        Err(RescueError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut key = [0; 32];
            getrandom::fill(&mut key).map_err(|_| invalid())?;
            let mut file = tempfile::NamedTempFile::new_in(root)?;
            file.write_all(&key)?;
            file.as_file().sync_all()?;
            file.persist_noclobber(root.join(KEY_FILE))
                .map_err(|e| e.error)?;
            #[cfg(unix)]
            fs::File::open(root)?.sync_all()?;
            Ok(key)
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn load_key(root: &Path) -> Result<Key> {
    read_key(root).map_err(|_| invalid())
}
