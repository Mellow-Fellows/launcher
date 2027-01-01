// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::path::{Path, PathBuf};

use crate::actions::Busy;
use crate::files::CollectedLogs;
use crate::library::Sources;
use crate::settings::SettingsState;

pub const ID: &str = "eu.mellow-fellows.launcher";
pub const VERSION: &str = match option_env!("MF_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
pub const BUILD: &str = match option_env!("MF_BUILD") {
    Some(build) => build,
    None => "dev",
};

pub struct Launcher {
    pub dir: PathBuf,
    pub settings: SettingsState,
    pub sources: Sources,
    pub busy: Busy,
    pub collected: CollectedLogs,
}

impl Launcher {
    pub fn data_dir() -> Option<PathBuf> {
        Some(dirs::data_local_dir()?.join(ID))
    }

    pub fn load(dir: PathBuf) -> Launcher {
        Launcher {
            settings: SettingsState::load(dir.join("settings.json")),
            sources: Sources::new(dir.clone()),
            busy: Busy::default(),
            collected: CollectedLogs::default(),
            dir,
        }
    }
}

pub fn clear_leftovers(dir: &Path) {
    const WEB_VIEW: &[&str] = if cfg!(windows) {
        &["EBWebView"]
    } else {
        &[
            "CacheStorage",
            "WebKitCache",
            "hsts-storage.sqlite",
            "mediakeys",
            "storage",
            "localstorage",
            "databases",
        ]
    };
    let there: Vec<PathBuf> = WEB_VIEW
        .iter()
        .map(|name| dir.join(name))
        .filter(|p| p.exists())
        .collect();
    if there.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for path in there {
            let done = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            match done {
                Ok(()) => log!("removed the old web view's {}", path.display()),
                Err(e) => log!("the old web view's {} stays for now: {e}", path.display()),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_web_views_leftovers_go() {
        let dir = std::env::temp_dir().join(format!("mf-leftovers-{}", std::process::id()));
        let old = if cfg!(windows) { "EBWebView" } else { "WebKitCache" };
        std::fs::create_dir_all(dir.join(old).join("Version 17")).unwrap();
        std::fs::create_dir_all(dir.join("releases")).unwrap();
        std::fs::write(dir.join("installs.json"), "[]").unwrap();
        clear_leftovers(&dir);
        for _ in 0..200 {
            if !dir.join(old).exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!dir.join(old).exists());
        assert!(dir.join("releases").exists() && dir.join("installs.json").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
