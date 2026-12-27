// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::manifest::{GameBuild, KnownFile, Loader, Manifest, ModFile};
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

struct Plan<'m> {
    build: &'m GameBuild,
    files: Vec<(&'m ModFile, Vec<u8>)>,
    loader: Option<&'m Loader>,
    loader_state: Option<LoaderState>,
    loader_data: Option<Vec<u8>>,
}

impl Plan<'_> {
    fn stock(&self) -> Option<&str> {
        let loader = self.loader?;
        let file = self.build.files.iter().find(|f| f.path == loader.path)?;
        Some(&file.sha256)
    }
}

pub fn install(
    game: &Path,
    source: &dyn ReleaseSource,
    release: &Manifest,
    previous: Option<&InstallRecord>,
    pending: &mut dyn FnMut(&InstallRecord) -> Result<(), String>,
    progress: &mut dyn FnMut(Step),
) -> Result<InstallRecord, String> {
    let supported = state::supported(game, release);
    if supported.is_empty() {
        return Err("this release doesn't support this game version".into());
    }

    progress(Step::Download);
    let mut plans = Vec::new();
    for s in &supported {
        let loader = s.part.loader.as_ref();
        let loader_state = loader.map(|l| state::loader_state(game, l, s.build));
        if let Some(l) = loader.filter(|_| loader_state == Some(LoaderState::Unknown)) {
            return Err(format!(
                "{} is neither the game's own file nor an ASI loader we know; nothing was changed",
                l.path
            ));
        }
        plans.push(Plan {
            build: s.build,
            files: Vec::new(),
            loader,
            loader_state,
            loader_data: None,
        });
    }
    let mut loaders: HashMap<&str, Vec<u8>> = HashMap::new();
    for (plan, s) in plans.iter_mut().zip(&supported) {
        for file in &s.part.files {
            plan.files.push((file, source.fetch(release, &file.url)?));
        }
        if let (Some(l), Some(LoaderState::Undone | LoaderState::Missing)) = (plan.loader, plan.loader_state) {
            let data = match loaders.get(l.url.as_str()) {
                Some(data) => data.clone(),
                None => source.fetch(release, &l.url)?,
            };
            loaders.insert(&l.url, data.clone());
            plan.loader_data = Some(data);
        }
    }
    progress(Step::Check);
    for plan in &plans {
        for (file, data) in &plan.files {
            check(data, &file.sha256, &file.path)?;
        }
        if let (Some(l), Some(data)) = (plan.loader, &plan.loader_data) {
            check(data, &l.sha256, &l.path)?;
            let original = game.join(&l.original);
            if original.exists() && state::sha256_file(&original).ok().as_deref() != plan.stock() {
                return Err(format!(
                    "{} is there and isn't the game's own file; nothing was changed",
                    l.original
                ));
            }
        }
    }

    let files: Vec<KnownFile> = plans
        .iter()
        .flat_map(|p| &p.files)
        .map(|(f, _)| KnownFile {
            path: f.path.clone(),
            sha256: f.sha256.clone(),
        })
        .collect();
    let old_files: Vec<&KnownFile> = previous
        .iter()
        .flat_map(|p| &p.files)
        .filter(|old| !files.iter().any(|f| f.path == old.path))
        .collect();
    let (mut ours, mut kept) = (Vec::new(), Vec::new());
    for plan in &plans {
        let Some(l) = plan.loader else { continue };
        let stock = plan.stock();
        if plan.loader_data.is_some() {
            ours.push(RecordedLoader {
                path: l.path.clone(),
                original: l.original.clone(),
                sha256: l.sha256.clone(),
                stock: stock.unwrap_or_default().into(),
            });
            continue;
        }
        let before = previous.and_then(|p| p.loaders.iter().find(|o| o.path == l.path));
        match before.filter(|o| stock.is_some() && state::sha256_file(&game.join(&o.original)).ok().as_deref() == stock)
        {
            Some(before) => ours.push(before.clone()),
            None => kept.push(KeptLoader {
                path: l.path.clone(),
                original: l.original.clone(),
                stock: stock.unwrap_or_default().into(),
            }),
        }
    }
    let old_loaders: Vec<&RecordedLoader> = previous
        .iter()
        .flat_map(|p| &p.loaders)
        .filter(|old| !plans.iter().any(|p| p.loader.is_some_and(|l| l.path == old.path)))
        .collect();
    let game_files: Vec<KnownFile> = plans
        .iter()
        .flat_map(|p| {
            p.build
                .files
                .iter()
                .filter(|f| p.loader.is_none_or(|l| f.path != l.path))
        })
        .cloned()
        .collect();
    let mut dirs = previous.map(|p| p.dirs.clone()).unwrap_or_default();
    let mut planned = dirs.clone();
    for file in &files {
        missing_parents(game, &file.path, &mut planned);
    }
    let mut record = InstallRecord {
        version: release.version.to_string(),
        files,
        loaders: ours,
        dirs: Vec::new(),
        logs: supported.iter().flat_map(|s| &s.part.logs).cloned().collect(),
        game: game_files,
        kept_loaders: kept,
    };
    pending(&InstallRecord {
        files: record.files.iter().chain(old_files.iter().copied()).cloned().collect(),
        loaders: record
            .loaders
            .iter()
            .chain(old_loaders.iter().copied())
            .cloned()
            .collect(),
        dirs: planned,
        ..record.clone()
    })?;

    progress(Step::Loader);
    for plan in &plans {
        match (plan.loader, &plan.loader_data) {
            (Some(l), Some(data)) => put_loader(game, l, data)?,
            _ => log!("loader: kept as it is ({:?})", plan.loader_state),
        }
    }

    progress(Step::Files);
    for (file, data) in plans.iter().flat_map(|p| &p.files) {
        create_parents(game, &file.path, &mut dirs)?;
        write(&game.join(&file.path), data)?;
    }
    for old in &old_files {
        remove(game, &old.path)?;
    }
    for old in old_loaders {
        if restorable(game, old, &[old.stock.as_str()], &[]) {
            restore(game, old)?;
        } else if in_place(game, old) {
            log!("loader: {} stays, other mods use it", old.path);
            record.loaders.push(old.clone());
        } else {
            log!("loader: {} isn't ours any more", old.path);
        }
    }
    for dir in dirs.clone().iter().rev() {
        let inside = format!("{dir}/");
        let used = record.files.iter().any(|f| f.path.starts_with(&inside));
        let path = game.join(dir);
        if !used && (fs::remove_dir(&path).is_ok() || !path.exists()) {
            dirs.retain(|d| d != dir);
        }
    }
    log!(
        "v{}: {} files written, into {}",
        release.version,
        record.files.len(),
        supported
            .iter()
            .map(|s| s.part.part.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    progress(Step::Done);
    record.dirs = dirs;
    Ok(record)
}

fn put_loader(game: &Path, l: &Loader, data: &[u8]) -> Result<(), String> {
    let path = game.join(&l.path);
    let original = game.join(&l.original);
    if original.exists() {
        write(&path, data)?;
        log!(
            "loader: {} put in, the game's own file already at {}",
            l.name,
            l.original
        );
        return Ok(());
    }
    fs::rename(&path, &original).map_err(|e| io_error(&l.path, e))?;
    if let Err(e) = write(&path, data) {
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
    Ok(())
}

pub fn uninstall(game: &Path, record: Option<&InstallRecord>, releases: &[Manifest]) -> Result<(), String> {
    let restored = restored_loaders(game, record, releases);
    let files: Vec<&str> = match record {
        Some(record) => record.files.iter().map(|f| f.path.as_str()).collect(),
        None => releases
            .iter()
            .flat_map(|r| &r.parts)
            .flat_map(|p| &p.files)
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
    for l in &restored {
        restore(game, l)?;
    }
    if restored.len() < record.loaders.len() || record.loaders.is_empty() {
        log!(
            "uninstall: a loader stays (ours: {} of {})",
            record.loaders.len() - restored.len(),
            record.loaders.len() + record.kept_loaders.len()
        );
    }
    Ok(())
}

pub fn restored_loaders<'r>(
    game: &Path,
    record: Option<&'r InstallRecord>,
    releases: &[Manifest],
) -> Vec<&'r RecordedLoader> {
    let Some(record) = record else { return Vec::new() };
    let ours = record.loaders.iter();
    ours.filter(|l| {
        let stock: Vec<&str> = match l.stock.as_str() {
            "" => releases
                .iter()
                .flat_map(|r| &r.parts)
                .flat_map(|p| &p.builds)
                .flat_map(|b| &b.files)
                .filter(|f| f.path == l.path)
                .map(|f| f.sha256.as_str())
                .collect(),
            stock => vec![stock],
        };
        restorable(game, l, &stock, &record.files)
    })
    .collect()
}

fn restorable(game: &Path, l: &RecordedLoader, stock: &[&str], files: &[KnownFile]) -> bool {
    let original = state::sha256_file(&game.join(&l.original)).ok();
    if !original.as_deref().is_some_and(|o| stock.contains(&o)) {
        return false;
    }
    let path = game.join(&l.path);
    match state::sha256_file(&path).ok() {
        None => true,
        Some(current) => current == l.sha256 && !other_plugins(game, &path, files),
    }
}

fn in_place(game: &Path, l: &RecordedLoader) -> bool {
    let is = |path: &str, sha256: &str| state::sha256_file(&game.join(path)).is_ok_and(|h| h == sha256);
    is(&l.path, &l.sha256) && is(&l.original, &l.stock)
}

fn restore(game: &Path, l: &RecordedLoader) -> Result<(), String> {
    fs::rename(game.join(&l.original), game.join(&l.path)).map_err(|e| io_error(&l.original, e))?;
    log!("loader: the game's own {} is back", l.path);
    Ok(())
}

fn other_plugins(game: &Path, loader: &Path, files: &[KnownFile]) -> bool {
    let Some(dir) = loader.parent().map(|p| p.join("ASI")) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(dir) else { return false };
    entries.flatten().any(|e| {
        let path = e.path();
        let asi = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("asi"));
        asi && !files.iter().any(|f| game.join(&f.path) == path)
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
    use crate::manifest::{Channel, Part};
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
            mod_id: "x".into(),
            version: version.parse().unwrap(),
            channel: Channel::Stable,
            released: "2026-10-28".into(),
            commit: "0".repeat(40),
            source: String::new(),
            game_id: "me-le".into(),
            parts: vec![Part {
                part: "ME1".into(),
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
                logs: Vec::new(),
            }],
            notes: String::new(),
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
        assert!(!record.loaders.is_empty());
        assert!(matches!(
            state::read(&dir, std::slice::from_ref(&r12), &r12, None),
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
        assert!(record.loaders.is_empty());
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
        assert!(!updated.loaders.is_empty(), "the loader we installed stays recorded");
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
        r12.parts[0].logs = vec!["Game/Win64/Mod/logs".into()];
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
        assert!(!pending.loaders.is_empty());
        uninstall(&dir, Some(&pending), &[]).unwrap();
        assert_eq!(snapshot(&dir), before);
        let r12b = release("1.2.0", &V12);
        install(&dir, &source, &r12b, None, &mut |_| Ok(()), &mut |_| {}).unwrap_err();
        fs::remove_file(dir.join("Game/Win64/ASI")).unwrap();
        let repaired = install(&dir, &source, &r12b, Some(&pending), &mut |_| Ok(()), &mut |_| {}).unwrap();
        assert!(!repaired.loaders.is_empty());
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
        assert!(restored_loaders(&dir, Some(&record), &[]).is_empty());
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
        assert_eq!(restored_loaders(&dir, Some(&record), &[]).len(), 1);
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
        assert!(!record.loaders.is_empty());
        fs::write(dir.join(ORIGINAL), "enhanced bink").unwrap();
        let again = install(&dir, &source, &r12, Some(&record), &mut |_| Ok(()), &mut |_| {}).unwrap();
        assert!(again.loaders.is_empty(), "Mod Manager's setup now: kept, not ours");
        assert!(!again.kept_loaders.is_empty());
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

    const PARTS: [&str; 3] = ["ME1", "ME2", "ME3"];

    fn win64(part: &str, file: &str) -> String {
        format!("Game/{part}/Binaries/Win64/{file}")
    }

    fn game_with(name: &str, parts: &[&str]) -> PathBuf {
        let files: Vec<(String, String)> = parts
            .iter()
            .flat_map(|p| {
                [
                    (win64(p, "Game.exe"), format!("exe {p}")),
                    (win64(p, "bink2w64.dll"), "stock bink".to_string()),
                ]
            })
            .collect();
        let refs: Vec<(&str, &str)> = files.iter().map(|(p, d)| (p.as_str(), d.as_str())).collect();
        game(name, &refs)
    }

    fn content(part: &str, version: &str) -> String {
        format!("mod {part} {version}")
    }

    fn release_for(version: &str, parts: &[(&str, &str)]) -> Manifest {
        let part = |(p, from): &(&str, &str)| {
            let data = content(p, from);
            serde_json::json!({
                "part": p,
                "builds": [{"version": "2.0", "files": [
                    {"path": win64(p, "Game.exe"), "sha256": hash(&format!("exe {p}"))},
                    {"path": win64(p, "bink2w64.dll"), "sha256": hash("stock bink")}]}],
                "loader": {"name": "proxy", "version": "1", "path": win64(p, "bink2w64.dll"),
                           "original": win64(p, "bink2w64_original.dll"), "sha256": hash("our proxy"), "url": "proxy"},
                "files": [{"path": win64(p, "ASI/Mod.asi"), "sha256": hash(&data), "size": data.len(),
                           "url": format!("{p}-Mod.asi")}],
                "logs": [win64(p, "Mod/logs")]
            })
        };
        let raw = serde_json::json!({
            "schema": 2, "mod": "x", "version": version, "channel": "stable", "released": "2026-12-22",
            "commit": "0".repeat(40), "source": "", "game": {"id": "me-le"},
            "parts": parts.iter().map(part).collect::<Vec<_>>()
        });
        Manifest::from_value(&raw).unwrap()
    }

    fn all_parts(version: &str) -> Manifest {
        release_for(version, &PARTS.map(|p| (p, version)))
    }

    struct Parts {
        files: HashMap<String, Vec<u8>>,
        loaders: std::sync::atomic::AtomicUsize,
    }

    impl Parts {
        fn new(releases: &[(&str, &[(&str, &str)])]) -> Parts {
            let mut files = HashMap::new();
            for (version, parts) in releases {
                for (part, from) in *parts {
                    files.insert(format!("{version}/{part}-Mod.asi"), content(part, from).into_bytes());
                }
            }
            Parts {
                files,
                loaders: std::sync::atomic::AtomicUsize::new(0),
            }
        }
    }

    impl ReleaseSource for Parts {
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
            if url == "proxy" {
                self.loaders.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return Ok(b"our proxy".to_vec());
            }
            let file = self.files.get(&format!("{}/{url}", release.version));
            file.cloned().ok_or(format!("no {url}"))
        }
    }

    fn put(
        dir: &Path,
        source: &Parts,
        release: &Manifest,
        previous: Option<&InstallRecord>,
    ) -> Result<InstallRecord, String> {
        install(dir, source, release, previous, &mut |_| Ok(()), &mut |_| {})
    }

    #[track_caller]
    fn assert_part(dir: &Path, part: &str, version: Option<&str>) {
        let at = |file: &str| read(dir, &win64(part, file));
        assert_eq!(at("Game.exe"), Some(format!("exe {part}")), "{part}");
        assert_eq!(at("ASI/Mod.asi"), version.map(|v| content(part, v)), "{part}");
        let (bink, original) = match version {
            Some(_) => ("our proxy", Some("stock bink".to_string())),
            None => ("stock bink", None),
        };
        assert_eq!(at("bink2w64.dll").as_deref(), Some(bink), "{part}");
        assert_eq!(at("bink2w64_original.dll"), original, "{part}");
        assert_eq!(dir.join(win64(part, "ASI")).exists(), version.is_some(), "{part}");
    }

    fn assert_installed(state: &ModState, wanted: &str, to: Option<&str>) {
        let ModState::Installed {
            version,
            missing: 0,
            changed: 0,
            loader: LoaderState::Ok,
            update,
        } = state
        else {
            panic!("{state:?}");
        };
        assert_eq!((version.as_deref(), update.as_deref()), (Some(wanted), to));
    }

    #[test]
    fn three_parts_install_update_and_uninstall() {
        let dir = game_with("three", &PARTS);
        let before = snapshot(&dir);
        let (one, two) = (all_parts("1.0.0"), all_parts("2.0.0"));
        let source = Parts::new(&[
            ("1.0.0", &PARTS.map(|p| (p, "1.0.0"))),
            ("2.0.0", &PARTS.map(|p| (p, "2.0.0"))),
        ]);
        let record = put(&dir, &source, &one, None).unwrap();
        let loaders = source.loaders.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(loaders, 1, "the same loader for all three, downloaded once");
        for part in PARTS {
            assert_part(&dir, part, Some("1.0.0"));
        }
        assert_eq!((record.files.len(), record.loaders.len(), record.logs.len()), (3, 3, 3));
        let releases = [two.clone(), one.clone()];
        assert_installed(
            &state::read(&dir, &releases, &two, Some(&record)),
            "1.0.0",
            Some("2.0.0"),
        );
        assert_eq!(state::from_record(&dir, &record).loader, Some(LoaderState::Ok));

        let updated = put(&dir, &source, &two, Some(&record)).unwrap();
        for part in PARTS {
            assert_part(&dir, part, Some("2.0.0"));
        }
        assert_eq!(updated.loaders, record.loaders, "still ours");
        assert_installed(&state::read(&dir, &releases, &two, None), "2.0.0", None);

        fs::write(dir.join(win64("ME3", "bink2w64.dll")), "stock bink").unwrap();
        assert!(matches!(
            state::read(&dir, &releases, &two, None),
            ModState::Installed {
                loader: LoaderState::Undone,
                ..
            }
        ));
        assert_eq!(state::from_record(&dir, &updated).loader, Some(LoaderState::Undone));
        let repaired = put(&dir, &source, &two, Some(&updated)).unwrap();
        assert_part(&dir, "ME3", Some("2.0.0"));

        uninstall(&dir, Some(&repaired), &[]).unwrap();
        assert_eq!(snapshot(&dir), before);
        for part in PARTS {
            assert_part(&dir, part, None);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_version_with_fewer_parts_takes_the_others_out_again() {
        let dir = game_with("fewer", &PARTS);
        let two = all_parts("2.0.0");
        let one = release_for("1.0.0", &[("ME1", "1.0.0")]);
        let source = Parts::new(&[("2.0.0", &PARTS.map(|p| (p, "2.0.0"))), ("1.0.0", &[("ME1", "1.0.0")])]);
        let record = put(&dir, &source, &two, None).unwrap();
        fs::write(dir.join(win64("ME3", "ASI/Other.asi")), "another mod").unwrap();
        fs::create_dir_all(dir.join(win64("ME2", "Mod/logs"))).unwrap();
        fs::write(dir.join(win64("ME2", "Mod/logs/a.log")), "log").unwrap();
        let mut pending = None;
        let back = install(
            &dir,
            &source,
            &one,
            Some(&record),
            &mut |r| {
                pending = Some(r.clone());
                Ok(())
            },
            &mut |_| {},
        )
        .unwrap();
        let pending = pending.unwrap();
        assert_eq!((pending.files.len(), pending.loaders.len()), (3, 3));
        assert_part(&dir, "ME1", Some("1.0.0"));
        assert_part(&dir, "ME2", None);
        assert_eq!(read(&dir, &win64("ME2", "Mod/logs/a.log")).as_deref(), Some("log"));
        assert_eq!(read(&dir, &win64("ME3", "ASI/Mod.asi")), None);
        assert_eq!(read(&dir, &win64("ME3", "bink2w64.dll")).as_deref(), Some("our proxy"));
        assert_eq!((back.files.len(), back.loaders.len()), (1, 2));
        assert_eq!(state::from_record(&dir, &back).loader, Some(LoaderState::Ok));
        let releases = [two, one.clone()];
        assert_installed(&state::read(&dir, &releases, &one, None), "1.0.0", None);
        fs::remove_file(dir.join(win64("ME3", "ASI/Other.asi"))).unwrap();
        uninstall(&dir, Some(&back), &[]).unwrap();
        assert_part(&dir, "ME1", None);
        assert_eq!(read(&dir, &win64("ME3", "bink2w64.dll")).as_deref(), Some("stock bink"));
        assert_eq!(read(&dir, &win64("ME3", "bink2w64_original.dll")), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_game_that_isnt_there_is_left_out_and_comes_in_with_a_repair() {
        let dir = game_with("not-there", &["ME1", "ME3"]);
        let one = all_parts("1.0.0");
        let source = Parts::new(&[("1.0.0", &PARTS.map(|p| (p, "1.0.0")))]);
        let states = |dir: &Path| state::parts(dir, &one).iter().map(|(_, s)| *s).collect::<Vec<_>>();
        use state::PartState::{NotSupported, NotThere, Supported};
        assert_eq!(states(&dir), [Supported, NotThere, Supported]);
        let record = put(&dir, &source, &one, None).unwrap();
        assert!(
            !dir.join("Game/ME2").exists(),
            "nothing made for a game that isn't there"
        );
        assert_part(&dir, "ME1", Some("1.0.0"));
        assert_part(&dir, "ME3", Some("1.0.0"));
        let releases = std::slice::from_ref(&one);
        assert_installed(&state::read(&dir, releases, &one, None), "1.0.0", None);

        let me2 = game_with("not-there-me2", &["ME2"]);
        fs::rename(me2.join("Game/ME2"), dir.join("Game/ME2")).unwrap();
        assert!(matches!(
            state::read(&dir, releases, &one, None),
            ModState::Installed { missing: 1, .. }
        ));
        let record = put(&dir, &source, &one, Some(&record)).unwrap();
        assert_part(&dir, "ME2", Some("1.0.0"));
        assert_eq!(record.loaders.len(), 3);

        fs::remove_file(dir.join(win64("ME3", "Game.exe"))).unwrap();
        fs::remove_file(dir.join(win64("ME3", "bink2w64.dll"))).unwrap();
        assert_installed(&state::read(&dir, releases, &one, None), "1.0.0", None);
        let recorded = state::from_record(&dir, &record);
        assert_eq!((recorded.missing, recorded.loader), (0, Some(LoaderState::Ok)));
        assert!(!recorded.game_changed);

        fs::write(dir.join(win64("ME1", "Game.exe")), "patched").unwrap();
        assert_eq!(states(&dir), [NotSupported, Supported, NotThere]);
        fs::write(dir.join(win64("ME2", "Game.exe")), "patched").unwrap();
        assert_eq!(state::read(&dir, releases, &one, None), ModState::NotSupported);
        let before = snapshot(&dir);
        assert!(put(&dir, &source, &one, Some(&record)).is_err());
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&me2).unwrap();
    }

    #[test]
    fn a_patched_game_loses_the_mod_with_the_next_update_the_others_get_it() {
        let dir = game_with("patched-part", &PARTS);
        let (one, two) = (all_parts("1.0.0"), all_parts("2.0.0"));
        let source = Parts::new(&[
            ("1.0.0", &PARTS.map(|p| (p, "1.0.0"))),
            ("2.0.0", &PARTS.map(|p| (p, "2.0.0"))),
        ]);
        let record = put(&dir, &source, &one, None).unwrap();
        fs::write(dir.join(win64("ME2", "Game.exe")), "patched").unwrap();
        let releases = [two.clone(), one];
        assert_installed(
            &state::read(&dir, &releases, &two, Some(&record)),
            "1.0.0",
            Some("2.0.0"),
        );
        assert!(state::from_record(&dir, &record).game_changed);
        let updated = put(&dir, &source, &two, Some(&record)).unwrap();
        assert_part(&dir, "ME1", Some("2.0.0"));
        assert_part(&dir, "ME3", Some("2.0.0"));
        let at = |file: &str| read(&dir, &win64("ME2", file));
        assert_eq!((at("ASI/Mod.asi"), at("bink2w64_original.dll")), (None, None));
        assert_eq!(at("bink2w64.dll").as_deref(), Some("stock bink"));
        assert_eq!(updated.loaders.len(), 2);
        assert_installed(&state::read(&dir, &releases, &two, None), "2.0.0", None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_release_that_carries_a_part_over_is_told_apart() {
        let dir = game_with("carried", &["ME1", "ME2"]);
        let one = release_for("1.0.0", &[("ME1", "1.0.0")]);
        let two = release_for("1.1.0", &[("ME1", "1.0.0"), ("ME2", "1.1.0")]);
        let source = Parts::new(&[
            ("1.0.0", &[("ME1", "1.0.0")]),
            ("1.1.0", &[("ME1", "1.0.0"), ("ME2", "1.1.0")]),
        ]);
        let record = put(&dir, &source, &one, None).unwrap();
        let releases = [two.clone(), one];
        assert_installed(
            &state::read(&dir, &releases, &two, Some(&record)),
            "1.0.0",
            Some("1.1.0"),
        );
        put(&dir, &source, &two, Some(&record)).unwrap();
        assert_part(&dir, "ME1", Some("1.0.0"));
        assert_part(&dir, "ME2", Some("1.1.0"));
        assert_installed(&state::read(&dir, &releases, &two, None), "1.1.0", None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_record_tells_releases_with_the_same_files_apart() {
        let dir = game_with("same-files", &["ME1"]);
        let one = release_for("1.0.0", &[("ME1", "1.0.0")]);
        let two = release_for("1.1.0", &[("ME1", "1.0.0"), ("ME2", "1.1.0")]);
        let source = Parts::new(&[
            ("1.0.0", &[("ME1", "1.0.0")]),
            ("1.1.0", &[("ME1", "1.0.0"), ("ME2", "1.1.0")]),
        ]);
        let record = put(&dir, &source, &one, None).unwrap();
        let releases = [two.clone(), one.clone()];
        let state = |latest, record| state::read(&dir, &releases, latest, Some(record));
        assert_installed(&state(&one, &record), "1.0.0", None);
        assert_installed(&state(&two, &record), "1.0.0", Some("1.1.0"));
        let record = put(&dir, &source, &two, Some(&record)).unwrap();
        assert_installed(&state(&two, &record), "1.1.0", None);

        let me2 = game_with("same-files-me2", &["ME2"]);
        fs::rename(me2.join("Game/ME2"), dir.join("Game/ME2")).unwrap();
        let record = put(&dir, &source, &two, Some(&record)).unwrap();
        fs::remove_file(dir.join(win64("ME2", "ASI/Mod.asi"))).unwrap();
        let lost = state::read(&dir, &releases, &two, Some(&record));
        assert!(
            matches!(&lost, ModState::Installed { version: Some(v), missing: 1, .. } if v == "1.1.0"),
            "{lost:?}"
        );
        let record = put(&dir, &source, &two, Some(&record)).unwrap();

        let left = std::slice::from_ref(&one);
        let withdrawn = state::read(&dir, left, &one, Some(&record));
        assert!(
            matches!(&withdrawn, ModState::Installed { version: Some(v), changed: 1, .. } if v == "1.0.0"),
            "{withdrawn:?}"
        );
        let record = put(&dir, &source, &one, Some(&record)).unwrap();
        assert_part(&dir, "ME2", None);
        assert_installed(&state::read(&dir, left, &one, Some(&record)), "1.0.0", None);
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&me2).unwrap();
    }

    #[test]
    fn mods_in_a_game_the_mod_is_new_to_are_told_apart() {
        let dir = game_with("new-game-mods", &["ME1", "ME2"]);
        let one = release_for("1.0.0", &[("ME1", "1.0.0")]);
        let two = release_for("2.0.0", &[("ME1", "2.0.0"), ("ME2", "2.0.0")]);
        let source = Parts::new(&[
            ("1.0.0", &[("ME1", "1.0.0")]),
            ("2.0.0", &[("ME1", "2.0.0"), ("ME2", "2.0.0")]),
        ]);
        let record = put(&dir, &source, &one, None).unwrap();
        let new = |record| state::other_mods_in_new_parts(&dir, &two, record);
        fs::write(dir.join(win64("ME1", "ASI/Old.asi")), "another mod").unwrap();
        assert!(!new(Some(&record)).any());
        fs::create_dir_all(dir.join("Game/ME2/BioGame/DLC/DLC_MOD_X")).unwrap();
        assert_eq!(new(Some(&record)).dlc, ["DLC_MOD_X"]);
        assert!(new(Some(&record)).asi.is_empty());
        let record = put(&dir, &source, &two, Some(&record)).unwrap();
        assert!(!new(Some(&record)).any());
        fs::remove_file(dir.join(win64("ME2", "ASI/Mod.asi"))).unwrap();
        assert!(!new(Some(&record)).any());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_removed_games_folders_leave_the_record() {
        let dir = game_with("gone-folder", &["ME1", "ME2"]);
        let one = release_for("1.0.0", &[("ME1", "1.0.0"), ("ME2", "1.0.0")]);
        let source = Parts::new(&[("1.0.0", &[("ME1", "1.0.0"), ("ME2", "1.0.0")])]);
        let record = put(&dir, &source, &one, None).unwrap();
        fs::remove_dir_all(dir.join("Game/ME2")).unwrap();
        let record = put(&dir, &source, &one, Some(&record)).unwrap();
        assert_eq!(record.dirs, [win64("ME1", "ASI")]);
        assert_eq!((record.files.len(), record.loaders.len()), (1, 1));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_changes_in_any_part_when_one_cant_go_through() {
        let dir = game_with("all-or-nothing", &PARTS);
        let one = all_parts("1.0.0");
        let source = Parts::new(&[("1.0.0", &PARTS.map(|p| (p, "1.0.0")))]);
        let before = snapshot(&dir);
        let refused = install(
            &dir,
            &source,
            &one,
            None,
            &mut |_| Err("The game is running.".into()),
            &mut |_| {},
        );
        assert_eq!(refused.unwrap_err(), "The game is running.");
        assert_eq!(snapshot(&dir), before);
        let mut bad = Parts::new(&[("1.0.0", &PARTS.map(|p| (p, "1.0.0")))]);
        bad.files.insert("1.0.0/ME3-Mod.asi".into(), b"cut off".to_vec());
        assert!(put(&dir, &bad, &one, None).unwrap_err().contains("checksum"));
        assert_eq!(snapshot(&dir), before);
        fs::write(dir.join(win64("ME2", "bink2w64.dll")), "someone's").unwrap();
        let before = snapshot(&dir);
        let error = put(&dir, &source, &one, None).unwrap_err();
        assert!(error.contains(&win64("ME2", "bink2w64.dll")), "{error}");
        assert_eq!(snapshot(&dir), before);
        assert!(state::other_mods(&dir, &one, None).blocked);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failure_in_a_later_part_can_be_uninstalled() {
        let dir = game_with("later-part", &PARTS);
        fs::write(dir.join(win64("ME3", "ASI")), "in the way").unwrap();
        let before = snapshot(&dir);
        let one = all_parts("1.0.0");
        let source = Parts::new(&[("1.0.0", &PARTS.map(|p| (p, "1.0.0")))]);
        let mut pending = None;
        let result = install(
            &dir,
            &source,
            &one,
            None,
            &mut |r| {
                pending = Some(r.clone());
                Ok(())
            },
            &mut |_| {},
        );
        assert!(result.is_err());
        assert_eq!(read(&dir, &win64("ME1", "ASI/Mod.asi")), Some(content("ME1", "1.0.0")));
        uninstall(&dir, pending.as_ref(), &[]).unwrap();
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_uninstall_leaves_only_the_loader_others_need() {
        let dir = game_with("some-loaders", &PARTS);
        let one = all_parts("1.0.0");
        let source = Parts::new(&[("1.0.0", &PARTS.map(|p| (p, "1.0.0")))]);
        let record = put(&dir, &source, &one, None).unwrap();
        fs::write(dir.join(win64("ME2", "ASI/Other.asi")), "another mod").unwrap();
        assert_eq!(restored_loaders(&dir, Some(&record), &[]).len(), 2);
        uninstall(&dir, Some(&record), &[]).unwrap();
        assert_part(&dir, "ME1", None);
        assert_part(&dir, "ME3", None);
        assert_eq!(read(&dir, &win64("ME2", "bink2w64.dll")).as_deref(), Some("our proxy"));
        assert_eq!(read(&dir, &win64("ME2", "ASI/Mod.asi")), None);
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
        for tests in [false, true] {
            let latest = crate::library::latest(&releases, tests).unwrap();
            let put = |previous| install(&dir, &source, latest, previous, &mut |_| Ok(()), &mut |_| {}).unwrap();
            let record = put(None);
            let installed = state::read(&dir, &releases, latest, None);
            println!("{} in {} games: {installed:?}", latest.version, latest.parts.len());
            assert_installed(&installed, &latest.version.to_string(), None);
            let last = latest.parts.last().unwrap().loader.as_ref().unwrap();
            fs::copy(dir.join(&last.original), dir.join(&last.path)).unwrap();
            let checked = state::read(&dir, &releases, latest, None);
            println!("after a file check: {checked:?}");
            assert!(matches!(
                checked,
                ModState::Installed {
                    loader: LoaderState::Undone,
                    ..
                }
            ));
            let repaired = put(Some(&record));
            assert_installed(
                &state::read(&dir, &releases, latest, None),
                &latest.version.to_string(),
                None,
            );
            uninstall(&dir, Some(&repaired), &releases).unwrap();
            assert_eq!(snapshot(&dir), before);
            let record = put(None);
            uninstall(&dir, Some(&record), &[]).unwrap();
            assert_eq!(snapshot(&dir), before);
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
