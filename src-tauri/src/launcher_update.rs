// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Error, Updater, UpdaterExt};

use crate::actions::Busy;
use crate::github::{CONNECT_TIMEOUT, GitHub};

const READ_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherUpdate {
    version: String,
}

pub fn internal_repo() -> Option<&'static str> {
    if option_env!("MF_TRACK") == Some("internal") {
        option_env!("MF_INTERNAL_REPO")
    } else {
        None
    }
}

pub fn track() -> &'static str {
    if internal_repo().is_some() {
        "internal"
    } else {
        "public"
    }
}

async fn updater(app: &AppHandle) -> Result<Updater, String> {
    let builder = app
        .updater_builder()
        .configure_client(|client| client.connect_timeout(CONNECT_TIMEOUT).read_timeout(READ_TIMEOUT));
    let Some(repo) = internal_repo() else {
        return builder.build().map_err(|e| e.to_string());
    };
    let (token, manifest) = tauri::async_runtime::spawn_blocking(move || {
        let token = crate::settings::token()?
            .ok_or("an internal launcher's updates need the GitHub token (Settings › Private builds)")?;
        let manifest = GitHub::new(repo, Some(token.clone()))
            .launcher_manifest()
            .map_err(|e| e.reason)?
            .ok_or_else(|| format!("{repo} has no internal launcher release yet"))?;
        Ok::<_, String>((token, manifest))
    })
    .await
    .map_err(|e| e.to_string())??;
    let endpoint = manifest.parse().map_err(|e| format!("{manifest}: {e}"))?;
    let api = |e: Error| e.to_string();
    builder
        .endpoints(vec![endpoint])
        .map_err(api)?
        .header("Authorization", format!("Bearer {token}"))
        .map_err(api)?
        .header("Accept", "application/octet-stream")
        .map_err(api)?
        .header("X-GitHub-Api-Version", "2022-11-28")
        .map_err(api)?
        .build()
        .map_err(api)
}

#[tauri::command]
pub async fn check_launcher_update(app: AppHandle) -> Option<LauncherUpdate> {
    let updater = match updater(&app).await {
        Ok(updater) => updater,
        Err(e) => {
            log!("launcher update: no check: {e}");
            return None;
        }
    };
    let update = match updater.check().await {
        Ok(update) => update?,
        Err(e) => {
            log!("launcher update: the check failed: {}", crate::log::causes(&e));
            return None;
        }
    };
    log!("launcher update: v{} is out", update.version);
    Some(LauncherUpdate {
        version: update.version,
    })
}

#[tauri::command]
pub async fn install_launcher_update(app: AppHandle) -> Result<(), String> {
    const BUSY: &str = "Wait until the mod's install is done, then restart.";
    if app.state::<Busy>().hold().is_none() {
        return Err(BUSY.into());
    }
    let failed = |e: Error| {
        log!("launcher update: failed: {}", crate::log::causes(&e));
        e.to_string()
    };
    let Some(update) = updater(&app).await?.check().await.map_err(failed)? else {
        return Err("there's no newer launcher".into());
    };
    log!("launcher update: downloading v{}", update.version);
    let bytes = update.download(|_, _| {}, || {}).await.map_err(failed)?;
    let busy = app.state::<Busy>();
    let Some(_held) = busy.hold() else {
        return Err(BUSY.into());
    };
    log!("launcher update: installing v{}", update.version);
    update.install(&bytes).map_err(failed)?;
    app.restart()
}
