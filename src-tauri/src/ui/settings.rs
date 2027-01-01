// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::BTreeMap;

use gpui::{Context, Div, SharedString, Window, div, prelude::*, px, rgb};

use super::input::Input;
use super::library::rich;
use super::theme::*;
use super::words::{self, Kind, Span, Style};
use super::{Banner, Layout, Shell};
use crate::app::{self, SettingsChange, SettingsView};

const HIDDEN: &str = "developer";

impl Shell {
    pub fn show_settings(&mut self, cx: &mut Context<Self>) {
        let settings = app::get_settings(&self.app, &self.token_state);
        if self.settings.is_none() || self.repos.is_empty() {
            self.repos = settings
                .mods
                .iter()
                .map(|m| {
                    let saved = settings.private_repos.get(m.id).cloned().unwrap_or_default();
                    let field = cx.new(|cx| {
                        let mut field = Input::new(m.name, "owner/repository", false, cx);
                        field.set(&saved, cx);
                        field
                    });
                    (m.id, field)
                })
                .collect();
        }
        self.token.update(cx, |field, _| {
            field.placeholder = if settings.has_token {
                "Saved · paste to replace"
            } else {
                "github_pat_…"
            }
            .into();
            field.off = settings.token_store.error.is_some();
        });
        self.settings = Some(settings);
        cx.notify();
    }

    pub fn read_token(&mut self, cx: &mut Context<Self>) {
        if self.reading_token {
            return;
        }
        self.reading_token = true;
        let changes = self.token_changes;
        let read = cx.background_spawn(async { app::token_state() });
        cx.spawn(async move |this, cx| {
            let state = read.await;
            let _ = this.update(cx, |shell, cx| {
                shell.reading_token = false;
                if shell.token_changes == changes {
                    shell.token_state = state;
                    shell.show_settings(cx);
                }
            });
        })
        .detach();
    }

    pub fn type_hidden(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.typed.push_str(key);
        if self.typed.ends_with(HIDDEN) {
            self.typed.clear();
            self.change(
                SettingsChange {
                    developer: Some(true),
                    ..Default::default()
                },
                window,
                cx,
            );
        } else if self.typed.len() > 64 {
            self.typed.clear();
        }
    }

    fn change(&mut self, change: SettingsChange, window: &mut Window, cx: &mut Context<Self>) {
        let cards = change.test_builds.is_some();
        if !self.save(change, cx) {
            return;
        }
        self.show_settings(cx);
        if cards {
            self.games_changed(window, cx);
        }
    }

    fn source_changed(&mut self) {
        self.stale = true;
        self.source_changes += 1;
    }

