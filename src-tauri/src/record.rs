// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::manifest::KnownFile;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct InstallRecord {
    pub version: String,
    pub files: Vec<KnownFile>,
    pub loaders: Vec<RecordedLoader>,
    pub dirs: Vec<String>,
    pub logs: Vec<String>,
    pub game: Vec<KnownFile>,
    pub kept_loaders: Vec<KeptLoader>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: String,
    files: Vec<KnownFile>,
    loader: Option<RecordedLoader>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    more_loaders: Vec<RecordedLoader>,
    dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    logs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    game: Vec<KnownFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kept_loader: Option<KeptLoader>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    more_kept_loaders: Vec<KeptLoader>,
}

impl From<Stored> for InstallRecord {
    fn from(s: Stored) -> InstallRecord {
        InstallRecord {
            version: s.version,
            files: s.files,
            loaders: s.loader.into_iter().chain(s.more_loaders).collect(),
            dirs: s.dirs,
            logs: s.logs,
            game: s.game,
            kept_loaders: s.kept_loader.into_iter().chain(s.more_kept_loaders).collect(),
        }
    }
}

impl From<InstallRecord> for Stored {
    fn from(r: InstallRecord) -> Stored {
        let (mut loaders, mut kept) = (r.loaders.into_iter(), r.kept_loaders.into_iter());
        Stored {
            version: r.version,
            files: r.files,
            loader: loaders.next(),
            more_loaders: loaders.collect(),
            dirs: r.dirs,
            logs: r.logs,
            game: r.game,
            kept_loader: kept.next(),
            more_kept_loaders: kept.collect(),
        }
    }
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
            let loader = record.loaders.iter().flat_map(|l| [&l.path, &l.original]);
            let kept = record.kept_loaders.iter().flat_map(|l| [&l.path, &l.original]);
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
    fn a_record_with_several_loaders_comes_back_and_reads_in_an_older_launcher() {
        let loader = |part: &str| RecordedLoader {
            path: format!("Game/{part}/bink2w64.dll"),
            original: format!("Game/{part}/bink2w64_original.dll"),
            sha256: "a".into(),
            stock: "b".into(),
        };
        let record = InstallRecord {
            version: "2.0.0".into(),
            files: Vec::new(),
            loaders: vec![loader("ME1"), loader("ME2"), loader("ME3")],
            dirs: Vec::new(),
            logs: Vec::new(),
            game: Vec::new(),
            kept_loaders: Vec::new(),
        };
        let json = serde_json::to_value(&record).unwrap();
        assert_eq!(json["loader"]["path"], "Game/ME1/bink2w64.dll");
        assert_eq!(serde_json::from_value::<InstallRecord>(json).unwrap(), record);
        let one = InstallRecord {
            loaders: vec![loader("ME1")],
            ..record
        };
        let json = serde_json::to_value(&one).unwrap();
        let mut fields: Vec<&String> = json.as_object().unwrap().keys().collect();
        fields.sort();
        assert_eq!(fields, ["dirs", "files", "loader", "version"]);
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
