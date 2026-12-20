// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::manifest::{KnownFile, Manifest};
use crate::record::{InstallRecord, KeptLoader, RecordedLoader};
use crate::source::ReleaseSource;
use crate::state::{self, LoaderState};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Download,
    Check,
    Loader,
    Files,
    Done,
}

pub fn install(
    game: &Path,
    source: &dyn ReleaseSource,
    release: &Manifest,
    previous: Option<&InstallRecord>,
    pending: &mut dyn FnMut(&InstallRecord) -> Result<(), String>,
    progress: &mut dyn FnMut(Step),
) -> Result<InstallRecord, String> {
    let build = state::supported_build(game, release).ok_or("this release doesn't support this game version")?;

    progress(Step::Download);
    let loader_state = release.loader.as_ref().map(|l| state::loader_state(game, l, build));
    if loader_state == Some(LoaderState::Unknown) {
        let path = &release.loader.as_ref().unwrap().path;
        return Err(format!(
            "{path} is neither the game's own file nor an ASI loader we know; nothing was changed"
        ));
    }
    let mut files = Vec::new();
    for file in &release.files {
        files.push(source.fetch(release, &file.url)?);
    }
    let loader = match (&release.loader, loader_state) {
        (Some(l), Some(LoaderState::Undone | LoaderState::Missing)) => Some((l, source.fetch(release, &l.url)?)),
        _ => None,
    };
    progress(Step::Check);
    for (file, data) in release.files.iter().zip(&files) {
        check(data, &file.sha256, &file.path)?;
    }
    if let Some((l, data)) = &loader {
        check(data, &l.sha256, &l.path)?;
        let original = game.join(&l.original);
        let stock = build.files.iter().find(|f| f.path == l.path).map(|f| f.sha256.as_str());
        if original.exists() && state::sha256_file(&original).ok().as_deref() != stock {
            return Err(format!(
                "{} is there and isn't the game's own file; nothing was changed",
                l.original
            ));
        }
    }

    let stock_hash = || {
        let loader = release.loader.as_ref()?;
        Some(build.files.iter().find(|f| f.path == loader.path)?.sha256.clone())
    };
    let new_loader = loader.as_ref().map(|(l, _)| RecordedLoader {
        path: l.path.clone(),
        original: l.original.clone(),
        sha256: l.sha256.clone(),
        stock: stock_hash().unwrap_or_default(),
    });
    let previous_loader = previous.and_then(|p| p.loader.clone()).filter(|l| {
        let stock = stock_hash();
        new_loader.is_some() || stock.is_some() && state::sha256_file(&game.join(&l.original)).ok() == stock
    });
    let mut dirs = previous.map(|p| p.dirs.clone()).unwrap_or_default();
    let mut planned = dirs.clone();
    for file in &release.files {
        missing_parents(game, &file.path, &mut planned);
    }
    let mut known: Vec<KnownFile> = known_files(release);
    for old in previous.iter().flat_map(|p| &p.files) {
        if !known.iter().any(|f| f.path == old.path) {
            known.push(old.clone());
        }
    }
    let game_files: Vec<KnownFile> = build
        .files
        .iter()
        .filter(|f| release.loader.as_ref().is_none_or(|l| f.path != l.path))
        .cloned()
        .collect();
    let kept_loader = match (&release.loader, &new_loader, &previous_loader) {
        (Some(l), None, None) => Some(KeptLoader {
            path: l.path.clone(),
            original: l.original.clone(),
            stock: stock_hash().unwrap_or_default(),
        }),
        _ => None,
    };
    pending(&InstallRecord {
        version: release.version.to_string(),
        files: known,
        loader: new_loader.clone().or_else(|| previous_loader.clone()),
        dirs: planned,
        logs: release.logs.clone(),
        game: game_files.clone(),
        kept_loader: kept_loader.clone(),
    })?;

    progress(Step::Loader);
    if loader.is_none() {
        log!("loader: kept as it is ({loader_state:?})");
    }
    let mut recorded_loader = previous_loader;
    if let Some((l, data)) = loader {
        let path = game.join(&l.path);
        let original = game.join(&l.original);
        if original.exists() {
            write(&path, &data)?;
            log!(
                "loader: {} put in, the game's own file already at {}",
                l.name,
                l.original
            );
        } else {
            fs::rename(&path, &original).map_err(|e| io_error(&l.path, e))?;
            if let Err(e) = write(&path, &data) {
                let back = fs::rename(&original, &path);
                log!(
                    "loader: writing {} failed ({e}); the game's own file put back: {back:?}",
                    l.path
                );
                return Err(e);
            }
            log!(
                "loader: {} {} put in, the game's own file renamed to {}",
                l.name,
                l.version,
                l.original
            );
        }
        recorded_loader = new_loader;
    }

    progress(Step::Files);
    for (file, data) in release.files.iter().zip(&files) {
        create_parents(game, &file.path, &mut dirs)?;
        write(&game.join(&file.path), data)?;
    }
    if let Some(previous) = previous {
        for old in &previous.files {
            if !release.files.iter().any(|f| f.path == old.path) {
                remove(game, &old.path)?;
            }
        }
    }
    log!("v{}: {} files written", release.version, release.files.len());
    progress(Step::Done);
    Ok(InstallRecord {
        version: release.version.to_string(),
        files: known_files(release),
        loader: recorded_loader,
        dirs,
        logs: release.logs.clone(),
        game: game_files,
        kept_loader,
    })
}

