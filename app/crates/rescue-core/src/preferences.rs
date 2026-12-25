//! Local UI-only settings. Nothing in this schema is a credential or a provider
//! connection. Store the file in a trusted Android app-private directory, not an
//! Obsidian vault. Last successful save wins; the file is replaced atomically.
use crate::{RescueError, Result, open_regular};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const SCHEMA: u32 = 1;
const MAX_BYTES: u64 = 1024;
// Dot-prefixed file cannot be recognized as a valid legacy project ID. Keep
// the settings namespace separate from project checkpoints and migration.
const FILE_NAME: &str = ".ui-preferences.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiPreferences {
    theme: ThemePreference,
}
impl UiPreferences {
    pub fn new(theme: ThemePreference) -> Self {
        Self { theme }
    }
    pub fn theme(&self) -> ThemePreference {
        self.theme
    }
    pub fn set_theme(&mut self, theme: ThemePreference) {
        self.theme = theme;
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiskPreferences {
    schema: u32,
    theme: ThemePreference,
}

/// App-private preferences. The directory must already exist and be under app
/// control for the duration of the operation. This is not a directory sandbox
/// against concurrent malicious renames. Android may provide a root with
/// symlinked ancestors; the root itself may not be a symbolic link.
pub struct PreferencesStore {
    root: PathBuf,
}
impl PreferencesStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }

    fn root(&self) -> Result<PathBuf> {
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(RescueError::Invalid("preferences root must be a directory"));
        }
        Ok(fs::canonicalize(&self.root)?)
    }

    /// Missing file yields a default; malformed, oversized, unsupported, or
    /// unreadable data is reported rather than silently clobbered/reset.
    pub fn load(&self) -> Result<UiPreferences> {
        let path = self.root()?.join(FILE_NAME);
        let Some(file) = existing_regular(&path)? else {
            return Ok(UiPreferences::default());
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(RescueError::Invalid("preferences file exceeds limit"));
        }
        let disk: DiskPreferences = serde_json::from_slice(&bytes)?;
        if disk.schema != SCHEMA {
            return Err(RescueError::Invalid("preferences schema"));
        }
        Ok(UiPreferences::new(disk.theme))
    }

    /// Explicit save. A same-directory temporary file and file sync avoid
    /// partial preference files; replacement never follows the old target.
    /// Existing corrupt data is refused, so an unwitting UI save cannot erase
    /// a newer schema or unreadable file. Explicit repair is a separate action.
    pub fn save(&self, preferences: &UiPreferences) -> Result<()> {
        let root = self.root()?;
        self.load()?;
        let disk = DiskPreferences {
            schema: SCHEMA,
            theme: preferences.theme(),
        };
        let bytes = serde_json::to_vec(&disk)?;
        let mut temporary = tempfile::NamedTempFile::new_in(&root)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(root.join(FILE_NAME))
            .map_err(|err| err.error)?;
        #[cfg(unix)]
        File::open(&root)?.sync_all()?;
        Ok(())
    }
}

