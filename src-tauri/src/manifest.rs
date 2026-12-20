// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    #[serde(rename = "mod")]
    pub mod_id: String,
    pub version: semver::Version,
    pub channel: Channel,
    pub released: String,
    pub commit: String,
    pub source: String,
    pub game: Game,
    pub builds: Vec<GameBuild>,
    pub loader: Option<Loader>,
    pub files: Vec<ModFile>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Test,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub part: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameBuild {
    pub version: String,
    pub files: Vec<KnownFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnownFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Loader {
    pub name: String,
    pub version: String,
    pub path: String,
    pub original: String,
    pub sha256: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub url: String,
}

impl Manifest {
    pub fn from_value(value: &serde_json::Value) -> Result<Manifest, String> {
        let manifest = Manifest::deserialize(value).map_err(|e| format!("manifest: {e}"))?;
        manifest.check()?;
        Ok(manifest)
    }

    fn check(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!(
                "manifest: schema {} (this launcher reads {SCHEMA})",
                self.schema
            ));
        }
        if self.builds.is_empty() {
            return Err("manifest: no supported game builds".into());
        }
        let known = self.builds.iter().flat_map(|b| &b.files);
        for file in known {
            check_path(&file.path)?;
            check_sha256(&file.sha256)?;
        }
        if let Some(loader) = &self.loader {
            check_path(&loader.path)?;
            check_path(&loader.original)?;
            check_sha256(&loader.sha256)?;
        }
        for file in &self.files {
            check_path(&file.path)?;
            check_sha256(&file.sha256)?;
        }
        for path in &self.logs {
            check_path(path)?;
        }
        Ok(())
    }

    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

pub(crate) fn check_path(path: &str) -> Result<(), String> {
    let bad = path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains(':')
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        return Err(format!(
            "manifest: path {path:?} isn't a plain path inside the game folder"
        ));
    }
    Ok(())
}

fn check_sha256(hash: &str) -> Result<(), String> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err(format!("manifest: {hash:?} isn't a SHA-256 in lowercase hex"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_game_folder() {
        assert!(check_path("Game/ME1/Binaries/Win64/ASI/MECoopLoader.asi").is_ok());
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "Game/../../x",
            "Game//x",
            "Game/./x",
            "C:/x",
            "Game\\x",
            "Game/",
        ] {
            assert!(check_path(bad).is_err(), "{bad:?} passed");
        }
    }

    #[test]
    fn hashes_are_lowercase_sha256() {
        assert!(check_sha256(&"a".repeat(64)).is_ok());
        assert!(check_sha256(&"A".repeat(64)).is_err());
        assert!(check_sha256(&"a".repeat(63)).is_err());
    }
}