pub fn uninstall(game: &Path, record: Option<&InstallRecord>, releases: &[Manifest]) -> Result<(), String> {
    let restore = restores_loader(game, record, releases);
    let files: Vec<&str> = match record {
        Some(record) => record.files.iter().map(|f| f.path.as_str()).collect(),
        None => releases
            .iter()
            .flat_map(|r| &r.files)
            .filter(|f| state::sha256_file(&game.join(&f.path)).ok().as_deref() == Some(f.sha256.as_str()))
            .map(|f| f.path.as_str())
            .collect(),
    };
    if record.is_none() && files.is_empty() {
        return Err(
            "These files don't match any of our releases, so we can't tell which are the mod's; nothing \
                    was removed."
                .into(),
        );
    }
    for path in files {
        remove(game, path)?;
    }
    let Some(record) = record else { return Ok(()) };
    for dir in record.dirs.iter().rev() {
        let _ = fs::remove_dir(game.join(dir));
    }
    if let Some(l) = record.loader.as_ref().filter(|_| restore) {
        fs::rename(game.join(&l.original), game.join(&l.path)).map_err(|e| format!("{}: {e}", l.original))?;
        log!("uninstall: the game's own {} is back", l.path);
    } else {
        log!("uninstall: the loader stays (ours: {})", record.loader.is_some());
    }
    Ok(())
}

pub fn restores_loader(game: &Path, record: Option<&InstallRecord>, releases: &[Manifest]) -> bool {
    let Some(record) = record else { return false };
    let Some(l) = &record.loader else { return false };
    let stock: Vec<&str> = match l.stock.as_str() {
        "" => releases
            .iter()
            .flat_map(|r| &r.builds)
            .flat_map(|b| &b.files)
            .filter(|f| f.path == l.path)
            .map(|f| f.sha256.as_str())
            .collect(),
        stock => vec![stock],
    };
    let original = state::sha256_file(&game.join(&l.original)).ok();
    if !original.as_deref().is_some_and(|o| stock.contains(&o)) {
        return false;
    }
    let path = game.join(&l.path);
    match state::sha256_file(&path).ok() {
        None => true,
        Some(current) => current == l.sha256 && !other_plugins(game, &path, record),
    }
}

fn other_plugins(game: &Path, loader: &Path, record: &InstallRecord) -> bool {
    let Some(dir) = loader.parent().map(|p| p.join("ASI")) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(dir) else { return false };
    entries.flatten().any(|e| {
        let path = e.path();
        let asi = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("asi"));
        asi && !record.files.iter().any(|f| game.join(&f.path) == path)
    })
}

