// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;
use zip::write::SimpleFileOptions;

use crate::catalog::{CATALOG, CatalogEntry};
use crate::games;
use crate::library::{self, Check, Sources};
use crate::settings::SettingsState;

const LOG_EXTENSIONS: &[&str] = &["log", "txt"];

#[tauri::command]
pub async fn collect_logs(app: AppHandle, mod_id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let entry = catalog_entry(&mod_id)?;
        let mut files = Vec::new();
        let data = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
        for path in crate::log::files(&data).into_iter().filter(|p| p.is_file()) {
            files.push((format!("launcher/{}", name(&path, &data)), path));
        }
        let mut summary = format!(
            "{} logs\nlauncher {} ({}, {})\nsystem: {} {}\n",
            entry.name,
            app.package_info().version,
            option_env!("MF_BUILD").unwrap_or("dev"),
            crate::launcher_update::track(),
            std::env::consts::OS,
            std::env::consts::ARCH,
        );
        let settings = app.state::<SettingsState>().get();
        let current = library::current(&app.state::<Sources>(), &settings, entry, false);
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
                let paths: &[String] = match (&current.record, recorded_release) {
                    (Some(record), _) if !record.logs.is_empty() => &record.logs,
                    (_, Some(release)) => &release.logs,
                    _ => current.latest.as_ref().map_or(&[], |l| &l.logs),
                };
                for path in paths.iter().filter(|p| crate::manifest::check_path(p).is_ok()) {
                    collect(&install.path.join(path), &mut logs);
                }
                files.extend(logs.into_iter().map(|p| (name(&p, &install.path), p)));
                let record = match (&current.record, &current.records_error) {
                    (Some(r), _) => format!("v{} (the loader ours: {})", r.version, r.loader.is_some()),
                    (None, Some(e)) => format!("installs.json can't be read: {e}"),
                    (None, None) => "none".into(),
                };
                summary += &format!(
                    "game folder: {} ({:?})\ngame version: {}\nmod: {:?}\ninstall record: {record}\n",
                    install.path.display(),
                    install.store,
                    games::exe_version(entry.game_id, entry.part, &install.path).unwrap_or_else(|| "unknown".into()),
                    current.state,
                );
            }
            None => summary += "game: not found\n",
        }
        let out = output(&format!("{}-logs", entry.id))?;
        write_zip(&out, &files, Some(("summary.txt", &crate::log::scrub(&summary))))?;
        log!("{}: logs collected ({} files)", entry.id, files.len());
        show(&app, &out);
        Ok(out.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn backup_saves(app: AppHandle, mod_id: String, install: Option<PathBuf>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let entry = catalog_entry(&mod_id)?;
        let settings = app.state::<SettingsState>().get();
        let seen = install;
        let install = library::current(&app.state::<Sources>(), &settings, entry, false)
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
        write_zip(&out, &files, None)?;
        log!("{}: {} saves backed up", entry.id, files.len());
        show(&app, &out);
        Ok(out.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn catalog_entry(mod_id: &str) -> Result<&'static CatalogEntry, String> {
    Ok(CATALOG
        .iter()
        .find(|e| e.id == mod_id && !e.coming_later)
        .ok_or("no such mod")?)
}

fn name(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn collect(path: &Path, files: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            collect(&entry.path(), files);
        }
    } else if path
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| LOG_EXTENSIONS.contains(&x.to_ascii_lowercase().as_str()))
    {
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

fn write_zip(out: &Path, files: &[(String, PathBuf)], extra: Option<(&str, &str)>) -> Result<(), String> {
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

fn write_zip_to(out: &Path, files: &[(String, PathBuf)], extra: Option<(&str, &str)>) -> Result<(), String> {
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
    if let Some((name, text)) = extra {
        zip.start_file(name, options).map_err(|e| error(&e))?;
        zip.write_all(text.as_bytes()).map_err(|e| error(&e))?;
    }
    zip.finish().map_err(|e| error(&e))?;
    Ok(())
}

fn show(app: &AppHandle, path: &Path) {
    let _ = app.opener().reveal_item_in_dir(path);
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
        write_zip(&out, &[(name(&log, &dir), log)], Some(("summary.txt", "summary"))).unwrap();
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
}
