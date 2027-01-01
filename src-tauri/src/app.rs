// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::BTreeMap;

use crate::launcher::Launcher;
use serde::{Deserialize, Serialize};

use crate::catalog::CATALOG;
use crate::settings;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub welcome_done: bool,
    pub check_at_start: bool,
    pub test_builds: bool,
    pub developer: bool,
    pub private_repos: BTreeMap<String, String>,
    pub mods: Vec<ModName>,
    pub has_token: bool,
    pub token_store: TokenStore,
    pub launcher_repo: Option<&'static str>,
    pub data_dir: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenStore {
    pub name: &'static str,
    pub entry: &'static str,
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct ModName {
    pub id: &'static str,
    pub name: &'static str,
}

#[derive(Clone, Default)]
pub struct TokenState {
    pub saved: bool,
    pub error: Option<String>,
}

pub fn token_state() -> TokenState {
    TokenState {
        saved: matches!(settings::token(), Ok(Some(_))),
        error: settings::credential_store_error(),
    }
}

pub fn get_settings(app: &Launcher, token: &TokenState) -> SettingsView {
    let s = app.settings.get();
    SettingsView {
        welcome_done: s.welcome_done,
        check_at_start: s.check_at_start,
        test_builds: s.test_builds,
        developer: s.developer,
        private_repos: s.private_repos,
        mods: CATALOG.iter().map(|e| ModName { id: e.id, name: e.name }).collect(),
        has_token: token.saved,
        token_store: TokenStore {
            name: settings::credential_store_name(),
            entry: settings::ENTRY_NAME,
            error: token.error.clone(),
        },
        launcher_repo: crate::launcher_update::internal_repo(),
        data_dir: app.dir.display().to_string(),
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsChange {
    pub welcome_done: Option<bool>,
    pub check_at_start: Option<bool>,
    pub test_builds: Option<bool>,
    pub developer: Option<bool>,
    pub private_repos: Option<BTreeMap<String, String>>,
}

pub fn set_settings(app: &Launcher, change: SettingsChange) -> Result<(), String> {
    if let Some(repos) = &change.private_repos
        && let Some(bad) = repos.values().find(|r| !r.is_empty() && !settings::is_repo(r))
    {
        return Err(format!("“{bad}” isn't a GitHub repository (owner/name)."));
    }
    app.settings.update(|s| {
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

pub fn set_token(token: String) -> Result<(), String> {
    let token = token.trim();
    settings::set_token((!token.is_empty()).then_some(token))
}

pub fn third_party_notices() -> &'static str {
    include_str!("../../THIRD-PARTY-NOTICES.txt")
}
