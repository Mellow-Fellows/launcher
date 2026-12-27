// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod log;
mod access;
mod actions;
mod app;
mod catalog;
mod files;
mod games;
mod github;
mod install;
mod kept;
mod launcher_update;
mod library;
mod manifest;
mod record;
mod running;
mod settings;
mod source;
mod state;
mod vdf;

use tauri::{Emitter, Manager, WindowEvent};

fn main() {
    let builder = tauri::Builder::default();
    let builder = if cfg!(debug_assertions) {
        builder
    } else {
        builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            log!("started again: the open window comes forward");
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
    };
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(actions::Busy::default())
        .manage(files::CollectedLogs::default())
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            log::init(&dir);
            log!(
                "launcher {} ({}, {}) on {} {}",
                app.package_info().version,
                option_env!("MF_BUILD").unwrap_or("dev"),
                launcher_update::track(),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            app.manage(settings::SettingsState::load(dir.join("settings.json")));
            app.manage(library::Sources::new(dir.clone()));
            if let Err(e) = settings::init_credential_store() {
                log!("no credential store, so no token for private builds: {e}");
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.state::<actions::Busy>().writing()
            {
                api.prevent_close();
                log!("closing waits: the game folder is being changed");
                let _ = window.unminimize();
                let _ = window.set_focus();
                let _ = window.emit("close-refused", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            library::library,
            library::details,
            library::games,
            library::add_folder,
            library::remove_folder,
            library::pick_install_for_mods,
            actions::mod_action,
            actions::check_access,
            actions::grant_access,
            files::collect_logs,
            files::clear_logs,
            files::backup_saves,
            app::get_settings,
            app::set_settings,
            app::set_token,
            app::about,
            app::third_party_notices,
            app::open_folder,
            launcher_update::check_launcher_update,
            launcher_update::install_launcher_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the launcher");
}
