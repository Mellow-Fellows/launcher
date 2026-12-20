// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::manifest::KnownFile;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallRecord {
    pub version: String,
    pub files: Vec<KnownFile>,
    pub loader: Option<RecordedLoader>,
    pub dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub game: Vec<KnownFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_loader: Option<KeptLoader>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeptLoader {
    pub path: String,
    pub original: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stock: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedLoader {
    pub path: String,
    pub original: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stock: String,
}

pub struct Records {
    path: PathBuf,
    games: BTreeMap<String, BTreeMap<String, InstallRecord>>,
}

impl Records {
    pub fn load(path: PathBuf) -> Result<Records, String> {
        let games: BTreeMap<String, BTreeMap<String, InstallRecord>> = match fs::read_to_string(&path) {
            Ok(json) => serde_json::from_str(&json).map_err(|e| format!("{}: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        for record in games.values().flat_map(|mods| mods.values()) {
            let loader = record.loader.iter().flat_map(|l| [&l.path, &l.original]);
            let kept = record.kept_loader.iter().flat_map(|l| [&l.path, &l.original]);
            let game = record.game.iter().map(|f| &f.path);
            let paths = record
                .files
                .iter()
                .map(|f| &f.path)
                .chain(loader)
                .chain(kept)
                .chain(game);
            let paths = paths.chain(&record.dirs).chain(&record.logs);
            for p in paths {
                crate::manifest::check_path(p).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        Ok(Records { path, games })
    }

    pub fn versions(&self, mod_id: &str) -> Vec<semver::Version> {
        self.games
            .values()
            .filter_map(|mods| mods.get(mod_id))
            .filter_map(|record| record.version.parse().ok())
            .collect()
    }

    pub fn get(&self, game: &Path, mod_id: &str) -> Option<&InstallRecord> {
        self.games.get(&key(game))?.get(mod_id)
    }

    pub fn set(&mut self, game: &Path, mod_id: &str, record: Option<InstallRecord>) -> Result<(), String> {
        let key = key(game);
        match record {
            Some(record) => {
                self.games.entry(key).or_default().insert(mod_id.to_string(), record);
            }
            None => {
                if let Some(mods) = self.games.get_mut(&key) {
                    mods.remove(mod_id);
                    if mods.is_empty() {
                        self.games.remove(&key);
                    }
                }
            }
        }
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let json = serde_json::to_string_pretty(&self.games).map_err(|e| e.to_string())?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("{}: {e}", tmp.display()))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("{}: {e}", self.path.display()))
    }
}

fn key(game: &Path) -> String {
    fs::canonicalize(game)
        .unwrap_or_else(|_| game.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_installs_json_still_loads() {
        let dir = std::env::temp_dir().join(format!("mf-launcher-records-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("installs.json");
        let json = r#"{"/games/ME": {"me-coop": {"version": "1.2.0", "files": [], "loader": null, "dirs": []}}}"#;
        std::fs::write(&path, json).unwrap();
        let records = Records::load(path).unwrap();
        let record = records.get(Path::new("/games/ME"), "me-coop").unwrap();
        assert!(record.logs.is_empty());
        assert_eq!(records.versions("me-coop"), [semver::Version::new(1, 2, 0)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_record_with_a_path_outside_the_game_folder_is_refused() {
        let dir = std::env::temp_dir().join(format!("mf-launcher-records-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("installs.json");
        for bad in ["../../Windows/System32/x.dll", "C:/Windows/System32/x.dll", "/etc/x"] {
            let json = format!(
                r#"{{"/games/ME": {{"me-coop": {{"version": "1.2.0", "files": [{{"path": "{bad}", "sha256": ""}}],
                    "loader": null, "dirs": []}}}}}}"#
            );
            std::fs::write(&path, json).unwrap();
            assert!(Records::load(path.clone()).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
