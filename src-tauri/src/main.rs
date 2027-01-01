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
mod dump;
mod fatal;
mod files;
mod games;
mod github;
mod install;
mod kept;
mod launcher;
mod launcher_update;
mod library;
mod manifest;
mod motion;
mod record;
mod running;
mod seen;
mod settings;
mod single;
mod source;
mod state;
mod ui;
mod vdf;

use std::sync::Arc;

use launcher::Launcher;

fn main() {
    library::started();
    let Some(dir) = Launcher::data_dir() else {
        eprintln!("there's no folder for the launcher's data");
        std::process::exit(1);
    };
    log::init(&dir);
    log!(
        "launcher {} ({}, {}) on {} {}",
        launcher::VERSION,
        launcher::BUILD,
        launcher_update::track(),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    log::listen();
    fatal::watch();
    let (again, told) = ui::Again::new();
    if !cfg!(debug_assertions) && !single::acquire(move || again.set()) {
        log!("the launcher runs already: its window comes forward");
        return;
    }
    launcher::clear_leftovers(&dir);
    ui::run(Arc::new(Launcher::load(dir)), told);
}
