// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::source::{Found, Known, Origin, Want, judge, newest_first};

const FORMAT: u32 = 1;
const MAX_SIZE: u64 = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct File {
    format: u32,
    source: Origin,
    checked: u64,
    releases: Vec<Kept>,
    #[serde(default)]
    rejected: Vec<Rejected>,
}

#[derive(Serialize, Deserialize)]
struct Rejected {
    key: String,
    manifest: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    tag: String,
    prerelease: bool,
    key: String,
    manifest: serde_json::Value,
}

fn path(dir: &Path, mod_id: &str) -> PathBuf {
    dir.join("releases").join(format!("{mod_id}.json"))
}

fn read(dir: &Path, mod_id: &str, origin: &Origin) -> Option<File> {
    let path = path(dir, mod_id);
    let size = fs::metadata(&path).ok()?.len();
    if size > MAX_SIZE {
        log!("{mod_id}: no kept releases: {} is {size} bytes", path.display());
        return None;
    }
    let file: File = match fs::read(&path).map(|bytes| serde_json::from_slice(&bytes)) {
        Ok(Ok(file)) => file,
        Ok(Err(e)) => {
            log!("{mod_id}: no kept releases: {}: {e}", path.display());
            return None;
        }
        Err(e) => {
            log!("{mod_id}: no kept releases: {}: {e}", path.display());
            return None;
        }
    };
    if file.format != FORMAT {
        log!("{mod_id}: no kept releases: format {}", file.format);
        return None;
    }
    if !file.source.same(origin) {
        log!("{mod_id}: the kept releases are from another source; not used");
        return None;
    }
    Some(file)
}

pub fn load(dir: &Path, want: &Want, origin: &Origin) -> Option<(Vec<Found>, u64)> {
    let file = read(dir, want.mod_id, origin)?;
    let private = matches!(origin, Origin::GitHub { private: true, .. });
    let (mut found, mut seen) = (Vec::new(), HashSet::new());
    for kept in file.releases {
        match judge(&kept.manifest, want, kept.prerelease, private, &seen) {
            Ok(manifest) => {
                seen.insert(manifest.version.clone());
                found.push(Found {
                    manifest,
                    raw: kept.manifest,
                    tag: kept.tag,
                    prerelease: kept.prerelease,
                    key: kept.key,
                });
            }
            Err(e) => log!("{}: kept release {} dropped: {e}", want.mod_id, kept.tag),
        }
    }
    newest_first(&mut found);
    Some((found, file.checked))
}

pub fn known(dir: &Path, mod_id: &str, origin: &Origin) -> Known {
    read(dir, mod_id, origin)
        .map(|file| {
            let kept = file.releases.into_iter().map(|k| (k.key, k.manifest));
            let rejected = file.rejected.into_iter().map(|r| (r.key, r.manifest));
            kept.chain(rejected).filter(|(key, _)| !key.is_empty()).collect()
        })
        .unwrap_or_default()
}

pub fn save(
    dir: &Path,
    mod_id: &str,
    origin: &Origin,
    checked: u64,
    found: &[Found],
    rejected: &[(String, serde_json::Value)],
) -> Result<(), String> {
    let file = File {
        format: FORMAT,
        source: origin.clone(),
        checked,
        releases: found
            .iter()
            .map(|f| Kept {
                tag: f.tag.clone(),
                prerelease: f.prerelease,
                key: f.key.clone(),
                manifest: f.raw.clone(),
            })
            .collect(),
        rejected: rejected
            .iter()
            .map(|(key, manifest)| Rejected {
                key: key.clone(),
                manifest: manifest.clone(),
            })
            .collect(),
    };
    let path = path(dir, mod_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let json = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    const WANT: Want = Want {
        mod_id: "x",
        game_id: "me-le",
        part: "ME1",
        bare_tags: true,
        installed: Vec::new(),
    };

    fn origin(repo: &str) -> Origin {
        Origin::GitHub {
            repo: repo.into(),
            private: false,
        }
    }

    fn found(version: &str) -> Found {
        let raw = serde_json::json!({
            "schema": 1, "mod": "x", "version": version, "channel": "stable",
            "released": "2026-10-28", "commit": "0".repeat(40), "source": "https://example.invalid/",
            "game": {"id": "me-le", "part": "ME1"},
            "builds": [{"version": "1", "files": [{"path": "Game/a.exe", "sha256": "a".repeat(64)}]}],
            "loader": null,
            "files": [{"path": "Game/m.dll", "sha256": "a".repeat(64), "size": 3, "url": "m.dll"}],
            "aFieldOfANewerLauncher": true
        });
        Found {
            manifest: Manifest::from_value(&raw).unwrap(),
            raw,
            tag: format!("v{version}"),
            prerelease: false,
            key: format!("{version}@2026-10-28"),
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mf-launcher-kept-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn versions(found: &[Found]) -> Vec<String> {
        found.iter().map(|f| f.manifest.version.to_string()).collect()
    }

    #[test]
    fn kept_releases_come_back_next_session() {
        let dir = folder("back");
        let rejected = vec![("9@2026".to_string(), serde_json::json!({"schema": 2}))];
        save(
            &dir,
            "x",
            &origin("a/b"),
            1234,
            &[found("1.3.0"), found("1.2.0")],
            &rejected,
        )
        .unwrap();
        let (kept, checked) = load(&dir, &WANT, &origin("a/b")).unwrap();
        assert_eq!((versions(&kept), checked), (vec!["1.3.0".into(), "1.2.0".into()], 1234));
        assert_eq!(kept[0].raw["aFieldOfANewerLauncher"], true);
        assert_eq!(known(&dir, "x", &origin("a/b")).len(), 3);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn kept_releases_of_another_source_are_not_used() {
        let dir = folder("other");
        save(&dir, "x", &origin("Mellow-Fellows/me-coop"), 1, &[found("1.3.0")], &[]).unwrap();
        assert!(load(&dir, &WANT, &origin("someone/me-coop-fork")).is_none());
        assert!(known(&dir, "x", &origin("a/b")).is_empty());
        let private = Origin::GitHub {
            repo: "Mellow-Fellows/me-coop".into(),
            private: true,
        };
        assert!(load(&dir, &WANT, &private).is_none());
        assert!(load(&dir, &WANT, &origin("mellow-fellows/ME-Coop")).is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_kept_file_is_ignored() {
        let dir = folder("damaged");
        save(&dir, "x", &origin("a/b"), 1, &[found("1.3.0")], &[]).unwrap();
        let good = fs::read_to_string(path(&dir, "x")).unwrap();
        for damaged in [
            &good[..good.len() / 2],
            "",
            "garbage",
            &good.replace("\"format\": 1", "\"format\": 2"),
        ] {
            fs::write(path(&dir, "x"), damaged).unwrap();
            assert!(load(&dir, &WANT, &origin("a/b")).is_none(), "{damaged:.40}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_kept_release_that_no_longer_checks_is_dropped() {
        let dir = folder("dropped");
        let mut bad = found("1.4.0");
        bad.raw["files"][0]["path"] = "../outside.dll".into();
        save(&dir, "x", &origin("a/b"), 1, &[bad, found("1.3.0")], &[]).unwrap();
        let (kept, _) = load(&dir, &WANT, &origin("a/b")).unwrap();
        assert_eq!(versions(&kept), ["1.3.0"]);
        fs::remove_dir_all(&dir).unwrap();
    }
}