fn existing_regular(path: &Path) -> Result<Option<File>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(RescueError::Invalid(
                "preferences target must be regular file",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let file = open_regular(OpenOptions::new().read(true), path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // A concurrent atomic replacement can detach this already-open
        // inode (nlink=0). It still holds the complete previous snapshot.
        if file.metadata()?.nlink() > 1 {
            return Err(RescueError::Invalid("preferences hard links not allowed"));
        }
    }
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_and_roundtrip_modes() {
        let root = tempfile::tempdir().unwrap();
        let store = PreferencesStore::new(root.path());
        assert_eq!(store.load().unwrap().theme(), ThemePreference::System);
        let mut preferences = UiPreferences::default();
        for theme in [
            ThemePreference::Dark,
            ThemePreference::Light,
            ThemePreference::System,
        ] {
            preferences.set_theme(theme);
            store.save(&preferences).unwrap();
            let reopened = PreferencesStore::new(root.path());
            assert_eq!(reopened.load().unwrap(), preferences);
        }
        assert_eq!(
            fs::read_to_string(root.path().join(FILE_NAME)).unwrap(),
            r#"{"schema":1,"theme":"system"}"#
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn preferences_namespace_does_not_collide_with_legacy_project_catalog() {
        use crate::{
            Project, Store,
            database::{DatabaseStore, ProjectSource},
        };
        let root = tempfile::tempdir().unwrap();
        let legacy = Store::new(root.path());
        let project = legacy
            .save(
                &Project::new("ui-preferences", "Legitimate project").unwrap(),
                None,
            )
            .unwrap();
        let legacy_path = root.path().join("ui-preferences.json");
        let original = fs::read(&legacy_path).unwrap();
        let preferences = PreferencesStore::new(root.path());
        assert_eq!(preferences.load().unwrap(), UiPreferences::default());
        preferences
            .save(&UiPreferences::new(ThemePreference::Dark))
            .unwrap();
        assert_eq!(fs::read(&legacy_path).unwrap(), original);
        let db = DatabaseStore::new(root.path());
        let before = db.list_projects().unwrap();
        assert!(before.unreadable.is_empty());
        assert_eq!(before.projects.len(), 1);
        assert_eq!(before.projects[0].id, "ui-preferences");
        assert_eq!(before.projects[0].source, ProjectSource::Legacy);
        assert_eq!(db.load("ui-preferences").unwrap(), project);
        let after = db.list_projects().unwrap();
        assert!(after.unreadable.is_empty());
        assert_eq!(after.projects.len(), 1);
        assert_eq!(after.projects[0].source, ProjectSource::Database);
        assert_eq!(preferences.load().unwrap().theme(), ThemePreference::Dark);
        assert_eq!(fs::read(&legacy_path).unwrap(), original);
    }

    #[test]
    fn concurrent_readers_and_writers_observe_complete_snapshots() {
        let root = tempfile::tempdir().unwrap();
        let store = PreferencesStore::new(root.path());
        store
            .save(&UiPreferences::new(ThemePreference::Dark))
            .unwrap();
        std::thread::scope(|scope| {
            for theme in [ThemePreference::Light, ThemePreference::Dark] {
                let store = &store;
                scope.spawn(move || {
                    for _ in 0..32 {
                        store.save(&UiPreferences::new(theme)).unwrap();
                    }
                });
            }
            for _ in 0..64 {
                assert!(matches!(
                    store.load().unwrap().theme(),
                    ThemePreference::Dark | ThemePreference::Light
                ));
            }
        });
        assert!(matches!(
            store.load().unwrap().theme(),
            ThemePreference::Dark | ThemePreference::Light
        ));
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn malformed_future_unknown_oversize_not_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(FILE_NAME);
        let store = PreferencesStore::new(root.path());
        let huge = vec![b' '; MAX_BYTES as usize + 1];
        for bytes in [
            b"{".as_slice(),
            br#"{"schema":2,"theme":"dark"}"#,
            br#"{"schema":1,"theme":"dark","api_key":"secret"}"#,
            br#"{"schema":1,"theme":"purple"}"#,
            br#"{"theme":"dark"}"#,
            br#"{"schema":1,"theme":"dark","theme":"light"}"#,
            &huge,
        ] {
            fs::write(&path, bytes).unwrap();
            assert!(store.load().is_err());
            assert!(store.save(&UiPreferences::default()).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn missing_root_and_directory_target_rejected() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");
        let store = PreferencesStore::new(&missing);
        assert!(store.load().is_err());
        assert!(store.save(&UiPreferences::default()).is_err());
        assert!(!missing.exists());
        fs::create_dir(root.path().join(FILE_NAME)).unwrap();
        let store = PreferencesStore::new(root.path());
        assert!(store.load().is_err());
        assert!(store.save(&UiPreferences::default()).is_err());
        assert!(root.path().join(FILE_NAME).is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_and_hard_links_are_never_read_or_clobbered() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim.json");
        let path = root.path().join(FILE_NAME);
        let valid = br#"{"schema":1,"theme":"dark"}"#;
        fs::write(&victim, valid).unwrap();
        let store = PreferencesStore::new(root.path());
        symlink(&victim, &path).unwrap();
        assert!(store.load().is_err());
        assert!(store.save(&UiPreferences::default()).is_err());
        assert_eq!(fs::read(&victim).unwrap(), valid);
        fs::remove_file(&path).unwrap();
        fs::hard_link(&victim, &path).unwrap();
        assert!(store.load().is_err());
        assert!(store.save(&UiPreferences::default()).is_err());
        assert_eq!(fs::read(&victim).unwrap(), valid);
        fs::remove_file(&path).unwrap();
        let root_link = root.path().join("alias");
        symlink(outside.path(), &root_link).unwrap();
        let unsafe_store = PreferencesStore::new(root_link);
        assert!(unsafe_store.load().is_err());
        assert!(unsafe_store.save(&UiPreferences::default()).is_err());
        assert!(!outside.path().join(FILE_NAME).exists());
    }
}
