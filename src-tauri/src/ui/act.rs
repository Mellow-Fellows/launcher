// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::path::Path;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{AsyncWindowContext, Context, WeakEntity, Window, prelude::*};

use super::dialog::{self, Answer, ask};
use super::words::{self, Kind};
use super::{Banner, Button, Do, Shell};
use crate::actions::{self, Action};
use crate::files;
use crate::install::Step;
use crate::library::{self, Ask, Check, LibraryEntry};

pub struct Run {
    pub id: &'static str,
    pub doing: &'static str,
    pub step: Option<Step>,
}

pub fn label(action: Action) -> &'static str {
    match action {
        Action::Install => "Install",
        Action::Update => "Update",
        Action::Repair => "Repair",
        Action::Uninstall => "Uninstall",
    }
}

fn doing(action: Action) -> &'static str {
    match action {
        Action::Install => "Installing",
        Action::Update => "Updating",
        Action::Repair => "Repairing",
        Action::Uninstall => "Uninstalling",
    }
}

fn failed(action: Action, text: impl Into<String>) -> Option<Banner> {
    let title = match action {
        Action::Install => "The install didn't go through.",
        Action::Update => "The update didn't go through.",
        Action::Repair => "The repair didn't go through.",
        Action::Uninstall => "The uninstall didn't go through.",
    };
    Some(Banner::error(title, text))
}

pub fn step(step: Step) -> (usize, &'static str) {
    match step {
        Step::Download => (0, "Downloading"),
        Step::Check => (1, "Checking the files"),
        Step::Loader => (2, "Setting up the loader"),
        Step::Files => (3, "Installing the mod"),
        Step::Done => (4, "Done"),
    }
}

pub const STEPS: usize = 4;

pub fn one_at_a_time() -> Banner {
    let text = "Wait until the install, update, repair or uninstall is done, then try again.";
    Banner::error("One thing at a time.", text)
}