    fn save_token(&mut self, token: String, cx: &mut Context<Self>) {
        if self.saving_token {
            return;
        }
        self.saving_token = true;
        cx.notify();
        let removing = token.is_empty();
        let title = if removing {
            "Couldn't remove the token."
        } else {
            "Couldn't save the token."
        };
        let work = cx.background_spawn(async move { app::set_token(token).map(|()| app::token_state()) });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |shell, cx| {
                shell.saving_token = false;
                match done {
                    Ok(state) => {
                        shell.source_changed();
                        shell.token_changes += 1;
                        shell.token_state = state;
                        shell.token.update(cx, |field, cx| field.set("", cx));
                        if !removing {
                            shell.show(Banner::ok("The token is saved.", ""), cx);
                        }
                        shell.show_settings(cx);
                    }
                    Err(e) => shell.show(Banner::error(title, e), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn settings_page(&self, layout: Layout, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(16.))
            .child(title("Settings", 32., 40.));
        let Some(settings) = &self.settings else {
            return page.children(self.loading());
        };
        let locations = panel()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(h3("Game locations")).child(meta(
                        "Where we found your games. Rescan after you move or reinstall one.",
                    )))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(self.choose_button(cx))
                            .child(self.rescan_button(cx)),
                    ),
            )
            .child(self.game_rows(true, cx));
        let (at_start, tests) = (settings.check_at_start, settings.test_builds);
        let at_start_label = "Check automatically";
        let toggle_start =
            switch("at-start", at_start_label, at_start).on_click(cx.listener(move |shell, _, window, cx| {
                shell.change(
                    SettingsChange {
                        check_at_start: Some(!at_start),
                        ..Default::default()
                    },
                    window,
                    cx,
                );
            }));
        let toggle_tests = switch("tests", "Test builds", tests).on_click(cx.listener(move |shell, _, window, cx| {
            shell.change(
                SettingsChange {
                    test_builds: Some(!tests),
                    ..Default::default()
                },
                window,
                cx,
            );
        }));
        let line = || div().h(px(1.)).bg(rgb(LINE));
        let with_tag = |text: &'static str, note: &'static str| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(t(text))
                .child(tag(Kind::Info, note).text_size(px(12.)).py(px(3.)))
        };
        let updates = panel()
            .gap(px(2.))
            .child(h3("Updates"))
            .child(set_row(
                t(at_start_label),
                t("At start and every hour, for the mods and the launcher"),
                toggle_start,
            ))
            .child(line())
            .child(set_row(
                with_tag("Test builds", "Unstable"),
                t("For our testers. Things may break."),
                toggle_tests,
            ));
        let open = button("open-data", Style::Ghost, None, "Open", true).on_click(cx.listener(|shell, _, _, cx| {
            cx.open_with_system(&shell.app.dir.clone());
        }));
        let hint = if settings.welcome_done {
            "Show it again next start"
        } else {
            "Shows at the next start"
        };
        let reset = button("reset", Style::Ghost, None, "Reset", true).on_click(cx.listener(|shell, _, window, cx| {
            shell.change(
                SettingsChange {
                    welcome_done: Some(false),
                    ..Default::default()
                },
                window,
                cx,
            );
        }));
        let other = panel()
            .gap(px(2.))
            .child(h3("Other"))
            .child(set_row(t("Data folder"), path(settings.data_dir.clone()), open))
            .child(line())
            .child(set_row(t("Welcome screen"), t(hint), reset));
        page.child(locations)
            .child(two(layout, updates, other))
            .when(settings.developer, |d| d.child(self.private_builds(settings, cx)))
    }

    fn private_builds(&self, settings: &SettingsView, cx: &mut Context<Self>) -> Div {
        let hide = button("hide", Style::Link, None, "Hide", true).on_click(cx.listener(|shell, _, window, cx| {
            shell.change(
                SettingsChange {
                    developer: Some(false),
                    ..Default::default()
                },
                window,
                cx,
            );
        }));
        let store = &settings.token_store;
        let can_save = store.error.is_none() && !self.saving_token;
        let can_remove = !self.saving_token;
        let save = button("save-token", Style::Ghost, None, "Save", can_save).when(can_save, |b| {
            b.on_click(cx.listener(|shell, _, _, cx| {
                let token = shell.token.read(cx).text().trim().to_string();
                if !token.is_empty() {
                    shell.save_token(token, cx);
                }
            }))
        });
        let remove = settings.has_token.then(|| {
            button("remove-token", Style::DangerGhost, None, "Remove", can_remove).when(can_remove, |b| {
                b.on_click(cx.listener(|shell, _, _, cx| shell.save_token(String::new(), cx)))
            })
        });
        let field_row = |name: SharedString| {
            div().flex().flex_wrap().items_center().gap(px(12.)).py(px(6.)).child(
                div()
                    .flex_none()
                    .w(px(160.))
                    .text_size(px(15.))
                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                    .child(name),
            )
        };
        let repos = self.repos.iter().map(|(id, field)| {
            let name = settings.mods.iter().find(|m| m.id == *id).map_or(*id, |m| m.name);
            field_row(name.into()).child(field.clone())
        });
        let save_repos = button("save-repos", Style::Ghost, None, "Save repositories", true)
            .self_start()
            .on_click(cx.listener(|shell, _, _, cx| {
                let repos = shell
                    .repos
                    .iter()
                    .map(|(id, field)| (id.to_string(), field.read(cx).text().trim().to_string()));
                let repos: BTreeMap<String, String> = repos.collect();
                match app::set_settings(
                    &shell.app,
                    SettingsChange {
                        private_repos: Some(repos),
                        ..Default::default()
                    },
                ) {
                    Ok(()) => {
                        shell.source_changed();
                        let next = "The Library checks them next time you open it.";
                        shell.show(Banner::ok("The repositories are saved.", next), cx);
                        if let Some(shown) = &mut shell.settings {
                            shown.private_repos = shell.app.settings.get().private_repos;
                        }
                    }
                    Err(e) => shell.show(Banner::error("Couldn't save the repositories.", e), cx),
                }
            }));
        panel()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(h3("Private builds"))
                                    .child(tag(Kind::Info, "For testers").text_size(px(12.)).py(px(3.))),
                            )
                            .child(meta(
                                "Builds from a private GitHub repository, with a read-only token. They show up as test builds.",
                            )),
                    )
                    .child(hide),
            )
            .child(field_row("GitHub token".into()).child(self.token.clone()).child(save).children(remove))
            .child(self.about_token(settings, cx))
            .children(repos)
            .child(save_repos)
    }

    fn about_token(&self, settings: &SettingsView, cx: &mut Context<Self>) -> Div {
        let text = |t: &str| Span::Text(t.into());
        let bold = |t: &str| Span::Bold(t.into());
        let mut repos: Vec<&str> = Vec::new();
        let set = settings
            .private_repos
            .values()
            .map(String::as_str)
            .filter(|r| !r.is_empty());
        for repo in set.chain(settings.launcher_repo) {
            if !repos.iter().any(|r| r.eq_ignore_ascii_case(repo)) {
                repos.push(repo);
            }
        }
        let owner = repos
            .first()
            .and_then(|r| r.split('/').next())
            .unwrap_or("Mellow-Fellows");
        let form = format!(
            "https://github.com/settings/personal-access-tokens/new?name=Mellow%20Fellows%20Launcher&description=Reads%20test%\
             20builds%20for%20the%20Mellow%20Fellows%20Launcher&target_name={owner}&expires_in=90&contents=read"
        );
        let kept = match &settings.token_store.error {
            Some(error) => vec![text(&format!(
                "Your system has no password store the launcher can use ({error}), so a token can't be saved here."
            ))],
            None => vec![
                text(&format!("In {}, listed as “", settings.token_store.name)),
                bold(settings.token_store.entry),
                text("”. Not in a file, and once saved the launcher never shows it again, not even here."),
            ],
        };
        let which = if repos.is_empty() {
            text("the repositories below")
        } else {
            bold(&words::list(&repos))
        };
        let paragraph = |spans: Vec<Span>| rich(&spans, TEXT_MUTED).text_size(px(15.)).line_height(px(22.));
        div()
            .flex()
            .gap(px(14.))
            .py(px(16.))
            .px(px(18.))
            .rounded(px(16.))
            .bg(rgb(BG_DEEP))
            .border_1()
            .border_color(rgb(LINE))
            .child(badge(Kind::Info, "shield").size(px(28.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(div().font_weight(gpui::FontWeight::EXTRA_BOLD).child(t("Where your token is kept")))
                    .child(paragraph(kept))
                    .child(paragraph(vec![text(
                        "It's sent only to GitHub (api.github.com), to read the releases of the repositories below, and \
                         nowhere else.",
                    )]))
                    .child(div().flex().text_size(px(15.)).child(self.link("Create one on GitHub", form, cx)))
                    .child(paragraph(vec![
                        text("The form opens filled in (owner "),
                        bold(owner),
                        text(
                            ", read-only access to contents, 90 days). There, under “Repository access”, choose “Only select \
                             repositories” and pick ",
                        ),
                        which,
                        text(". Leave the other permissions as they are, then “Generate token” and paste it above (it starts with "),
                        Span::Code("github_pat_".into()),
                        text(")."),
                    ]))
                    .child(paragraph(vec![text(&format!(
                        "If {owner} approves tokens first, it works once an admin has. Remove deletes it here; you can also \
                         delete it on GitHub."
                    ))])),
            )
    }
}

pub fn two(layout: Layout, a: Div, b: Div) -> Div {
    let grid = div().flex().items_start().gap(px(16.));
    if layout == Layout::Compact {
        grid.flex_col().child(a.w_full()).child(b.w_full())
    } else {
        grid.child(a.flex_1().flex_basis(px(0.)))
            .child(b.flex_1().flex_basis(px(0.)))
    }
}
