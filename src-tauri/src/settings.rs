// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::BTreeMap;
#[cfg(not(target_os = "macos"))]
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub welcome_done: bool,
    pub check_at_start: bool,
    pub test_builds: bool,
    pub folders: Vec<PathBuf>,
    pub private_repos: BTreeMap<String, String>,
    pub developer: bool,
    pub picked: BTreeMap<String, PathBuf>,
}

impl Settings {
    pub fn test_builds_for(&self, mod_id: &str) -> bool {
        self.test_builds || self.private_repos.get(mod_id).is_some_and(|r| !r.trim().is_empty())
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            welcome_done: false,
            check_at_start: true,
            test_builds: false,
            folders: Vec::new(),
            private_repos: BTreeMap::new(),
            developer: false,
            picked: BTreeMap::new(),
        }
    }
}

pub struct SettingsState {
    path: PathBuf,
    pub settings: Mutex<Settings>,
}

impl SettingsState {
    pub fn load(path: PathBuf) -> SettingsState {
        let settings = fs::read_to_string(&path)
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        SettingsState {
            path,
            settings: Mutex::new(settings),
        }
    }

    pub fn get(&self) -> Settings {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
        let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut settings);
        save(&self.path, &settings)?;
        Ok(settings.clone())
    }
}

fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn is_repo(repo: &str) -> bool {
    let ok = |part: &str| {
        !part.is_empty()
            && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            && part != "."
            && part != ".."
    };
    matches!(repo.split_once('/'), Some((owner, name)) if ok(owner) && ok(name))
}

#[cfg(not(target_os = "macos"))]
const SERVICE: &str = "eu.mellow-fellows.launcher";
const USER: &str = "github-token";

static STORE: OnceLock<Result<(), String>> = OnceLock::new();

fn credential_store() -> Result<(), String> {
    let open = || {
        #[cfg(windows)]
        let store = windows_native_keyring_store::Store::new();
        #[cfg(target_os = "macos")]
        let store = apple_native_keyring_store::keychain::Store::new();
        #[cfg(all(unix, not(target_os = "macos")))]
        let store = zbus_secret_service_keyring_store::Store::new();
        keyring_core::set_default_store(store.map_err(|e| format!("credential store: {e}"))?);
        Ok(())
    };
    STORE
        .get_or_init(|| {
            let opened = open();
            if let Err(e) = &opened {
                log!("no credential store, so no token for private builds: {e}");
            }
            opened
        })
        .clone()
}

pub fn credential_store_error() -> Option<String> {
    credential_store().err()
}

pub fn credential_store_name() -> &'static str {
    if cfg!(windows) {
        "the Windows Credential Manager (Windows Credentials › Generic Credentials)"
    } else if cfg!(target_os = "macos") {
        "your Mac's Keychain (Keychain Access › login)"
    } else {
        "your desktop's keyring (GNOME Keyring, KWallet or another Secret Service)"
    }
}

pub const ENTRY_NAME: &str = "Mellow Fellows Launcher: GitHub token";

fn entry() -> Result<keyring_core::Entry, String> {
    credential_store()?;
    let error = |e: keyring_core::Error| format!("credential store: {e}");
    #[cfg(windows)]
    let entry = keyring_core::Entry::new_with_modifiers(
        SERVICE,
        USER,
        &HashMap::from([("target", ENTRY_NAME), ("persistence", "Local")]),
    );
    #[cfg(target_os = "macos")]
    let entry = keyring_core::Entry::new(ENTRY_NAME, USER);
    #[cfg(all(unix, not(target_os = "macos")))]
    let entry = keyring_core::Entry::new_with_modifiers(SERVICE, USER, &HashMap::from([("label", ENTRY_NAME)]));
    entry.map_err(error)
}

pub fn token() -> Result<Option<String>, String> {
    match entry()?.get_password() {
        Ok(token) => Ok(Some(token).filter(|t| !t.is_empty())),
        Err(keyring_core::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("credential store: {e}")),
    }
}

pub fn set_token(token: Option<&str>) -> Result<(), String> {
    let entry = entry()?;
    let result = match token {
        Some(token) => entry.set_password(token),
        None => match entry.delete_credential() {
            Err(keyring_core::Error::NoEntry) => Ok(()),
            other => other,
        },
    };
    result.map_err(|e| format!("credential store: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_repository_brings_its_test_builds() {
        let mut settings = Settings::default();
        assert!(!settings.test_builds_for("me-coop"));
        settings
            .private_repos
            .insert("me-coop".into(), "someone/test-releases".into());
        assert!(settings.test_builds_for("me-coop"));
        assert!(!settings.test_builds_for("le2-coop"));
        settings.private_repos.insert("me-coop".into(), " ".into());
        assert!(!settings.test_builds_for("me-coop"));
        settings.test_builds = true;
        assert!(settings.test_builds_for("le2-coop"));
    }

    #[test]
    fn repos_are_owner_slash_name() {
        assert!(is_repo("Mellow-Fellows/me-coop"));
        assert!(is_repo("a_b/c.d"));
        for bad in ["", "me-coop", "a/b/c", "/b", "a/", "a/..", "a b/c", "a/b?x=1"] {
            assert!(!is_repo(bad), "{bad:?} passed");
        }
    }

    #[test]
    #[ignore]
    fn credential_store_here() {
        credential_store().unwrap();
        let entry = keyring_core::Entry::new("eu.mellow-fellows.launcher.test", "test").unwrap();
        let _ = token();
        entry.set_password("not a token").unwrap();
        assert_eq!(entry.get_password().unwrap(), "not a token");
        entry.delete_credential().unwrap();
        assert!(matches!(entry.get_password(), Err(keyring_core::Error::NoEntry)));
    }
}
