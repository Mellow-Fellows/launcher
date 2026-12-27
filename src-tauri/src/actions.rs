// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::sync::Mutex;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{MutexGuard, TryLockError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::access;
use crate::catalog::CATALOG;
use crate::games::{self, Install};
use crate::install::{self, Step};
use crate::library::{self, Card, Check, Current, Sources};
use crate::manifest::Manifest;
use crate::record::Records;
use crate::settings::SettingsState;
use crate::state::{self, ModState};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Install,
    Update,
    Repair,
    Uninstall,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    mod_id: &'a str,
    step: Step,
}

#[derive(Default)]
pub struct Busy {
    lock: Mutex<()>,
    writing: AtomicBool,
}

impl Busy {
    pub fn writing(&self) -> bool {
        self.writing.load(Ordering::SeqCst)
    }

    pub fn hold(&self) -> Option<MutexGuard<'_, ()>> {
        match self.lock.try_lock() {
            Ok(held) => Some(held),
            Err(TryLockError::Poisoned(held)) => Some(held.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

const RUNNING: &str = "The game is running. Close it to install, update, repair or uninstall.";
pub const INSTALL_CHANGED: &str = "The game install the mods go into changed meanwhile. Have a look, then try again.";

#[tauri::command]
pub async fn mod_action(
    app: AppHandle,
    mod_id: String,
    action: Action,
    install: Option<PathBuf>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let result = run(&app, &mod_id, action, install.as_deref());
        match &result {
            Ok(()) => log!("{mod_id}: {action:?} done"),
            Err(e) => log!("{mod_id}: {action:?} failed: {e}"),
        }
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

fn target(app: &AppHandle, mod_id: &str, seen: Option<&Path>) -> Result<(Current, Install), String> {
    let entry = CATALOG.iter().find(|e| e.id == mod_id).ok_or("no such mod")?;
    let settings = app.state::<SettingsState>().get();
    let current = library::current(&app.state::<Sources>(), &settings, entry, false);
    let install = current.install.clone().ok_or("the game wasn't found")?;
    if seen.is_some_and(|seen| !games::same_folder(seen, &install.path)) {
        return Err(INSTALL_CHANGED.into());
    }
    if cfg!(debug_assertions) && std::env::var_os("MF_GAME_DIR").is_none_or(|dir| install.path != dir) {
        return Err("development builds only change the test game folder (set MF_GAME_DIR)".into());
    }
    Ok((current, install))
}

fn no_release(current: &Current) -> String {
    match &current.releases.check {
        Check::Failed(e) if current.releases.list.is_none() => e.reason.clone(),
        Check::NotChecked if current.releases.list.is_none() => "Check for updates first.".into(),
        _ => "There's no release to install yet.".into(),
    }
}

fn release_for(action: Action, current: &Current) -> Result<&Manifest, String> {
    let latest = current.latest.as_ref().ok_or_else(|| no_release(current))?;
    let installed = match (&current.state, &current.releases.list) {
        (Some(Card::Mod(ModState::Installed { version: Some(v), .. })), Some(list)) => {
            list.releases.iter().find(|r| r.version.to_string() == *v)
        }
        _ => None,
    };
    Ok(match action {
        Action::Repair => installed.unwrap_or(latest),
        _ => latest,
    })
}

fn access_dirs(action: Action, current: &Current, install: &Install) -> Result<Vec<PathBuf>, String> {
    let mut paths = current.record.as_ref().map_or_else(Vec::new, access::record_paths);
    let release = match (action, &current.record, &current.latest) {
        (Action::Uninstall, Some(_), _) => None,
        (Action::Uninstall, None, Some(latest)) => Some(latest),
        (Action::Uninstall, None, None) => {
            return Err(
                "Without our install record or the mod's releases we can't tell which files are the \
                        mod's. Check for updates, then try again."
                    .into(),
            );
        }
        _ => Some(release_for(action, current)?),
    };
    let mut parts: Vec<_> = release
        .into_iter()
        .flat_map(|r| state::supported(&install.path, r))
        .map(|s| s.part)
        .collect();
    if parts.is_empty() {
        parts = release.into_iter().flat_map(|r| &r.parts).collect();
    }
    if matches!(action, Action::Uninstall) && current.record.is_none() {
        let all = current
            .releases
            .list
            .iter()
            .flat_map(|l| l.releases.iter())
            .flat_map(|r| &r.parts);
        parts.extend(all);
    }
    paths.extend(access::release_paths(&parts));
    Ok(access::target_dirs(&install.path, &paths))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessNeeded {
    path: String,
    can_grant: bool,
}

#[tauri::command]
pub async fn check_access(
    app: AppHandle,
    mod_id: String,
    action: Action,
    install: Option<PathBuf>,
) -> Result<Option<AccessNeeded>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (current, install) = target(&app, &mod_id, install.as_deref())?;
        if current.running {
            return Err(RUNNING.into());
        }
        let dirs = access_dirs(action, &current, &install)?;
        let Some(dir) = dirs.into_iter().find(|d| !access::writable(d)) else {
            return Ok(None);
        };
        log!("{mod_id}: {} isn't writable; asking for permission", dir.display());
        Ok(Some(AccessNeeded {
            path: dir.display().to_string(),
            can_grant: cfg!(windows),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn grant_access(
    app: AppHandle,
    mod_id: String,
    action: Action,
    install: Option<PathBuf>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (current, install) = target(&app, &mod_id, install.as_deref())?;
        if current.running {
            return Err(RUNNING.into());
        }
        let dirs = access_dirs(action, &current, &install)?;
        let Some(dir) = dirs.into_iter().find(|d| !access::writable(d)) else {
            return Ok(());
        };
        if let Err(e) = access::grant(&dir) {
            log!("{mod_id}: no permission for {}: {e}", dir.display());
            return Err(e);
        }
        if !access::writable(&dir) {
            log!("{mod_id}: permission given, but {} still isn't writable", dir.display());
            return Err(format!(
                "Windows gave the permission, but {} still isn't writable.",
                dir.display()
            ));
        }
        log!("{mod_id}: permission given for {}", dir.display());
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn run(app: &AppHandle, mod_id: &str, action: Action, seen: Option<&Path>) -> Result<(), String> {
    let busy = app.state::<Busy>();
    let _busy = busy
        .lock
        .lock()
        .map_err(|_| "an earlier action failed badly; restart the launcher")?;
    let (current, install) = target(app, mod_id, seen)?;
    match &current.latest {
        Some(latest) => log!(
            "{mod_id}: {action:?} in {} ({:?}), latest v{}, now {:?}",
            install.path.display(),
            install.store,
            latest.version,
            current.state
        ),
        None => log!(
            "{mod_id}: {action:?} in {} ({:?}), no release, now {:?}",
            install.path.display(),
            install.store,
            current.state
        ),
    }
    if let Some(others) = &current.others {
        log!("{mod_id}: other mods in the game: {others:?}");
    }
    if current.running {
        return Err(RUNNING.into());
    }
    let dirs = access_dirs(action, &current, &install)?;
    if let Some(dir) = dirs.iter().find(|d| !access::writable(d)) {
        return Err(format!("the launcher can't write to {}", dir.display()));
    }
    let mut records = Records::load(library::records_path(app)?)?;
    let previous = records.get(&install.path, mod_id).cloned();
    let releases = current
        .releases
        .list
        .as_ref()
        .map(|l| l.releases.clone())
        .unwrap_or_default();

    if let Action::Uninstall = action {
        if releases.is_empty() {
            log!("{mod_id}: uninstall from the install record alone");
        }
        busy.writing.store(true, Ordering::SeqCst);
        let result = install::uninstall(&install.path, previous.as_ref(), &releases)
            .and_then(|()| records.set(&install.path, mod_id, None));
        busy.writing.store(false, Ordering::SeqCst);
        return result;
    }
    let release = release_for(action, &current)?;
    let source = current
        .releases
        .list
        .as_ref()
        .and_then(|l| l.source.clone())
        .ok_or("Check for updates first.")?;
    let game_id = CATALOG.iter().find(|e| e.id == mod_id).map_or("", |e| e.game_id);
    let result = install::install(
        &install.path,
        source.as_ref(),
        release,
        previous.as_ref(),
        &mut |pending| {
            if library::touches_running(game_id, &install.path, Some(release), previous.as_ref()) {
                return Err(RUNNING.into());
            }
            log!("{mod_id}: recorded what's about to be written (v{})", pending.version);
            records.set(&install.path, mod_id, Some(pending.clone()))?;
            busy.writing.store(true, Ordering::SeqCst);
            Ok(())
        },
        &mut |step| {
            let _ = app.emit("mod-progress", Progress { mod_id, step });
        },
    );
    let result = result.and_then(|record| records.set(&install.path, mod_id, Some(record)));
    busy.writing.store(false, Ordering::SeqCst);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::Store;
    use crate::library::ModReleases;
    use crate::record::{InstallRecord, RecordedLoader};

    fn current(record: Option<InstallRecord>) -> Current {
        Current {
            releases: ModReleases {
                list: None,
                check: Check::NotChecked,
            },
            latest: None,
            install: None,
            record,
            records_error: None,
            others: None,
            new_others: None,
            parts: Vec::new(),
            running: false,
            state: None,
            tests_hidden: false,
        }
    }

    fn install() -> Install {
        Install {
            store: Store::Folder,
            path: std::env::temp_dir().join(format!("mf-launcher-actions-{}", std::process::id())),
            prefix: None,
        }
    }

    #[test]
    fn uninstall_needs_a_record_or_releases() {
        let error = access_dirs(Action::Uninstall, &current(None), &install()).unwrap_err();
        assert!(error.contains("can't tell which files are the mod's"), "{error}");
        assert_eq!(
            access_dirs(Action::Install, &current(None), &install()).unwrap_err(),
            "Check for updates first."
        );
    }

    #[test]
    fn an_uninstall_writes_where_the_record_says() {
        let install = install();
        std::fs::create_dir_all(install.path.join("Game/Win64/ASI")).unwrap();
        let record = InstallRecord {
            version: "1.2.0".into(),
            files: vec![crate::manifest::KnownFile {
                path: "Game/Win64/ASI/Mod.asi".into(),
                sha256: String::new(),
            }],
            loaders: vec![RecordedLoader {
                path: "Game/Win64/bink2w64.dll".into(),
                original: "Game/Win64/bink2w64_original.dll".into(),
                sha256: String::new(),
                stock: String::new(),
            }],
            dirs: vec!["Game/Win64/ASI".into()],
            logs: Vec::new(),
            game: Vec::new(),
            kept_loaders: Vec::new(),
        };
        let dir = access_dirs(Action::Uninstall, &current(Some(record)), &install).unwrap();
        assert_eq!(dir, [install.path.join("Game/Win64")]);
        std::fs::remove_dir_all(&install.path).unwrap();
    }
}
