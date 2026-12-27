// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

const SCHEMAS: [u32; 2] = [1, 2];

#[derive(Debug, Clone)]
pub struct Manifest {
    pub mod_id: String,
    pub version: semver::Version,
    pub channel: Channel,
    pub released: String,
    pub commit: String,
    pub source: String,
    pub game_id: String,
    pub parts: Vec<Part>,
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Part {
    pub part: String,
    pub builds: Vec<GameBuild>,
    pub loader: Option<Loader>,
    pub files: Vec<ModFile>,
    #[serde(default)]
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Test,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GameBuild {
    pub version: String,
    pub files: Vec<KnownFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnownFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Loader {
    pub name: String,
    pub version: String,
    pub path: String,
    pub original: String,
    pub sha256: String,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub url: String,
}

#[derive(Deserialize)]
struct Head {
    #[serde(rename = "mod")]
    mod_id: String,
    version: semver::Version,
    channel: Channel,
    released: String,
    commit: String,
    source: String,
    game: Game,
    #[serde(default)]
    notes: String,
}

#[derive(Deserialize)]
struct Game {
    id: String,
}

#[derive(Deserialize)]
struct OnePart {
    game: PartName,
    builds: Vec<GameBuild>,
    loader: Option<Loader>,
    files: Vec<ModFile>,
    #[serde(default)]
    logs: Vec<String>,
}

#[derive(Deserialize)]
struct PartName {
    part: String,
}

#[derive(Deserialize)]
struct Parts {
    parts: Vec<Part>,
}

impl Manifest {
    pub fn from_value(value: &serde_json::Value) -> Result<Manifest, String> {
        fn read<'a, T: Deserialize<'a>>(value: &'a serde_json::Value) -> Result<T, String> {
            T::deserialize(value).map_err(|e| format!("manifest: {e}"))
        }
        let schema = value.get("schema").and_then(serde_json::Value::as_u64);
        let parts = match schema {
            Some(1) => {
                let one: OnePart = read(value)?;
                vec![Part {
                    part: one.game.part,
                    builds: one.builds,
                    loader: one.loader,
                    files: one.files,
                    logs: one.logs,
                }]
            }
            Some(2) => read::<Parts>(value)?.parts,
            Some(other) => {
                return Err(format!(
                    "manifest: schema {other} (this launcher reads {} and {})",
                    SCHEMAS[0], SCHEMAS[1]
                ));
            }
            None => return Err("manifest: no schema".into()),
        };
        let head: Head = read(value)?;
        let manifest = Manifest {
            mod_id: head.mod_id,
            version: head.version,
            channel: head.channel,
            released: head.released,
            commit: head.commit,
            source: head.source,
            game_id: head.game.id,
            parts,
            notes: head.notes,
        };
        manifest.check()?;
        if schema == Some(2) {
            manifest.check_parts()?;
        } else {
            manifest.check_folders()?;
        }
        Ok(manifest)
    }

    fn check(&self) -> Result<(), String> {
        for part in &self.parts {
            if part.builds.is_empty() {
                return Err("manifest: no supported game builds".into());
            }
            for file in part.builds.iter().flat_map(|b| &b.files) {
                check_sha256(&file.sha256)?;
            }
            if let Some(loader) = &part.loader {
                check_sha256(&loader.sha256)?;
            }
            for file in &part.files {
                check_sha256(&file.sha256)?;
            }
            for path in part.paths() {
                check_path(path)?;
            }
            let stock = part.builds.iter().flat_map(|b| &b.files).map(|f| &f.path);
            let loader = part.loader.iter().flat_map(|l| [&l.path, &l.original]);
            let taken: Vec<&String> = stock.chain(loader).collect();
            if let Some(f) = part
                .files
                .iter()
                .find(|f| taken.iter().any(|t| t.eq_ignore_ascii_case(&f.path)))
            {
                return Err(format!("manifest: {} is a file of the game, not the mod's", f.path));
            }
        }
        Ok(())
    }

    fn check_folders(&self) -> Result<(), String> {
        for part in &self.parts {
            let folder = format!("Game/{}/", part.part);
            if let Some(path) = part.paths().find(|p| !p.starts_with(&folder)) {
                return Err(format!("manifest: {path} isn't in {}'s folder", part.part));
            }
        }
        Ok(())
    }

    fn check_parts(&self) -> Result<(), String> {
        if self.parts.is_empty() {
            return Err("manifest: no parts".into());
        }
        let mut names = HashSet::new();
        let mut assets = std::collections::HashMap::new();
        for part in &self.parts {
            let name = &part.part;
            if !names.insert(name) {
                return Err(format!("manifest: the part {name} twice"));
            }
            let folder = format!("Game/{name}/");
            if let Some(path) = part.paths().find(|p| !p.starts_with(&folder)) {
                return Err(format!("manifest: {path} isn't in {name}'s folder"));
            }
            let loader = part.loader.as_ref().map(|l| l.path.as_str());
            for build in &part.builds {
                if !build.files.iter().any(|f| Some(f.path.as_str()) != loader) {
                    return Err(format!("manifest: {name}'s build {} names no exe", build.version));
                }
                if loader.is_some_and(|l| !build.files.iter().any(|f| f.path == l)) {
                    return Err(format!(
                        "manifest: {name}'s build {} doesn't name the file the loader replaces",
                        build.version
                    ));
                }
            }
            let downloads = part.files.iter().map(|f| (&f.url, &f.sha256));
            for (url, sha256) in downloads.chain(part.loader.iter().map(|l| (&l.url, &l.sha256))) {
                if assets.insert(url, sha256).is_some_and(|other| other != sha256) {
                    return Err(format!("manifest: two different files are called {url}"));
                }
            }
        }
        Ok(())
    }
}

impl Part {
    fn paths(&self) -> impl Iterator<Item = &str> {
        let builds = self.builds.iter().flat_map(|b| &b.files).map(|f| &f.path);
        let loader = self.loader.iter().flat_map(|l| [&l.path, &l.original]);
        let files = self.files.iter().map(|f| &f.path);
        builds.chain(loader).chain(files).chain(&self.logs).map(String::as_str)
    }

    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

pub fn part_folder(path: &str) -> &str {
    path.match_indices('/').nth(1).map_or(path, |(at, _)| &path[..at])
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

    fn schema2(parts: &[&str]) -> serde_json::Value {
        let part = |p: &&str| {
            serde_json::json!({
                "part": p,
                "builds": [{"version": "1", "files": [
                    {"path": format!("Game/{p}/x.exe"), "sha256": "a".repeat(64)},
                    {"path": format!("Game/{p}/bink.dll"), "sha256": "b".repeat(64)}]}],
                "loader": {"name": "proxy", "version": "1", "path": format!("Game/{p}/bink.dll"),
                           "original": format!("Game/{p}/bink_original.dll"), "sha256": "c".repeat(64), "url": "proxy"},
                "files": [{"path": format!("Game/{p}/m.asi"), "sha256": "d".repeat(64), "size": 3,
                           "url": format!("{p}-m.asi")}],
                "logs": [format!("Game/{p}/logs")]
            })
        };
        serde_json::json!({
            "schema": 2, "mod": "x", "version": "1.0.0", "channel": "stable", "released": "2026-12-22",
            "commit": "0".repeat(40), "source": "https://example.invalid/", "game": {"id": "me-le"},
            "parts": parts.iter().map(part).collect::<Vec<_>>()
        })
    }

    #[test]
    fn both_schemas_read_as_parts() {
        let m = Manifest::from_value(&schema2(&["ME1", "ME2", "ME3"])).unwrap();
        let names: Vec<&str> = m.parts.iter().map(|p| p.part.as_str()).collect();
        assert_eq!(names, ["ME1", "ME2", "ME3"]);
        assert_eq!(m.parts[2].logs, ["Game/ME3/logs"]);
        let mut one = schema2(&["ME1"]);
        let mut part = one["parts"][0].take();
        let top = one.as_object_mut().unwrap();
        top.remove("parts");
        top.insert("schema".into(), 1.into());
        top.insert("game".into(), serde_json::json!({"id": "me-le", "part": "ME1"}));
        for field in ["builds", "loader", "files", "logs"] {
            top.insert(field.into(), part[field].take());
        }
        let m = Manifest::from_value(&one).unwrap();
        assert_eq!((m.parts.len(), m.parts[0].part.as_str()), (1, "ME1"));
        assert_eq!(m.parts[0].files[0].path, "Game/ME1/m.asi");
        one["schema"] = 3.into();
        assert!(Manifest::from_value(&one).unwrap_err().contains("schema 3"));
    }

    #[test]
    fn a_releases_parts_dont_get_in_each_others_way() {
        type Break = fn(&mut serde_json::Value);
        let broken: [(&str, Break); 11] = [
            ("is a file of the game", |m| {
                m["parts"][1]["files"][0]["path"] = "Game/ME2/X.exe".into();
            }),
            ("is a file of the game", |m| {
                m["parts"][1]["files"][0]["path"] = "Game/ME2/bink_original.dll".into();
            }),
            ("no parts", |m| m["parts"] = serde_json::json!([])),
            ("the part ME1 twice", |m| m["parts"][1] = m["parts"][0].clone()),
            ("isn't in ME2's folder", |m| {
                m["parts"][1]["files"][0]["path"] = "Game/ME1/other.asi".into();
            }),
            ("isn't in ME2's folder", |m| {
                m["parts"][1]["loader"]["original"] = "Game/ME1/bink_original.dll".into();
            }),
            ("isn't in ME2's folder", |m| {
                m["parts"][1]["logs"] = serde_json::json!(["Game/ME20/logs"])
            }),
            ("names no exe", |m| {
                m["parts"][1]["builds"][0]["files"].as_array_mut().unwrap().remove(0);
            }),
            ("doesn't name the file the loader replaces", |m| {
                m["parts"][1]["builds"][0]["files"].as_array_mut().unwrap().remove(1);
            }),
            ("two different files are called ME1-m.asi", |m| {
                m["parts"][1]["files"][0]["url"] = "ME1-m.asi".into();
                m["parts"][1]["files"][0]["sha256"] = "e".repeat(64).into();
            }),
            ("no supported game builds", |m| {
                m["parts"][1]["builds"] = serde_json::json!([])
            }),
        ];
        for (reason, change) in broken {
            let mut raw = schema2(&["ME1", "ME2"]);
            change(&mut raw);
            let error = Manifest::from_value(&raw).unwrap_err();
            assert!(error.contains(reason), "{reason}: {error}");
        }
    }

    #[test]
    fn a_paths_part_is_its_first_two_folders() {
        assert_eq!(part_folder("Game/ME1/Binaries/Win64/x.dll"), "Game/ME1");
        assert_eq!(part_folder("Game/ME1"), "Game/ME1");
        assert_eq!(part_folder("x"), "x");
    }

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
