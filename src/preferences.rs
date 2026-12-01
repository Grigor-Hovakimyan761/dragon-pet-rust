use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    #[default]
    Small,
    Medium,
    Large,
}

impl Size {
    pub fn logical(self) -> usize {
        match self {
            Self::Small => 190,
            Self::Medium => 260,
            Self::Large => 320,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Roaming {
    #[default]
    Roam,
    Stay,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preferences {
    pub size: Size,
    pub roaming: Roaming,
}

impl Preferences {
    fn parse(text: &str) -> Self {
        let mut preferences = Self::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "size" => {
                    preferences.size = match value.trim() {
                        "260" => Size::Medium,
                        "320" => Size::Large,
                        _ => Size::Small,
                    }
                }
                "roam" => {
                    preferences.roaming = match value.trim() {
                        "false" => Roaming::Stay,
                        _ => Roaming::Roam,
                    }
                }
                _ => {}
            }
        }
        preferences
    }
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn beside_executable(executable: &Path) -> Self {
        Self {
            path: executable.with_file_name("dragon-rust.ini"),
        }
    }

    pub fn load(&self) -> io::Result<Preferences> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(Preferences::parse(&text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, preferences: Preferences) -> io::Result<()> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temporary = self
            .path
            .with_extension(format!("ini.{}.{nonce}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| {
            writeln!(
                file,
                "size={}\nroam={}",
                preferences.size.logical(),
                preferences.roaming == Roaming::Roam
            )?;
            file.sync_all()?;
            drop(file);
            // Rename replaces an existing file on Windows; readers never see
            // a half-written selection, and failures preserve the old file.
            fs::rename(&temporary, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempStore {
        root: PathBuf,
        store: Store,
    }
    impl TempStore {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir()
                .join(format!("dragon-rust-prefs-{}-{nonce}", std::process::id()));
            fs::create_dir(&root).unwrap();
            Self {
                store: Store::beside_executable(&root.join("dragon-rust.exe")),
                root,
            }
        }
    }
    impl Drop for TempStore {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.store.path);
            let _ = fs::remove_dir(&self.store.path);
            fs::remove_dir(&self.root).unwrap();
        }
    }

    #[test]
    fn missing_or_invalid_preferences_use_small_and_roam_without_creating_a_file() {
        let temporary = TempStore::new();
        assert_eq!(temporary.store.load().unwrap(), Preferences::default());
        assert!(!temporary.store.path.exists());
        for text in ["", "garbage", "size=999\nroam=maybe", "size=-1\nroam=true"] {
            assert_eq!(Preferences::parse(text), Preferences::default());
        }
        assert_eq!(
            Preferences::parse("size=260\nroam=invalid").size,
            Size::Medium
        );
        assert_eq!(
            Preferences::parse("size=invalid\nroam=false").roaming,
            Roaming::Stay
        );
        assert_eq!(
            Preferences::parse("\u{feff}size = 320\r\nroam = false\r\nfuture=ignored"),
            Preferences {
                size: Size::Large,
                roaming: Roaming::Stay
            }
        );
    }

    #[test]
    fn every_choice_survives_reload_and_replaces_an_existing_file_atomically() {
        let temporary = TempStore::new();
        for size in [Size::Small, Size::Medium, Size::Large] {
            for roaming in [Roaming::Roam, Roaming::Stay] {
                let preferences = Preferences { size, roaming };
                temporary.store.save(preferences).unwrap();
                let reopened = Store::beside_executable(&temporary.root.join("dragon-rust.exe"));
                assert_eq!(reopened.load().unwrap(), preferences);
                assert_eq!(fs::read_dir(&temporary.root).unwrap().count(), 1);
            }
        }
    }

    #[test]
    fn failed_replacement_returns_an_error_and_removes_only_its_own_temporary_file() {
        let temporary = TempStore::new();
        fs::create_dir(&temporary.store.path).unwrap();
        assert!(temporary.store.save(Preferences::default()).is_err());
        assert!(temporary.store.path.is_dir());
        assert_eq!(fs::read_dir(&temporary.root).unwrap().count(), 1);
    }
}
