// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::launcher::Launcher;
use zip::write::SimpleFileOptions;

use crate::catalog::{CATALOG, CatalogEntry};
use crate::dump;
use crate::games;
use crate::library::{self, Check};

const LOG_EXTENSION: &str = "log";

#[derive(Clone, Debug, PartialEq)]
struct Zipped {
    path: PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl Zipped {
    fn of(path: &Path) -> Option<Zipped> {
        let meta = fs::symlink_metadata(path).ok()?;
        Some(Zipped {
            path: path.to_path_buf(),
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

#[derive(Default)]
pub struct CollectedLogs(Mutex<Vec<(String, PathBuf, Vec<Zipped>)>>);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Collected {
    pub path: String,
    pub clearable: usize,
    pub running: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleared {
    pub cleared: usize,
    pub kept: usize,
    pub changed: usize,
}

pub fn crash_dumps(mod_id: String) -> Result<usize, String> {
    let entry = catalog_entry(&mod_id)?;
    Ok(dump::recent(&games::exe_names(entry.game_id)).len())
}

pub fn collect_logs(app: &Launcher, mod_id: String, crashes: bool) -> Result<Collected, String> {
    let entry = catalog_entry(&mod_id)?;
    let mut files = Vec::new();
    let mut clearable = Vec::new();
    let mut running = false;
    let data = &app.dir;
    for path in crate::log::files(data).into_iter().filter(|p| p.is_file()) {
        files.push((format!("launcher/{}", name(&path, data)), path));
    }
    let mut summary = format!(
        "{} logs\nlauncher {} ({}, {})\nsystem: {} {}\n",
        entry.name,
        crate::launcher::VERSION,
        option_env!("MF_BUILD").unwrap_or("dev"),
        crate::launcher_update::track(),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    let settings = app.settings.get();
    let current = library::current(&app.sources, &settings, entry, library::Ask::No);
    match (&current.latest, &current.releases.list) {
        (Some(latest), _) => summary += &format!("latest release: v{}\n", latest.version),
        (None, Some(_)) => summary += "releases: none yet\n",
        (None, None) => {}
    }
    match &current.releases.check {
        Check::Done => {}
        Check::NotChecked => summary += "releases: not checked yet this session\n",
        Check::NoSource => summary += "releases: no release source\n",
        Check::Failed(e) => summary += &format!("releases: the last check failed: {}\n", e.reason),
    }
    match &current.install {
        Some(install) => {
            let mut logs = Vec::new();
            let list = current.releases.list.as_ref();
            let recorded_release = current
                .record
                .as_ref()
                .and_then(|r| list.and_then(|l| l.releases.iter().find(|m| m.version.to_string() == r.version)));
            let release = recorded_release.or(current.latest.as_ref());
            let paths = current
                .record
                .iter()
                .flat_map(|r| r.logs.iter().map(String::as_str))
                .chain(
                    release
                        .into_iter()
                        .flat_map(|r| &r.parts)
                        .flat_map(|p| &p.logs)
                        .map(String::as_str),
                )
                .chain(entry.logs.iter().copied());
            for path in paths.filter(|p| crate::manifest::check_path(p).is_ok()) {
                collect(&install.path.join(path), &mut logs);
            }
            let mut seen = std::collections::HashSet::new();
            logs.sort();
            logs.retain(|p| seen.insert(name(p, &install.path).to_lowercase()));
            let (readable, unreadable): (Vec<PathBuf>, Vec<PathBuf>) =
                logs.into_iter().partition(|p| fs::File::open(p).is_ok());
            for p in &unreadable {
                summary += &format!("couldn't read: {}\n", name(p, &install.path));
            }
            let ours: Vec<PathBuf> = entry
                .logs
                .iter()
                .map(|d| install.path.join(d))
                .filter(|d| d.is_dir())
                .collect();
            clearable = readable
                .iter()
                .filter(|_| unreadable.is_empty())
                .filter(|p| is_log(p) && ours.iter().any(|d| p.starts_with(d)))
                .filter_map(|p| Zipped::of(p))
                .collect();
            running = !games::running(entry.game_id, &install.path).is_empty();
            files.extend(readable.into_iter().map(|p| (name(&p, &install.path), p)));
            let record = match (&current.record, &current.records_error) {
                (Some(r), _) => format!(
                    "v{} (loaders: {} ours, {} kept)",
                    r.version,
                    r.loaders.len(),
                    r.kept_loaders.len()
                ),
                (None, Some(e)) => format!("installs.json can't be read: {e}"),
                (None, None) => "none".into(),
            };
            let versions: Vec<String> = games::versions(entry.game_id, &install.path)
                .into_iter()
                .map(|(part, version)| format!("{part} {version}"))
                .collect();
            let others = match (&current.others, &current.latest) {
                (Some(others), _) => others.summary(),
                (None, Some(_)) => "none found in the latest release's games".into(),
                (None, None) => "not looked for (no release known)".into(),
            };
            summary += &format!(
                "game folder: {} ({:?})\ngame version: {}\nthe latest release's games: {:?}\nmod: {:?}\ninstall record: {record}\nother mods: {others}\n",
                install.path.display(),
                install.store,
                if versions.is_empty() {
                    "unknown".into()
                } else {
                    versions.join(", ")
                },
                current.parts,
                current.state,
            );
        }
        None => summary += "game: not found\n",
    }
    let mut extra = Vec::new();
    if crashes {
        let dumps = dump::recent(&games::exe_names(entry.game_id));
        summary += &format!(
            "crash dumps: {} (reduced: no game memory but the stacks)\n",
            dumps.len()
        );
        extra.extend(dumps.into_iter().map(|d| (format!("crashes/{}", d.name), d.data)));
    }
    let crashes = extra.len();
    extra.push(("summary.txt".to_string(), crate::log::scrub(&summary).into_bytes()));
    let out = output(&format!("{}-logs", entry.id))?;
    write_zip(&out, &files, &extra)?;
    log!(
        "{}: logs collected ({} files, {crashes} crash dumps)",
        entry.id,
        files.len()
    );
    let count = clearable.len();
    let state = &app.collected;
    let mut collected = state.0.lock().unwrap_or_else(|e| e.into_inner());
    collected.retain(|(id, _, _)| id != entry.id);
    if let Some(install) = &current.install {
        collected.push((entry.id.to_string(), install.path.clone(), clearable));
    }
    Ok(Collected {
        path: out.display().to_string(),
        clearable: count,
        running,
    })
}

pub fn backup_saves(app: &Launcher, mod_id: String, install: Option<PathBuf>) -> Result<String, String> {
    let entry = catalog_entry(&mod_id)?;
    let settings = app.settings.get();
    let seen = install;
    let install = library::current(&app.sources, &settings, entry, library::Ask::No)
        .install
        .ok_or("the game wasn't found")?;
    if seen.is_some_and(|seen| !games::same_folder(&seen, &install.path)) {
        return Err(crate::actions::INSTALL_CHANGED.into());
    }
    let saves = games::saves_dir(entry.game_id, &install).ok_or("We couldn't find your saves for this game.")?;
    let mut files = Vec::new();
    collect_all(&saves, &mut files);
    if files.is_empty() {
        return Err("There are no saves to back up yet.".into());
    }
    let files: Vec<(String, PathBuf)> = files.into_iter().map(|p| (name(&p, &saves), p)).collect();
    let out = output(&format!("{}-saves", entry.game_id))?;
    write_zip(&out, &files, &[])?;
    log!("{}: {} saves backed up", entry.id, files.len());
    Ok(out.display().to_string())
}

pub fn clear_logs(app: &Launcher, mod_id: String) -> Result<Cleared, String> {
    let entry = catalog_entry(&mod_id)?;
    let taken = {
        let state = &app.collected;
        let mut collected = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let at = collected.iter().position(|(id, _, _)| id == entry.id);
        at.map(|at| collected.remove(at))
    };
    let Some((_, folder, logs)) = taken else {
        return Err("Collect the logs first: only logs that are in a zip are cleared.".into());
    };
    if !games::running(entry.game_id, &folder).is_empty() {
        let state = &app.collected;
        state
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((entry.id.to_string(), folder, logs));
        return Err("The game is running. Close it, then clear the logs.".into());
    }
    let Cleared { cleared, kept, changed } = clear(&folder, &logs);
    log!(
        "{}: logs cleared ({cleared} deleted, {kept} couldn't be, {changed} written to since)",
        entry.id
    );
    Ok(Cleared { cleared, kept, changed })
}

fn is_log(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case(LOG_EXTENSION))
}

fn clear(folder: &Path, logs: &[Zipped]) -> Cleared {
    let mut done = Cleared {
        cleared: 0,
        kept: 0,
        changed: 0,
    };
    let Ok(root) = folder.canonicalize() else { return done };
    for log in logs {
        let inside = log.path.canonicalize().is_ok_and(|p| p.starts_with(&root));
        if !inside || !is_log(&log.path) || !fs::symlink_metadata(&log.path).is_ok_and(|m| m.is_file()) {
            continue;
        }
        if Zipped::of(&log.path).as_ref() != Some(log) {
            log!("logs: {} stays: written to since the zip", name(&log.path, folder));
            done.changed += 1;
            continue;
        }
        match fs::remove_file(&log.path) {
            Ok(()) => done.cleared += 1,
            Err(e) => {
                log!("logs: {} stays: {e}", name(&log.path, folder));
                done.kept += 1;
            }
        }
    }
    done
}

fn catalog_entry(mod_id: &str) -> Result<&'static CatalogEntry, String> {
    Ok(CATALOG.iter().find(|e| e.id == mod_id).ok_or("no such mod")?)
}

fn name(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn collect(path: &Path, files: &mut Vec<PathBuf>) {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    if path.is_dir() {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            collect(&entry.path(), files);
        }
    } else if path.is_file() && is_log(path) {
        files.push(path.to_path_buf());
    }
}

fn collect_all(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_all(&path, files);
        } else if path.is_file() {
            files.push(path);
        }
    }
}

fn output(name: &str) -> Result<PathBuf, String> {
    let dir = dirs::download_dir()
        .or_else(dirs::home_dir)
        .ok_or("no Downloads folder")?;
    Ok(dir.join(format!("{name}-{}.zip", timestamp())))
}

fn write_zip(out: &Path, files: &[(String, PathBuf)], extra: &[(String, Vec<u8>)]) -> Result<(), String> {
    let mut part = out.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let result = write_zip_to(&part, files, extra)
        .and_then(|()| fs::rename(&part, out).map_err(|e| format!("{}: {e}", out.display())));
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn write_zip_to(out: &Path, files: &[(String, PathBuf)], extra: &[(String, Vec<u8>)]) -> Result<(), String> {
    let error = |e: &dyn std::fmt::Display| format!("{}: {e}", out.display());
    let mut zip = zip::ZipWriter::new(fs::File::create(out).map_err(|e| error(&e))?);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(9));
    for (name, file) in files {
        let mut source = fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let large = source.metadata().is_ok_and(|m| m.len() >= u64::from(u32::MAX) / 2);
        zip.start_file(name.as_str(), options.large_file(large))
            .map_err(|e| error(&e))?;
        io::copy(&mut source, &mut zip).map_err(|e| error(&e))?;
    }
    for (name, data) in extra {
        zip.start_file(name.as_str(), options).map_err(|e| error(&e))?;
        zip.write_all(data).map_err(|e| error(&e))?;
    }
    zip.finish().map_err(|e| error(&e))?;
    Ok(())
}

fn timestamp() -> String {
    let (y, m, d, h, min, s) = crate::log::utc(crate::log::unix_now());
    format!("{y:04}{m:02}{d:02}-{h:02}{min:02}{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn a_large_log_goes_into_the_zip_whole() {
        let dir = std::env::temp_dir().join(format!("mf-launcher-files-{}", std::process::id()));
        fs::create_dir_all(dir.join("MECoop/A")).unwrap();
        let log = dir.join("MECoop/A/dump.log");
        let mut text = String::new();
        for i in 0..800_000 {
            text += &format!("12:34:56.{:03}  net: line {i} of a long session\n", i % 1000);
        }
        assert!(text.len() > 32 * 1024 * 1024);
        fs::write(&log, &text).unwrap();
        fs::write(dir.join("MECoop/A/crash.dmp"), b"not a log").unwrap();

        let mut logs = Vec::new();
        collect(&dir.join("MECoop"), &mut logs);
        assert_eq!(logs, std::slice::from_ref(&log));
        let out = dir.join("logs.zip");
        let extra = [("summary.txt".to_string(), b"summary".to_vec())];
        write_zip(&out, &[(name(&log, &dir), log)], &extra).unwrap();
        assert!(fs::metadata(&out).unwrap().len() < text.len() as u64 / 4);

        let mut zip = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
        let mut back = String::new();
        zip.by_name("MECoop/A/dump.log")
            .unwrap()
            .read_to_string(&mut back)
            .unwrap();
        assert!(back == text, "the log came back changed");
        assert!(zip.by_name("summary.txt").is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_logs_are_collected_from_both_of_me_coops_layouts() {
        let dir = std::env::temp_dir().join(format!("mf-launcher-layouts-{}", std::process::id()));
        let old = "Game/ME1/Binaries/Win64/MECoop/A";
        let new = "Game/ME2/Binaries/Win64/MECoop/Logs";
        for (folder, files) in [
            (
                old,
                &["dump.log", "loader.log", "partner.txt", "player.txt", "last_host.txt"][..],
            ),
            (new, &["dump.log", "loader.log"][..]),
        ] {
            fs::create_dir_all(dir.join(folder)).unwrap();
            for f in files {
                fs::write(dir.join(folder).join(f), f).unwrap();
            }
        }
        let mut logs = Vec::new();
        for path in CATALOG[0].logs {
            collect(&dir.join(path), &mut logs);
        }
        let mut names: Vec<String> = logs.iter().map(|p| name(p, &dir)).collect();
        names.sort();
        let expected: Vec<String> = [old, new]
            .iter()
            .flat_map(|d| ["dump.log", "loader.log"].map(|f| format!("{d}/{f}")))
            .collect();
        assert_eq!(names, expected);

        let zipped: Vec<Zipped> = logs.iter().filter_map(|p| Zipped::of(p)).collect();
        assert_eq!(clear(&dir, &zipped).cleared, 4);
        assert!(dir.join(old).join("partner.txt").exists(), "the settings stay");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clearing_deletes_only_the_zipped_log_files_as_they_were() {
        let dir = std::env::temp_dir().join(format!("mf-launcher-clear-{}", std::process::id()));
        let game = dir.join("game");
        let mecoop = game.join("Game/ME2/Binaries/Win64/MECoop");
        fs::create_dir_all(&mecoop).unwrap();
        for f in ["dump.log", "loader.log", "old.log", "name.txt"] {
            fs::write(mecoop.join(f), f).unwrap();
        }
        let outside = dir.join("elsewhere.log");
        fs::write(&outside, "x").unwrap();
        let later = mecoop.join("later.log");

        let mut logs = Vec::new();
        for path in CATALOG[0].logs {
            collect(&game.join(path), &mut logs);
        }
        logs.sort();
        assert_eq!(logs.len(), 3, "the .txt isn't a log: {logs:?}");
        let zipped: Vec<Zipped> = logs
            .iter()
            .chain([&outside, &mecoop.join("name.txt")])
            .filter_map(|p| Zipped::of(p))
            .collect();
        fs::write(&later, "new").unwrap();
        fs::write(mecoop.join("dump.log"), "dump.log and a new session").unwrap();

        let done = clear(&game, &zipped);
        assert_eq!((done.cleared, done.kept, done.changed), (2, 0, 1));
        assert!(!mecoop.join("loader.log").exists() && !mecoop.join("old.log").exists());
        assert!(mecoop.join("dump.log").exists(), "written to since the zip: kept");
        assert!(mecoop.join("name.txt").exists(), "a .txt is the mod's settings: kept");
        assert!(later.exists() && outside.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
