// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::catalog::{CATALOG, CatalogEntry};
use crate::manifest::{Channel, Manifest};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckError {
    pub offline: bool,
    pub reason: String,
}

impl From<String> for CheckError {
    fn from(reason: String) -> CheckError {
        CheckError { offline: false, reason }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    GitHub { repo: String, private: bool },
    Folder(PathBuf),
}

impl Origin {
    pub fn same(&self, other: &Origin) -> bool {
        match (self, other) {
            (Origin::GitHub { repo: a, private: p }, Origin::GitHub { repo: b, private: q }) => {
                p == q && a.eq_ignore_ascii_case(b)
            }
            (a, b) => a == b,
        }
    }
}

pub struct Want {
    pub mod_id: &'static str,
    pub game_id: &'static str,
    pub bare_tags: bool,
    pub installed: Vec<semver::Version>,
}

impl Want {
    pub fn of(entry: &CatalogEntry) -> Want {
        Want {
            mod_id: entry.id,
            game_id: entry.game_id,
            bare_tags: entry.bare_tags,
            installed: Vec::new(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Tag {
    Ours(Option<semver::Version>),
    Other,
    Unknown(Option<semver::Version>),
}

fn owner<'a>(tag: &str, mods: impl Iterator<Item = (&'a str, bool)>) -> Option<(&'a str, usize)> {
    mods.flat_map(|(id, bare)| {
        let prefixed = format!("{id}-v");
        let prefixed = tag.starts_with(&prefixed).then_some((id, prefixed.len()));
        let bare = (bare && tag.starts_with('v')).then_some((id, 1));
        prefixed.into_iter().chain(bare)
    })
    .max_by_key(|&(_, len)| len)
}

pub fn tag(tag: &str, want: &Want) -> Tag {
    let mods = CATALOG
        .iter()
        .map(|e| (e.id, e.bare_tags))
        .chain([(want.mod_id, want.bare_tags)]);
    match owner(tag, mods) {
        Some((id, len)) if id == want.mod_id => Tag::Ours(semver::Version::parse(&tag[len..]).ok()),
        Some(_) => Tag::Other,
        None => Tag::Unknown(semver::Version::parse(tag.trim_start_matches('v')).ok()),
    }
}

#[derive(Debug, Clone)]
pub struct Found {
    pub manifest: Manifest,
    pub raw: serde_json::Value,
    pub tag: String,
    pub prerelease: bool,
    pub key: String,
}

#[derive(Debug)]
pub struct Fetched {
    pub found: Vec<Found>,
    pub skipped: usize,
    pub foreign: usize,
    pub others: usize,
    pub cut_off: bool,
    pub rejected: Vec<(String, serde_json::Value)>,
}

#[derive(Debug)]
pub struct Rejected {
    pub reason: String,
    pub foreign: bool,
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

pub struct Failing {
    pub origin: Origin,
    pub error: CheckError,
}

impl ReleaseSource for Failing {
    fn origin(&self) -> Origin {
        self.origin.clone()
    }

    fn releases(&self, _: &Want, _: &Known) -> Result<Fetched, CheckError> {
        Err(self.error.clone())
    }

    fn fetch(&self, _: &Manifest, _: &str) -> Result<Vec<u8>, String> {
        Err(self.error.reason.clone())
    }
}

pub type Known = HashMap<String, serde_json::Value>;

pub trait ReleaseSource: Send + Sync {
    fn origin(&self) -> Origin;

    fn releases(&self, want: &Want, known: &Known) -> Result<Fetched, CheckError>;

    fn fetch(&self, release: &Manifest, url: &str) -> Result<Vec<u8>, String>;
}

pub fn judge(
    raw: &serde_json::Value,
    want: &Want,
    prerelease: bool,
    private: bool,
    seen: &HashSet<semver::Version>,
) -> Result<Manifest, Rejected> {
    let rejected = |reason: String, foreign: bool| Rejected { reason, foreign };
    let mut manifest = Manifest::from_value(raw).map_err(|e| rejected(e, false))?;
    if manifest.mod_id != want.mod_id {
        return Err(rejected(format!("a release of {}", manifest.mod_id), true));
    }
    if manifest.game_id != want.game_id {
        return Err(rejected(
            format!("for the game {}, not {}", manifest.game_id, want.game_id),
            true,
        ));
    }
    let known = |part: &str| crate::games::is_part(&manifest.game_id, part);
    if let Some(p) = manifest.parts.iter().find(|p| !known(&p.part)) {
        return Err(rejected(
            format!("for {}, which this launcher doesn't know", p.part),
            false,
        ));
    }
    if seen.contains(&manifest.version) {
        return Err(rejected(format!("a second release {}", manifest.version), false));
    }
    if private || prerelease {
        manifest.channel = Channel::Test;
    }
    Ok(manifest)
}

pub fn newest_first(found: &mut [Found]) {
    found.sort_by(|a, b| b.manifest.version.cmp(&a.manifest.version));
}

pub struct LocalDir {
    root: PathBuf,
}

impl LocalDir {
    pub fn new(root: PathBuf) -> LocalDir {
        LocalDir { root }
    }
}

impl ReleaseSource for LocalDir {
    fn origin(&self) -> Origin {
        Origin::Folder(self.root.clone())
    }

    fn releases(&self, want: &Want, _: &Known) -> Result<Fetched, CheckError> {
        let dir = self.root.join(want.mod_id);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Fetched {
                    found: Vec::new(),
                    skipped: 0,
                    foreign: 0,
                    others: 0,
                    cut_off: false,
                    rejected: Vec::new(),
                });
            }
            Err(e) => return Err(format!("{}: {e}", dir.display()).into()),
        };
        let (mut found, mut skipped, mut foreign, mut seen) = (Vec::new(), 0, 0, HashSet::new());
        for entry in entries {
            let folder = entry.map_err(|e| e.to_string())?.path();
            let path = folder.join("manifest.json");
            if !path.is_file() {
                continue;
            }
            let json = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let tag = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let judged = serde_json::from_str::<serde_json::Value>(&json)
                .map_err(|e| Rejected {
                    reason: format!("manifest: {e}"),
                    foreign: false,
                })
                .and_then(|raw| judge(&raw, want, false, false, &seen).map(|m| (m, raw)))
                .and_then(|(m, raw)| match m.version.to_string() == tag {
                    true => Ok((m, raw)),
                    false => Err(Rejected {
                        reason: format!("release {} in another version's folder", m.version),
                        foreign: false,
                    }),
                });
            match judged {
                Ok((manifest, raw)) => {
                    seen.insert(manifest.version.clone());
                    found.push(Found {
                        manifest,
                        raw,
                        tag,
                        prerelease: false,
                        key: String::new(),
                    });
                }
                Err(e) => {
                    log!("{}: skipped: {e}", path.display());
                    skipped += 1;
                    foreign += usize::from(e.foreign);
                }
            }
        }
        newest_first(&mut found);
        Ok(Fetched {
            found,
            skipped,
            foreign,
            others: 0,
            cut_off: false,
            rejected: Vec::new(),
        })
    }