impl Shell {
    pub fn act(&mut self, entry: LibraryEntry, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.run.is_some() {
            return;
        }
        self.banners.clear();
        self.run = Some(Run {
            id: entry.id,
            doing: doing(action),
            step: None,
        });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = run(&this, entry, action, cx).await;
            let _ = this.update_in(cx, |shell, window, cx| {
                shell.run = None;
                shell.banners.retain(|b| b.key != "closing");
                shell.banners.extend(outcome);
                shell.reload(window, cx);
                shell.check_stale(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn uninstall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(details) = &self.details else {
            return;
        };
        let (question, entry) = (dialog::uninstall(details), details.entry.clone());
        cx.spawn_in(window, async move |this, cx| {
            if let Answer::Confirm(_) = ask(&this, cx, question).await {
                let _ = this.update_in(cx, |shell, window, cx| shell.act(entry, Action::Uninstall, window, cx));
            }
        })
        .detach();
    }

    pub fn collect_logs(&mut self, id: &'static str, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.collecting {
            return;
        }
        self.collecting = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = collect(&this, id, cx).await;
            let _ = this.update(cx, |shell, cx| {
                shell.collecting = false;
                if let Some(banner) = outcome {
                    shell.show(Banner { key, ..banner }, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn back_up_saves(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if self.backing_up {
            return;
        }
        self.backing_up = true;
        cx.notify();
        let launcher = self.app.clone();
        let zip = cx.background_spawn(async move { files::backup_saves(&launcher, id.into(), None) });
        cx.spawn(async move |this, cx| {
            let zip = zip.await;
            let _ = this.update(cx, |shell, cx| {
                shell.backing_up = false;
                let banner = match zip {
                    Ok(path) => {
                        cx.reveal_path(path.as_ref());
                        Banner::ok(
                            "Your saves are backed up.",
                            format!("It's in your Downloads folder: {path}"),
                        )
                    }
                    Err(e) => Banner::error("The backup didn't go through.", e),
                };
                shell.show(banner, cx);
            });
        })
        .detach();
    }

    pub fn open_game_folder(&mut self, folder: &Path, cx: &mut Context<Self>) {
        if folder.is_dir() {
            cx.open_with_system(folder);
        } else {
            let gone = format!("{} isn't there any more.", folder.display());
            self.show(Banner::error("Couldn't open the game folder.", gone), cx);
        }
    }
}

async fn run(
    this: &WeakEntity<Shell>,
    mut entry: LibraryEntry,
    action: Action,
    cx: &mut AsyncWindowContext,
) -> Option<Banner> {
    let launcher = this.read_with(cx, |shell, _| shell.app.clone()).ok()?;
    let say = |cx: &mut AsyncWindowContext, doing, step| {
        let _ = this.update(cx, |shell, cx| {
            if let Some(run) = &mut shell.run {
                (run.doing, run.step) = (doing, step);
            }
            cx.notify();
        });
    };
    let checking = this.read_with(cx, |shell, _| shell.checking).unwrap_or(false);
    if action != Action::Uninstall && (checking || !matches!(entry.check, Check::Done)) {
        let before = words::aim(&entry, action);
        say(cx, "Checking for updates", None);
        loop {
            let app = launcher.clone();
            let entries = cx
                .background_spawn(async move { library::library(&app, Ask::Check) })
                .await;
            let fresh = entries.iter().find(|e| e.id == entry.id).cloned();
            this.update(cx, |shell, cx| shell.checked(entries, cx)).ok()?;
            let fresh = fresh?;
            match &fresh.check {
                Check::Done if words::aim(&fresh, action) == before => {
                    entry = fresh;
                    break;
                }
                Check::Done => {
                    let text = "There's something new: have a look, then try again.";
                    return Some(Banner::info("We checked for updates first.", text));
                }
                Check::Failed(e) if e.offline => {
                    if ask(this, cx, dialog::offline()).await == Answer::Cancel {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        if entry.running {
            return None;
        }
        say(cx, doing(action), None);
    }
    let id = entry.id;
    let install = entry.install.as_ref().map(|i| i.path.clone());
    if let Some(question) = dialog::others(&entry, action)
        && ask(this, cx, question).await == Answer::Cancel
    {
        return None;
    }
    let mut back_up = false;
    if action == Action::Install && entry.saves {
        match ask(this, cx, dialog::backup(entry.name)).await {
            Answer::Cancel => return None,
            answer => back_up = answer != Answer::Skip,
        }
    }
    let mut asked = Vec::new();
    loop {
        let (app, at) = (launcher.clone(), install.clone());
        let need = cx
            .background_spawn(async move { actions::check_access(&app, id.into(), action, at) })
            .await;
        let need = match need {
            Ok(None) => break,
            Ok(Some(need)) => need,
            Err(e) => return failed(action, e),
        };
        if !need.can_grant || asked.contains(&need.path) {
            let fix = "Make that folder writable for your user.";
            return failed(action, format!("The launcher can't write to {}. {fix}", need.path));
        }
        if ask(this, cx, dialog::permission(&need.path)).await == Answer::Cancel {
            return None;
        }
        asked.push(need.path);
        let (app, at) = (launcher.clone(), install.clone());
        let granted = cx
            .background_spawn(async move { actions::grant_access(&app, id.into(), action, at) })
            .await;
        match granted {
            Ok(()) => {}
            Err(e) if e == "cancelled" => return None,
            Err(e) => return Some(Banner::error("Windows didn't give the permission.", e)),
        }
    }
    let mut backup = None;
    if back_up {
        say(cx, "Backing up your saves", None);
        let (app, at) = (launcher.clone(), install.clone());
        match cx
            .background_spawn(async move { files::backup_saves(&app, id.into(), at) })
            .await
        {
            Ok(path) => backup = Some(path),
            Err(e) => {
                return Some(Banner::error(
                    "The backup didn't go through, so nothing was installed.",
                    e,
                ));
            }
        }
    }
    let first = if action == Action::Uninstall {
        Step::Files
    } else {
        Step::Download
    };
    say(cx, doing(action), Some(first));
    let (steps, mut step) = mpsc::unbounded();
    let app = launcher.clone();
    let work = cx.background_spawn(async move {
        actions::mod_action(&app, id.into(), action, install, &|step| {
            let _ = steps.unbounded_send(step);
            #[cfg(debug_assertions)]
            if let Some(ms) = std::env::var("MF_STEP_WAIT").ok().and_then(|s| s.parse().ok()) {
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }
        })
    });
    while let Some(step) = step.next().await {
        say(cx, doing(action), Some(step));
    }
    let result = work.await;
    let entries = cx
        .background_spawn(async move { library::library(&launcher, Ask::No) })
        .await;
    let fresh = entries
        .iter()
        .find(|e| e.id == id)
        .cloned()
        .unwrap_or_else(|| entry.clone());
    let _ = this.update(cx, |shell, cx| shell.set_cards(entries, cx));
    if let Err(e) = result {
        let logs = Button {
            label: "Collect logs",
            run: Do::CollectLogs(id),
        };
        return failed(action, words::failure(&e)).map(|b| Banner {
            button: Some(logs),
            ..b
        });
    }
    if action == Action::Uninstall {
        return Some(Banner::ok(
            &format!("{} is uninstalled.", entry.name),
            "Your game is back the way it was.",
        ));
    }
    let latest = entry.latest.as_ref().map(|l| l.version.clone());
    let there = words::installed(fresh.state.as_ref()).and_then(|i| i.version.map(String::from));
    let version = if action == Action::Repair {
        there.or(latest)
    } else {
        latest
    }
    .unwrap_or_default();
    let title = match action {
        Action::Install => format!("Installed v{version}."),
        Action::Update => format!("Updated to v{version}."),
        _ => "Repaired.".into(),
    };
    let mut text = format!("You're all set. {}", fresh.next);
    if !version.is_empty() {
        text += &format!(" Playing with friends? Make sure they're on v{version} too.");
    }
    if let Some(backup) = backup {
        text += &format!(" Your saves are backed up in {backup}.");
    }
    Some(Banner::ok(&title, text))
}

async fn collect(this: &WeakEntity<Shell>, id: &'static str, cx: &mut AsyncWindowContext) -> Option<Banner> {
    let launcher = this.read_with(cx, |shell, _| shell.app.clone()).ok()?;
    let dumps = cx
        .background_spawn(async move { files::crash_dumps(id.into()) })
        .await
        .unwrap_or(0);
    let mut crashes = false;
    if dumps > 0 {
        match ask(this, cx, dialog::collect_logs(dumps)).await {
            Answer::Confirm(switched) => crashes = switched,
            _ => return None,
        }
    }
    let app = launcher.clone();
    let collected = match cx
        .background_spawn(async move { files::collect_logs(&app, id.into(), crashes) })
        .await
    {
        Ok(collected) => collected,
        Err(e) => return Some(Banner::error("Couldn't collect the logs.", e)),
    };
    let _ = cx.update(|_, cx| cx.reveal_path(collected.path.as_ref()));
    let place = format!("It's in your Downloads folder: {}", collected.path);
    let ready = "The logs are ready.";
    if collected.clearable == 0 {
        return Some(Banner::ok(ready, place));
    }
    if collected.running {
        let later = "To clear the game's logs afterwards, close the game and collect them again.";
        return Some(Banner::ok(ready, format!("{place}. {later}")));
    }
    let _ = this.update(cx, |shell, cx| shell.show(Banner::ok(ready, place.clone()), cx));
    if ask(this, cx, dialog::clear_logs(collected.clearable)).await == Answer::Cancel {
        return None;
    }
    let cleared = cx
        .background_spawn(async move { files::clear_logs(&launcher, id.into()) })
        .await;
    let cleared = match cleared {
        Ok(cleared) => cleared,
        Err(e) => {
            return Some(Banner::error(
                "Couldn't clear the logs. The zip has them all the same.",
                e,
            ));
        }
    };
    let mut text = place + ".";
    if cleared.kept > 0 {
        text += &format!(
            " {} couldn't be deleted (in use or protected).",
            words::count(cleared.kept, "log")
        );
    }
    if cleared.changed > 0 {
        text += &format!(
            " {} had new lines since the zip and stayed.",
            words::count(cleared.changed, "log")
        );
    }
    let title = if cleared.cleared > 0 {
        "Logs collected and cleared."
    } else {
        ready
    };
    Some(Banner {
        kind: Kind::Ok,
        ..Banner::ok(title, text)
    })
}
