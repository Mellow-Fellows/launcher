// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::catalog::CATALOG;
use crate::library::{self, Sources};
use crate::settings::{self, SettingsState};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    welcome_done: bool,
    check_at_start: bool,
    test_builds: bool,
    developer: bool,
    private_repos: BTreeMap<String, String>,
    mods: Vec<ModName>,
    has_token: bool,
    token_store: TokenStore,
    launcher_repo: Option<&'static str>,
    data_dir: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TokenStore {
    name: &'static str,
    entry: &'static str,
    error: Option<String>,
}

#[derive(Serialize)]
struct ModName {
    id: &'static str,
    name: &'static str,
}

#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Result<SettingsView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<SettingsState>().get();
        Ok(SettingsView {
            welcome_done: s.welcome_done,
            check_at_start: s.check_at_start,
            test_builds: s.test_builds,
            developer: s.developer,
            private_repos: s.private_repos,
            mods: CATALOG
                .iter()
                .filter(|e| !e.coming_later)
                .map(|e| ModName { id: e.id, name: e.name })
                .collect(),
            has_token: matches!(settings::token(), Ok(Some(_))),
            token_store: TokenStore {
                name: settings::credential_store_name(),
                entry: settings::ENTRY_NAME,
                error: settings::credential_store_error(),
            },
            launcher_repo: crate::launcher_update::internal_repo(),
            data_dir: app
                .path()
                .app_local_data_dir()
                .map_err(|e| e.to_string())?
                .display()
                .to_string(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsChange {
    welcome_done: Option<bool>,
    check_at_start: Option<bool>,
    test_builds: Option<bool>,
    developer: Option<bool>,
    private_repos: Option<BTreeMap<String, String>>,
}

#[tauri::command]
pub fn set_settings(app: AppHandle, change: SettingsChange) -> Result<(), String> {
    if let Some(repos) = &change.private_repos
        && let Some(bad) = repos.values().find(|r| !r.is_empty() && !settings::is_repo(r))
    {
        return Err(format!("“{bad}” isn't a GitHub repository (owner/name)."));
    }
    app.state::<SettingsState>().update(|s| {
        if let Some(v) = change.welcome_done {
            s.welcome_done = v;
        }
        if let Some(v) = change.check_at_start {
            s.check_at_start = v;
        }
        if let Some(v) = change.test_builds {
            s.test_builds = v;
        }
        if let Some(v) = change.developer {
            s.developer = v;
        }
        if let Some(repos) = change.private_repos {
            s.private_repos = repos.into_iter().filter(|(_, r)| !r.is_empty()).collect();
        }
    })?;
    Ok(())
}

#[tauri::command]
pub async fn set_token(token: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let token = token.trim();
        settings::set_token((!token.is_empty()).then_some(token))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    version: String,
    build: &'static str,
    track: &'static str,
}

#[tauri::command]
pub fn third_party_notices() -> &'static str {
    include_str!("../../THIRD-PARTY-NOTICES.txt")
}

#[tauri::command]
pub fn about(app: AppHandle) -> About {
    About {
        version: app.package_info().version.to_string(),
        build: option_env!("MF_BUILD").unwrap_or("dev"),
        track: crate::launcher_update::track(),
    }
}

#[tauri::command]
pub async fn open_folder(app: AppHandle, which: String, mod_id: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = match which.as_str() {
            "data" => {
                let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                dir
            }
            "game" => {
                let entry = CATALOG
                    .iter()
                    .find(|e| Some(e.id) == mod_id.as_deref() && !e.coming_later)
                    .ok_or("no such mod")?;
                let settings = app.state::<SettingsState>().get();
                library::current(&app.state::<Sources>(), &settings, entry, false)
                    .install
                    .ok_or("the game wasn't found")?
                    .path
            }
            _ => return Err("no such folder".into()),
        };
        app.opener()
            .open_path(path.display().to_string(), None::<&str>)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