    fn fetch(&self, release: &Manifest, url: &str) -> Result<Vec<u8>, String> {
        if url.is_empty() || url.contains(['/', '\\']) || url == "." || url == ".." {
            return Err(format!("{url:?} isn't a file name next to the manifest"));
        }
        let path = self
            .root
            .join(&release.mod_id)
            .join(release.version.to_string())
            .join(url);
        fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: &str, mod_id: &str) -> String {
        format!(
            r#"{{"schema": 1, "mod": "{mod_id}", "version": "{version}", "channel": "stable",
                "released": "2026-10-28", "commit": "{c}", "source": "https://example.invalid/",
                "game": {{"id": "me-le", "part": "ME1"}},
                "builds": [{{"version": "1", "files": [{{"path": "Game/ME1/a.exe", "sha256": "{h}"}}]}}],
                "loader": null, "files": [{{"path": "Game/ME1/m.dll", "sha256": "{h}", "size": 3, "url": "m.dll"}}]}}"#,
            c = "0".repeat(40),
            h = "a".repeat(64)
        )
    }

    const WANT: Want = Want {
        mod_id: "x",
        game_id: "me-le",
        bare_tags: true,
        installed: Vec::new(),
    };

    fn list(name: &str, releases: &[(&str, String)]) -> Result<(Vec<String>, usize), CheckError> {
        let root = std::env::temp_dir().join(format!("mf-launcher-test-{name}-{}", std::process::id()));
        for (dir, json) in releases {
            let path = root.join("x").join(dir);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("manifest.json"), json).unwrap();
        }
        let result = LocalDir::new(root.clone()).releases(&WANT, &Known::new());
        fs::remove_dir_all(&root).unwrap();
        let fetched = result?;
        Ok((
            fetched.found.iter().map(|f| f.manifest.version.to_string()).collect(),
            fetched.skipped,
        ))
    }

    #[test]
    fn local_dir_lists_newest_first() {
        let (versions, skipped) = list(
            "order",
            &[
                ("1.2.0", manifest("1.2.0", "x")),
                ("1.10.0", manifest("1.10.0", "x")),
                ("1.10.0-test.1", manifest("1.10.0-test.1", "x")),
            ],
        )
        .unwrap();
        assert_eq!(versions, ["1.10.0", "1.10.0-test.1", "1.2.0"]);
        assert_eq!(skipped, 0);
    }

    #[test]
    fn local_dir_skips_another_mods_release() {
        let (versions, skipped) = list(
            "other",
            &[("1.2.0", manifest("1.2.0", "x")), ("1.0.0", manifest("1.0.0", "y"))],
        )
        .unwrap();
        assert_eq!((versions, skipped), (vec!["1.2.0".to_string()], 1));
    }

    #[test]
    fn local_dir_skips_a_broken_manifest() {
        let releases = [
            ("1.2.0", manifest("1.2.0", "x")),
            ("1.3.0", "{ not json".to_string()),
            (
                "1.4.0",
                manifest("1.4.0", "x").replace("\"schema\": 1", "\"schema\": 3"),
            ),
            ("1.5.0", manifest("1.4.0", "x")),
        ];
        let (versions, skipped) = list("broken", &releases).unwrap();
        assert_eq!((versions, skipped), (vec!["1.2.0".to_string()], 3));
    }

    #[test]
    fn local_dir_without_the_mod_has_no_releases() {
        let source = LocalDir::new(std::env::temp_dir().join("mf-launcher-test-none"));
        assert!(source.releases(&WANT, &Known::new()).unwrap().found.is_empty());
    }

    #[test]
    fn a_tag_is_the_mod_with_the_longest_prefix() {
        let mods = [
            ("me-coop", true),
            ("me2-coop", false),
            ("me-coop-v2", false),
            ("vx", false),
        ];
        let of = |t: &str| owner(t, mods.iter().copied()).map(|(id, _)| id);
        assert_eq!(of("v1.0.0"), Some("me-coop"));
        assert_eq!(of("me-coop-v1.0.0"), Some("me-coop"));
        assert_eq!(of("me2-coop-v0.1.0"), Some("me2-coop"));
        assert_eq!(of("me-coop-v2-v1.0.0"), Some("me-coop-v2"));
        assert_eq!(of("vx-v1.0.0"), Some("vx"));
        assert_eq!(of("1.0.0"), None);
        assert_eq!(of("release-1"), None);
    }

    #[test]
    fn one_mod_at_most_has_bare_tags() {
        assert!(CATALOG.iter().filter(|e| e.bare_tags).count() <= 1);
    }

    #[test]
    fn a_tag_gives_this_mods_version() {
        let me = Want::of(&CATALOG[0]);
        assert_eq!(
            tag("v0.2.0-test.1", &me),
            Tag::Ours(Some("0.2.0-test.1".parse().unwrap()))
        );
        assert_eq!(tag("me-coop-v0.2.0", &me), Tag::Ours(Some("0.2.0".parse().unwrap())));
        assert_eq!(tag("vnext", &me), Tag::Ours(None));
        assert_eq!(tag("0.1.0", &me), Tag::Unknown(Some("0.1.0".parse().unwrap())));
        let other = Want {
            mod_id: "other",
            bare_tags: false,
            ..Want::of(&CATALOG[0])
        };
        assert_eq!(tag("other-v0.1.0", &other), Tag::Ours(Some("0.1.0".parse().unwrap())));
        assert_eq!(tag("v0.1.0", &other), Tag::Other);
        assert_eq!(tag("me-coop-v0.1.0", &other), Tag::Other);
    }

    #[test]
    fn a_part_this_launcher_doesnt_know_is_skipped() {
        let text = manifest("1.0.0", "x");
        for part in ["ME1", "ME2", "ME3"] {
            let mut raw: serde_json::Value =
                serde_json::from_str(&text.replace("Game/ME1/", &format!("Game/{part}/"))).unwrap();
            raw["game"]["part"] = part.into();
            assert!(judge(&raw, &WANT, false, false, &HashSet::new()).is_ok(), "{part}");
        }
        let mut raw: serde_json::Value = serde_json::from_str(&text).unwrap();
        raw["game"]["part"] = "ME2".into();
        assert!(judge(&raw, &WANT, false, false, &HashSet::new()).is_err());
        raw["game"]["part"] = "ME4".into();
        let e = judge(&raw, &WANT, false, false, &HashSet::new()).err().unwrap();
        assert!(!e.foreign, "ours, for a newer launcher: {e}");
    }

    #[test]
    #[ignore]
    fn local_dir_from_env() {
        let dir = std::env::var_os("MF_RELEASES_DIR").expect("MF_RELEASES_DIR not set");
        let mod_id = std::env::var("MF_MOD").unwrap_or_else(|_| "me-coop".into());
        let want = Want::of(CATALOG.iter().find(|e| e.id == mod_id).expect("MF_MOD: a catalog mod"));
        let fetched = LocalDir::new(PathBuf::from(dir))
            .releases(&want, &Known::new())
            .unwrap();
        assert!(!fetched.found.is_empty() && fetched.skipped == 0);
        for m in fetched.found.iter().map(|f| &f.manifest) {
            println!(
                "{} {:?} {}",
                m.version,
                m.channel,
                m.parts
                    .iter()
                    .map(|p| format!("{}: {} files, {} bytes", p.part, p.files.len(), p.size()))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
        }
    }
}