fn check(data: &[u8], sha256: &str, path: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    if format!("{:x}", Sha256::digest(data)) != sha256 {
        return Err(format!(
            "the download of {path} doesn't match its checksum; nothing was changed"
        ));
    }
    Ok(())
}

fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".mf-new");
    fs::write(&tmp, data).map_err(|e| format!("{}: {e}", path.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io_error(&path.display().to_string(), e)
    })
}

fn remove(game: &Path, path: &str) -> Result<(), String> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    match fs::remove_file(game.join(path)) {
        Err(e) if !matches!(e.kind(), NotFound | NotADirectory) => Err(io_error(path, e)),
        _ => Ok(()),
    }
}

fn io_error(path: &str, error: std::io::Error) -> String {
    if cfg!(windows)
        && (error.kind() == std::io::ErrorKind::PermissionDenied || matches!(error.raw_os_error(), Some(32 | 33)))
    {
        log!("{path}: {error}");
        return "A game file is in use. Close the game and any mod tools, then try again.".into();
    }
    format!("{path}: {error}")
}

fn known_files(release: &Manifest) -> Vec<KnownFile> {
    release
        .files
        .iter()
        .map(|f| KnownFile {
            path: f.path.clone(),
            sha256: f.sha256.clone(),
        })
        .collect()
}

