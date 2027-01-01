// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use gpui::{
    AnimationExt, AnyElement, ClipboardItem, Context, Div, FontWeight, Role, div, img, prelude::*, px, relative, rgb,
};

use super::act::one_at_a_time;
use super::dialog::bullet;
use super::library::{is_test, progress, rich, unstable, verified};
use super::theme::*;
use super::words::{self, Kind, Note, Style, What};
use super::{Layout, Page, Shell};
use crate::actions::Action;
use crate::library::{Card, Check, Details, Notes};
use crate::manifest::Channel;
use crate::state::{ModState, PartState};

impl Shell {
    pub fn mod_details(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let page = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(18.))
            .child(self.back("Library", Page::Library, cx));
        let known = || self.entries.iter().find(|e| self.page == Page::Mod(e.id));
        let Some(entry) = self.details.as_ref().map(|d| &d.entry).or_else(known) else {
            return page.children(self.loading());
        };
        let view = words::shown(entry, self.checking);
        let there = words::installed(entry.state.as_ref());
        let run = self.run.as_ref().filter(|r| r.id == entry.id);
        let status = match run {
            Some(run) => tag(Kind::Progress, run.doing),
            None if entry.running => tag(Kind::Neutral, "Game is running"),
            None => tag(view.tag.0, view.tag.1),
        };
        let fine = there
            .as_ref()
            .filter(|i| i.damage().is_empty() && !i.game_changed)
            .and_then(|i| i.version);
        let head = div()
            .flex()
            .items_center()
            .gap(px(20.))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_end()
                    .justify_center()
                    .size(px(88.))
                    .pb(px(14.))
                    .rounded(px(20.))
                    .bg(rgb(BG_DEEP))
                    .child(img("sparkle.svg").absolute().top(px(12.)).right(px(14.)).h(px(14.)))
                    .child(img("fellow-sage.svg").h(px(36.)))
                    .child(img("fellow-honey.svg").h(px(30.))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(4.))
                    .child(label(entry.game, SAGE))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(12.))
                            .child(title(entry.name, 32., 40.))
                            .child(status)
                            .when(is_test(entry), |d| d.child(unstable())),
                    )
                    .children(fine.map(verified)),
            );
        let page = page.child(head).child(body(entry.about).max_w(px(640.)));
        let Some(details) = &self.details else {
            return page.children(self.loading());
        };
        let actions = match run.and_then(|r| r.step) {
            Some(step) => progress(step).into_any_element(),
            None => self.mod_actions(details, view.action, cx).into_any_element(),
        };
        let notes = self.release_notes(details, cx);
        let versions = self.versions(details, cx);
        let grid = div().flex().items_start().gap(px(16.));
        let grid = if layout == Layout::Compact {
            grid.flex_col().child(notes.w_full()).child(versions.w_full())
        } else {
            grid.child(notes.w(relative(0.59))).child(versions.flex_1())
        };
        page.child(actions)
            .child(grid)
            .when(!details.files.is_empty(), |d| {
                d.child(self.what_gets_installed(details, cx))
            })
            .child(meta(entry.disclaimer).text_size(px(12.)).line_height(px(18.)))
    }

    fn mod_actions(&self, details: &Details, main: Option<words::Main>, cx: &mut Context<Self>) -> Div {
        let entry = &details.entry;
        let id = entry.id;
        let main = main.filter(|m| matches!(m.what, What::Act(_))).map(|mut main| {
            if let (What::Act(Action::Update), Some(latest)) = (main.what, &entry.latest) {
                main.label = format!("Update to v{}", latest.version);
            }
            self.main_button(entry, main, cx)
        });
        let free = self.run.is_none();
        let installed = words::installed(entry.state.as_ref()).is_some() || details.recorded.is_some();
        let can_uninstall = free && !entry.running;
        let backup = free && !self.backing_up;
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .children(main)
            .children(details.saves.is_some().then(|| {
                button("backup", Style::Ghost, Some("save"), "Back up my saves", backup).when(backup, |b| {
                    b.on_click(cx.listener(move |shell, _, _, cx| shell.back_up_saves(id, cx)))
                })
            }))
            .children(entry.install.as_ref().map(|install| {
                let folder = install.path.clone();
                button("folder", Style::Ghost, Some("folder"), "Open game folder", free).when(free, |b| {
                    b.on_click(cx.listener(move |shell, _, _, cx| shell.open_game_folder(&folder, cx)))
                })
            }))
            .children(installed.then(|| {
                button(
                    "uninstall",
                    Style::DangerGhost,
                    Some("trash"),
                    "Uninstall",
                    can_uninstall,
                )
                .ml_auto()
                .when(entry.running, |b| b.tooltip(tip("Close the game to uninstall.")))
                .when(can_uninstall, |b| {
                    b.on_click(cx.listener(|shell, _, window, cx| shell.uninstall(window, cx)))
                })
            }))
    }

    fn release_notes(&self, details: &Details, cx: &mut Context<Self>) -> Div {
        let shown = if self.all_notes { details.notes.len() } else { 1 };
        let blocks = details.notes.iter().take(shown).map(note_block);
        let none = match (&details.entry.latest, &details.entry.check) {
            (None, Check::NotChecked | Check::Failed(_) | Check::NoSource) => {
                "Release notes show here once we've checked for updates."
            }
            _ => "No release yet.",
        };
        panel()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(h3("Release notes"))
                    .child(meta("from the release on our source page")),
            )
            .children(blocks)
            .when(details.notes.is_empty(), |d| d.child(body(none).text_size(px(15.))))
            .when(details.notes.len() > shown, |d| {
                d.child(
                    button("all-notes", Style::Link, None, "Show all release notes", true)
                        .self_start()
                        .ml(px(-8.))
                        .on_click(cx.listener(|shell, _, _, cx| {
                            shell.all_notes = true;
                            cx.notify();
                        })),
                )
            })
    }

    fn versions(&self, details: &Details, cx: &mut Context<Self>) -> Div {
        const TERM: f32 = 84.;
        let entry = &details.entry;
        let id = entry.id;
        let v = |version: &str| format!("v{version}");
        let installed = match words::installed(entry.state.as_ref()) {
            Some(there) => there.version.map_or("unknown".into(), v),
            None => details.recorded.as_deref().map_or("—".into(), v),
        };
        let note = |text: String, color| div().text_color(rgb(color)).child(t(text));
        let beside = |value: Div, note: Option<Div>| div().flex().flex_wrap().gap(px(6.)).child(value).children(note);
        let latest = mono(entry.latest.as_ref().map_or("—".into(), |l| v(&l.version))).text_color(rgb(DUSK_ON_TINT));
        let checked = entry.last_checked.filter(|_| entry.latest.is_some());
        let checked = checked.map(|at| note(format!("· last checked {}", words::when(at)), TEXT_SUBTLE));
        let unsupported = matches!(entry.state, Some(Card::Mod(ModState::NotSupported)));
        let game = match (&details.game_build, &entry.game_version) {
            (Some(build), _) => beside(mono(build.clone()), Some(note("· supported".into(), SAGE_ON_TINT))),
            (None, version) if unsupported => {
                let version = mono(version.clone().unwrap_or("unknown".into()));
                beside(version, Some(note("· not supported yet".into(), TEXT_MUTED)))
            }
            (None, Some(version)) => mono(version.clone()),
            (None, None) => note(if entry.install.is_some() { "—" } else { "not found" }.into(), TEXT),
        };
        let games: Vec<String> = entry
            .games
            .iter()
            .map(|g| match g.state {
                PartState::Supported => g.title.to_string(),
                PartState::NotSupported => format!("{} (version not supported yet)", g.title),
                PartState::NotThere => format!("{} (not installed)", g.title),
            })
            .collect();
        let others = entry
            .others
            .as_ref()
            .map(|o| words::sentence(&words::others(o, false)))
            .filter(|o| !o.is_empty());
        let on = !self.collecting && self.run.is_none();
        let logs = "Collect logs for a bug report";
        panel()
            .child(h3("Versions"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(row("Installed", TERM, mono(installed)))
                    .child(row("Latest", TERM, beside(latest, checked)))
                    .child(row("Your game", TERM, game))
                    .when(!games.is_empty(), |d| {
                        d.child(row("Games", TERM, t(words::list(&games))))
                    })
                    .children(others.map(|o| row("Other mods", TERM, t(o)))),
            )
            .child(div().h(px(1.)).bg(rgb(LINE)))
            .child(
                clickable("logs", Role::Button, logs)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(44.))
                    .rounded(px(10.))
                    .text_color(rgb(if on { TEXT_MUTED } else { TEXT_SUBTLE }))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .when(on, |d| {
                        d.hover(|s| s.text_color(rgb(TEXT))).on_click(
                            cx.listener(move |shell, _, window, cx| shell.collect_logs(id, "page", window, cx)),
                        )
                    })
                    .child(icon("archive", 20., TEXT_MUTED))
                    .child(div().flex_1().min_w_0().child(logs)),
            )
    }

    fn what_gets_installed(&self, details: &Details, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = details.entry.name;
        let changed = details.files.len() + 2 * details.loaders.iter().filter(|l| l.will_install).count();
        let open = self.installs_open;
        let summary = clickable("installs", Role::Button, "What gets installed")
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(12.))
            .min_h(px(60.))
            .py(px(8.))
            .px(px(20.))
            .rounded(px(22.))
            .hover(|s| s.bg(rgb(BG_SURFACE)))
            .on_click(cx.listener(|shell, _, _, cx| {
                shell.installs_open = !shell.installs_open;
                cx.notify();
            }))
            .child(icon("next", 20., TEXT_MUTED).with_spring(
                "chevron",
                glide(if open { 0.25 } else { 0. }),
                |i, turn| i.with_transformation(gpui::Transformation::rotate(gpui::percentage(turn.clamp(0., 1.)))),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .line_height(px(22.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("What gets installed"),
                    )
                    .child(
                        small(format!(
                            "{} in your game folder · built from public source",
                            words::count(changed, "file")
                        ))
                        .text_color(rgb(TEXT_SUBTLE)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(SAGE_ON_TINT))
                    .child(icon("verified", 16., SAGE_ON_TINT))
                    .child("Checked"),
            );
        div()
            .flex()
            .flex_col()
            .flex_none()
            .rounded(px(22.))
            .bg(rgb(BG_RAISED))
            .child(summary)
            .when(open, |d| d.child(self.installed_files(details, name, cx)))
    }

    fn installed_files(&self, details: &Details, name: &str, cx: &mut Context<Self>) -> Div {
        let mut rows: Vec<[String; 3]> = Vec::new();
        for file in &details.files {
            rows.push([file.path.clone(), format!("Added: {name}"), short(&file.sha256)]);
        }
        for loader in &details.loaders {
            let unchanged = "unchanged".to_string();
            if loader.will_install {
                let added = format!("Added: {}, the ASI loader by ME3Tweaks", loader.name);
                rows.push([loader.path.clone(), added, short(&loader.sha256)]);
                let file = loader.path.rsplit('/').next().unwrap_or(&loader.path);
                rows.push([
                    loader.original.clone(),
                    format!("Renamed: the game's own {file}, kept unchanged"),
                    unchanged,
                ]);
            } else {
                rows.push([
                    loader.path.clone(),
                    "Kept: the ASI loader that is already set up".into(),
                    unchanged,
                ]);
            }
        }
        let cells = |a: AnyElement, b: AnyElement, c: AnyElement| {
            div()
                .flex()
                .gap(px(12.))
                .py(px(10.))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(div().w(relative(0.42)).min_w_0().child(a))
                .child(div().flex_1().min_w_0().child(b))
                .child(div().flex_none().w(px(130.)).child(c))
        };
        let th = |text: &str| label(text, TEXT_SUBTLE).into_any_element();
        let rows = rows.into_iter().enumerate().map(|(i, [path, what, hash])| {
            let hash = mono(hash).text_size(px(12.)).text_color(rgb(TEXT_SUBTLE));
            div().id(("file", i)).child(cells(
                mono(path.replace('/', "\\")).text_size(px(12.)).into_any_element(),
                small(what).into_any_element(),
                hash.into_any_element(),
            ))
        });
        let mut sums: Vec<String> = details
            .files
            .iter()
            .map(|f| format!("{}  {}\n", f.sha256, f.path))
            .collect();
        sums.extend(details.loaders.iter().map(|l| format!("{}  {}\n", l.sha256, l.path)));
        let sums = sums.concat();
        let commit = details
            .commit
            .as_ref()
            .map(|c| mono(format!("commit {} ·", c.get(..7).unwrap_or(c))));
        let source = details
            .source
            .clone()
            .map(|url| self.link("View the source code", url, cx));
        let copy = if self.copied { "Copied" } else { "Copy full checksums" };
        const TERM: f32 = 120.;
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .pt(px(4.))
            .px(px(20.))
            .pb(px(20.))
            .child(small(format!(
                "Everything {name} puts in your game folder. It changes nothing outside it, apart from the save backup if you \
                 ask for one."
            )))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(cells(th("File"), th("What happens"), th("SHA-256")))
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(row("Built from source", TERM, div().flex().gap(px(6.)).children(commit).children(source)))
                    .child(row(
                        "Checked",
                        TERM,
                        t("Every file against its checksum, before anything in your game folder changes"),
                    ))
                    .child(row(
                        "ASI loader",
                        TERM,
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .child(t("LEBinkProxy by ME3Tweaks, used with thanks ·"))
                            .child(self.link("Project page", "https://github.com/ME3Tweaks/LEBinkProxy", cx)),
                    )),
            )
            .child(button("copy", Style::Ghost, Some("copy"), copy, true).self_start().on_click(cx.listener(
                move |shell, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(sums.clone()));
                    shell.copied = true;
                    cx.notify();
                },
            )))
    }

    pub fn action_runs(&mut self, cx: &mut Context<Self>) -> bool {
        if self.run.is_some() {
            self.show(one_at_a_time(), cx);
        }
        self.run.is_some()
    }
}

fn short(hash: &str) -> String {
    match (hash.get(..4), hash.get(4..8), hash.get(60..64)) {
        (Some(a), Some(b), Some(c)) => format!("{a} {b} … {c}"),
        _ => hash.into(),
    }
}

fn note_block(release: &Notes) -> impl IntoElement + use<> {
    let strong = |text: Div| text.text_color(rgb(TEXT)).font_weight(FontWeight::EXTRA_BOLD);
    let heading = format!("v{} · {}", release.version, words::date(&release.released));
    div()
        .id(gpui::SharedString::from(release.version.clone()))
        .flex()
        .flex_col()
        .gap(px(8.))
        .text_size(px(15.))
        .line_height(px(22.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(strong(div()).child(t(heading)))
                .when(release.channel == Channel::Test, |d| d.child(unstable())),
        )
        .children(words::notes(&release.notes).into_iter().enumerate().map(|(n, note)| {
            match note {
                Note::Heading(spans) => strong(rich(&spans, TEXT)),
                Note::Item(spans) => bullet(rich(&spans, TEXT_MUTED)),
                Note::Paragraph(spans) => rich(&spans, TEXT_MUTED),
            }
            .id(n)
        }))
}