fn missing_parents(game: &Path, path: &str, dirs: &mut Vec<String>) {
    let parts: Vec<&str> = path.split('/').collect();
    for depth in 1..parts.len() {
        let dir = parts[..depth].join("/");
        if !game.join(&dir).is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
}

fn create_parents(game: &Path, path: &str, dirs: &mut Vec<String>) -> Result<(), String> {
    let parts: Vec<&str> = path.split('/').collect();
    for depth in 1..parts.len() {
        let dir = parts[..depth].join("/");
        if !game.join(&dir).is_dir() {
            fs::create_dir(game.join(&dir)).map_err(|e| format!("{dir}: {e}"))?;
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::*;
    use crate::manifest::{Channel, Game, GameBuild, Loader, ModFile};
    use crate::state::ModState;

    const EXE: &str = "Game/Win64/Game.exe";
    const BINK: &str = "Game/Win64/bink2w64.dll";
    const ORIGINAL: &str = "Game/Win64/bink2w64_original.dll";
    const MOD: &str = "Game/Win64/ASI/Mod.asi";
    const DATA: &str = "Game/Win64/Mod/modules/Mod.dll";

    fn hash(data: &str) -> String {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(data.as_bytes()))
    }

    fn release(version: &str, files: &[(&str, &str)]) -> Manifest {
        Manifest {
            schema: 1,
            mod_id: "x".into(),
            version: version.parse().unwrap(),
            channel: Channel::Stable,
            released: "2026-10-28".into(),
            commit: "0".repeat(40),
            source: String::new(),
            game: Game {
                id: "me-le".into(),
                part: "ME1".into(),
            },
            builds: vec![GameBuild {
                version: "1".into(),
                files: vec![
                    KnownFile {
                        path: EXE.into(),
                        sha256: hash("exe"),
                    },
                    KnownFile {
                        path: BINK.into(),
                        sha256: hash("stock bink"),
                    },
                ],
            }],
            loader: Some(Loader {
                name: "proxy".into(),
                version: "1".into(),
                path: BINK.into(),
                original: ORIGINAL.into(),
                sha256: hash("our proxy"),
                url: "proxy".into(),
            }),
            files: files
                .iter()
                .map(|(path, data)| ModFile {
                    path: path.to_string(),
                    sha256: hash(data),
                    size: data.len() as u64,
                    url: path.rsplit('/').next().unwrap().into(),
                })
                .collect(),
            notes: String::new(),
            logs: Vec::new(),
        }
    }

    struct Fake {
        files: HashMap<(String, String), Vec<u8>>,
    }

    impl Fake {
        fn new(releases: &[(&Manifest, &[(&str, &str)])]) -> Fake {
            let mut files = HashMap::new();
            for (release, contents) in releases {
                let v = release.version.to_string();
                files.insert((v.clone(), "proxy".into()), b"our proxy".to_vec());
                for (path, data) in *contents {
                    files.insert(
                        (v.clone(), path.rsplit('/').next().unwrap().into()),
                        data.as_bytes().to_vec(),
                    );
                }
            }
            Fake { files }
        }
    }

    impl ReleaseSource for Fake {
        fn origin(&self) -> crate::source::Origin {
            crate::source::Origin::Folder("fake".into())
        }
        fn releases(
            &self,
            _: &crate::source::Want,
            _: &crate::source::Known,
        ) -> Result<crate::source::Fetched, crate::source::CheckError> {
            unreachable!()
        }
        fn fetch(&self, release: &Manifest, url: &str) -> Result<Vec<u8>, String> {
            self.files
                .get(&(release.version.to_string(), url.to_string()))
                .cloned()
                .ok_or(format!("no {url}"))
        }
    }

    fn game(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("mf-launcher-install-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (path, data) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        root
    }

    fn read(game: &Path, path: &str) -> Option<String> {
        fs::read_to_string(game.join(path)).ok()
    }

    fn snapshot(game: &Path) -> Vec<(String, String)> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                    out.push((rel, fs::read_to_string(&path).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(game, game, &mut out);
        out.sort();
        out
    }

    const CLEAN: [(&str, &str); 2] = [(EXE, "exe"), (BINK, "stock bink")];
    const V12: [(&str, &str); 2] = [(MOD, "mod 1.2"), (DATA, "data 1.2")];
    const V13: [(&str, &str); 1] = [(MOD, "mod 1.3")];

    #[test]
    fn a_fresh_install_renames_the_stock_file_and_records_everything() {
        let dir = game("fresh", &CLEAN);
        let r12 = release("1.2.0", &V12);
        let mut steps = Vec::new();
        let record = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |_| Ok(()),
            &mut |s| steps.push(s),
        )
        .unwrap();
        assert_eq!(
            steps,
            [Step::Download, Step::Check, Step::Loader, Step::Files, Step::Done]
        );
        assert_eq!(read(&dir, BINK).as_deref(), Some("our proxy"));
        assert_eq!(read(&dir, ORIGINAL).as_deref(), Some("stock bink"));
        assert_eq!(read(&dir, MOD).as_deref(), Some("mod 1.2"));
        assert_eq!(
            record.dirs,
            ["Game/Win64/ASI", "Game/Win64/Mod", "Game/Win64/Mod/modules"]
        );
        assert!(record.loader.is_some());
        assert!(matches!(
            state::read(&dir, std::slice::from_ref(&r12), &r12),
            ModState::Installed {
                missing: 0,
                changed: 0,
                loader: LoaderState::Ok,
                ..
            }
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_bad_download_changes_nothing() {
        let dir = game("bad", &CLEAN);
        let r12 = release("1.2.0", &V12);
        let mut source = Fake::new(&[(&r12, &V12)]);
        source
            .files
            .insert(("1.2.0".into(), "Mod.dll".into()), b"tampered".to_vec());
        let before = snapshot(&dir);
        let error = install(&dir, &source, &r12, None, &mut |_| Ok(()), &mut |_| {}).unwrap_err();
        assert!(error.contains("doesn't match its checksum"), "{error}");
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unknown_file_in_the_loaders_place_changes_nothing() {
        let dir = game("unknown", &[(EXE, "exe"), (BINK, "something else")]);
        let r12 = release("1.2.0", &V12);
        let before = snapshot(&dir);
        assert!(
            install(
                &dir,
                &Fake::new(&[(&r12, &V12)]),
                &r12,
                None,
                &mut |_| Ok(()),
                &mut |_| {}
            )
            .is_err()
        );
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unsupported_game_changes_nothing() {
        let dir = game("patched", &[(EXE, "patched exe"), (BINK, "stock bink")]);
        let r12 = release("1.2.0", &V12);
        let before = snapshot(&dir);
        assert!(
            install(
                &dir,
                &Fake::new(&[(&r12, &V12)]),
                &r12,
                None,
                &mut |_| Ok(()),
                &mut |_| {}
            )
            .is_err()
        );
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_loader_is_kept_and_not_recorded() {
        let dir = game(
            "other",
            &[(EXE, "exe"), (BINK, "their proxy"), (ORIGINAL, "stock bink")],
        );
        let r12 = release("1.2.0", &V12);
        let record = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |_| Ok(()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(read(&dir, BINK).as_deref(), Some("their proxy"));
        assert!(record.loader.is_none());
        uninstall(&dir, Some(&record), &[r12]).unwrap();
        assert_eq!(read(&dir, BINK).as_deref(), Some("their proxy"));
        assert_eq!(read(&dir, ORIGINAL).as_deref(), Some("stock bink"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn repair_after_a_file_check_puts_the_loader_back() {
        let dir = game("repair", &CLEAN);
        let r12 = release("1.2.0", &V12);
        let source = Fake::new(&[(&r12, &V12)]);
        let record = install(&dir, &source, &r12, None, &mut |_| Ok(()), &mut |_| {}).unwrap();
        fs::write(dir.join(BINK), "stock bink").unwrap();
        let repaired = install(&dir, &source, &r12, Some(&record), &mut |_| Ok(()), &mut |_| {}).unwrap();
        assert_eq!(read(&dir, BINK).as_deref(), Some("our proxy"));
        assert_eq!(read(&dir, ORIGINAL).as_deref(), Some("stock bink"));
        assert_eq!(repaired, record);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn repair_puts_a_missing_loader_back() {
        let dir = game("missing", &CLEAN);
        let r12 = release("1.2.0", &V12);
        let source = Fake::new(&[(&r12, &V12)]);
        let record = install(&dir, &source, &r12, None, &mut |_| Ok(()), &mut |_| {}).unwrap();
        fs::remove_file(dir.join(BINK)).unwrap();
        install(&dir, &source, &r12, Some(&record), &mut |_| Ok(()), &mut |_| {}).unwrap();
        assert_eq!(read(&dir, BINK).as_deref(), Some("our proxy"));
        assert_eq!(read(&dir, ORIGINAL).as_deref(), Some("stock bink"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_update_removes_the_files_the_new_version_dropped() {
        let dir = game("update", &CLEAN);
        let (r12, r13) = (release("1.2.0", &V12), release("1.3.0", &V13));
        let source = Fake::new(&[(&r12, &V12), (&r13, &V13)]);
        let record = install(&dir, &source, &r12, None, &mut |_| Ok(()), &mut |_| {}).unwrap();
        let updated = install(&dir, &source, &r13, Some(&record), &mut |_| Ok(()), &mut |_| {}).unwrap();
        assert_eq!(read(&dir, MOD).as_deref(), Some("mod 1.3"));
        assert_eq!(read(&dir, DATA), None);
        assert_eq!(updated.version, "1.3.0");
        assert!(updated.loader.is_some(), "the loader we installed stays recorded");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn uninstall_leaves_the_game_as_it_was() {
        let dir = game("uninstall", &CLEAN);
        let before = snapshot(&dir);
        let r12 = release("1.2.0", &V12);
        let record = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |_| Ok(()),
            &mut |_| {},
        )
        .unwrap();
        uninstall(&dir, Some(&record), &[r12]).unwrap();
        assert_eq!(snapshot(&dir), before);
        assert!(!dir.join("Game/Win64/ASI").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_record_keeps_the_logs() {
        let dir = game("logs", &CLEAN);
        let mut r12 = release("1.2.0", &V12);
        r12.logs = vec!["Game/Win64/Mod/logs".into()];
        let record = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |_| Ok(()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(record.logs, ["Game/Win64/Mod/logs"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failure_after_the_loader_keeps_a_record_of_whats_ours() {
        let dir = game(
            "pending",
            &[(EXE, "exe"), (BINK, "stock bink"), ("Game/Win64/ASI", "in the way")],
        );
        let before = snapshot(&dir);
        let r12 = release("1.2.0", &V12);
        let source = Fake::new(&[(&r12, &V12)]);
        let mut pending = None;
        let error = install(
            &dir,
            &source,
            &r12,
            None,
            &mut |r| {
                pending = Some(r.clone());
                Ok(())
            },
            &mut |_| {},
        );
        assert!(error.is_err());
        assert_eq!(
            read(&dir, BINK).as_deref(),
            Some("our proxy"),
            "the loader went in before the failure"
        );
        let pending = pending.expect("recorded before the game folder changed");
        assert!(pending.loader.is_some());
        uninstall(&dir, Some(&pending), &[]).unwrap();
        assert_eq!(snapshot(&dir), before);
        let r12b = release("1.2.0", &V12);
        install(&dir, &source, &r12b, None, &mut |_| Ok(()), &mut |_| {}).unwrap_err();
        fs::remove_file(dir.join("Game/Win64/ASI")).unwrap();
        let repaired = install(&dir, &source, &r12b, Some(&pending), &mut |_| Ok(()), &mut |_| {}).unwrap();
        assert!(repaired.loader.is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_is_recorded_when_nothing_changes() {
        let dir = game(
            "unrecorded",
            &[(EXE, "exe"), (BINK, "stock bink"), (ORIGINAL, "not the game's")],
        );
        let r12 = release("1.2.0", &V12);
        let mut pending = None;
        let result = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |r| {
                pending = Some(r.clone());
                Ok(())
            },
            &mut |_| {},
        );
        assert!(result.unwrap_err().contains("nothing was changed"));
        assert!(pending.is_none(), "refused before the pending record");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn uninstall_leaves_mod_managers_bink_where_it_put_it() {
        let dir = game("mm-after", &CLEAN);
        let r12 = release("1.2.0", &V12);
        let record = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |_| Ok(()),
            &mut |_| {},
        )
        .unwrap();
        fs::write(dir.join(ORIGINAL), "enhanced bink").unwrap();
        assert!(!restores_loader(&dir, Some(&record), &[]));
        uninstall(&dir, Some(&record), &[]).unwrap();
        assert_eq!(
            read(&dir, BINK).as_deref(),
            Some("our proxy"),
            "the loader stays for Mod Manager's mods"
        );
        assert_eq!(read(&dir, ORIGINAL).as_deref(), Some("enhanced bink"));
        assert_eq!(read(&dir, MOD), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn uninstall_with_the_loader_missing_puts_the_games_file_back() {
        let dir = game("missing-uninstall", &CLEAN);
        let before = snapshot(&dir);
        let r12 = release("1.2.0", &V12);
        let record = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |_| Ok(()),
            &mut |_| {},
        )
        .unwrap();
        fs::remove_file(dir.join(BINK)).unwrap();
        assert!(restores_loader(&dir, Some(&record), &[]));
        uninstall(&dir, Some(&record), &[]).unwrap();
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_reinstall_over_mod_managers_bink_no_longer_claims_the_loader() {
        let dir = game("mm-reinstall", &CLEAN);
        let r12 = release("1.2.0", &V12);
        let source = Fake::new(&[(&r12, &V12)]);
        let record = install(&dir, &source, &r12, None, &mut |_| Ok(()), &mut |_| {}).unwrap();
        assert!(record.loader.is_some());
        fs::write(dir.join(ORIGINAL), "enhanced bink").unwrap();
        let again = install(&dir, &source, &r12, Some(&record), &mut |_| Ok(()), &mut |_| {}).unwrap();
        assert!(again.loader.is_none(), "Mod Manager's setup now: kept, not ours");
        assert!(again.kept_loader.is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn uninstall_from_the_record_alone_leaves_the_game_as_it_was() {
        let dir = game("record-only", &CLEAN);
        let before = snapshot(&dir);
        let r12 = release("1.2.0", &V12);
        let record = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |_| Ok(()),
            &mut |_| {},
        )
        .unwrap();
        uninstall(&dir, Some(&record), &[]).unwrap();
        assert_eq!(snapshot(&dir), before);
        assert!(!dir.join("Game/Win64/Mod").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn uninstall_keeps_the_loader_for_other_plugins_and_the_mods_logs() {
        let dir = game("keep", &CLEAN);
        let r12 = release("1.2.0", &V12);
        let record = install(
            &dir,
            &Fake::new(&[(&r12, &V12)]),
            &r12,
            None,
            &mut |_| Ok(()),
            &mut |_| {},
        )
        .unwrap();
        fs::write(dir.join("Game/Win64/ASI/Other.asi"), "another mod").unwrap();
        fs::write(dir.join("Game/Win64/Mod/dump.log"), "log").unwrap();
        uninstall(&dir, Some(&record), &[r12]).unwrap();
        assert_eq!(read(&dir, BINK).as_deref(), Some("our proxy"));
        assert_eq!(read(&dir, MOD), None);
        assert_eq!(read(&dir, "Game/Win64/Mod/dump.log").as_deref(), Some("log"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn uninstall_without_a_record_or_a_matching_file_says_so() {
        let dir = game("nothing", &[(EXE, "exe"), (BINK, "stock bink"), (MOD, "own build")]);
        let before = snapshot(&dir);
        let error = uninstall(&dir, None, &[release("1.2.0", &V12)]).unwrap_err();
        assert!(error.contains("nothing was removed"), "{error}");
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn uninstall_without_a_record_removes_only_matching_files() {
        let dir = game(
            "byhand",
            &[
                (EXE, "exe"),
                (BINK, "our proxy"),
                (ORIGINAL, "stock bink"),
                (MOD, "mod 1.2"),
                (DATA, "own build"),
            ],
        );
        uninstall(&dir, None, &[release("1.2.0", &V12)]).unwrap();
        assert_eq!(read(&dir, MOD), None);
        assert_eq!(read(&dir, DATA).as_deref(), Some("own build"));
        assert_eq!(
            read(&dir, BINK).as_deref(),
            Some("our proxy"),
            "a loader we didn't install stays"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore]
    fn install_here() {
        use crate::source::LocalDir;
        let releases_dir = PathBuf::from(std::env::var_os("MF_RELEASES_DIR").expect("MF_RELEASES_DIR"));
        let fake = PathBuf::from(std::env::var_os("MF_GAME_DIR").expect("MF_GAME_DIR"));
        let dir = game("here", &[]);
        let files: Vec<(String, String)> = snapshot(&fake).into_iter().collect();
        for (path, data) in &files {
            fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
            fs::write(dir.join(path), data).unwrap();
        }
        let before = snapshot(&dir);
        let source = LocalDir::new(releases_dir);
        let want = crate::source::Want::of(&crate::catalog::CATALOG[0]);
        let fetched = source.releases(&want, &crate::source::Known::new()).unwrap();
        let releases: Vec<Manifest> = fetched.found.into_iter().map(|f| f.manifest).collect();
        let latest = crate::library::latest(&releases, false).unwrap();
        let record = install(&dir, &source, latest, None, &mut |_| Ok(()), &mut |_| {}).unwrap();
        let installed = state::read(&dir, &releases, latest);
        println!("installed: {installed:?}");
        assert!(matches!(
            installed,
            ModState::Installed {
                missing: 0,
                changed: 0,
                loader: LoaderState::Ok,
                update: None,
                ..
            }
        ));
        let loader = &latest.loader.as_ref().unwrap().path;
        let stock = fs::read(dir.join(&latest.loader.as_ref().unwrap().original)).unwrap();
        fs::write(dir.join(loader), stock).unwrap();
        println!("after a file check: {:?}", state::read(&dir, &releases, latest));
        install(&dir, &source, latest, Some(&record), &mut |_| Ok(()), &mut |_| {}).unwrap();
        println!("repaired: {:?}", state::read(&dir, &releases, latest));
        uninstall(&dir, Some(&record), &releases).unwrap();
        assert_eq!(snapshot(&dir), before);
        let record = install(&dir, &source, latest, None, &mut |_| Ok(()), &mut |_| {}).unwrap();
        uninstall(&dir, Some(&record), &[]).unwrap();
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }
}
