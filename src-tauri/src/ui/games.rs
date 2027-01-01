// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use gpui::{Context, Div, FontWeight, PathPromptOptions, div, prelude::*, px, rgb};

use super::theme::*;
use super::words::{self, Kind, Style};
use super::{Banner, Page, Shell};
use crate::app::{self, SettingsChange};
use crate::games::Store;
use crate::library::{self, GameInstall};

impl Shell {
    pub fn finding_games(&self, cx: &mut Context<Self>) -> Div {
        let setup = self.page == Page::Setup;
        let page = div().flex().flex_col().flex_1().gap(px(18.));
        let installs = self.games.as_ref().map(|g| g.installs.as_slice()).unwrap_or_default();
        let looked = match &self.games {
            None => "Looking for your games…".into(),
            Some(games) => {
                let found = if installs.is_empty() {
                    " and found nothing yet."
                } else {
                    ". Here's what we found."
                };
                format!("We looked in {}{found}", words::list(games.looked_in))
            }
        };
        let head = div()
            .flex()
            .flex_none()
            .items_end()
            .justify_between()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .when(setup, |d| d.child(label("Step 2 of 2", HONEY)))
                    .child(title("Finding your games", 32., 40.))
                    .child(body(looked)),
            )
            .child(self.rescan_button(cx));
        let unsupported = installs.iter().any(|i| i.supported == Some(false));
        let why = div()
            .flex()
            .flex_none()
            .gap(px(14.))
            .py(px(16.))
            .px(px(18.))
            .rounded(px(16.))
            .bg(rgb(BG_DEEP))
            .border_1()
            .border_color(rgb(LINE))
            .child(badge(Kind::Info, "info").size(px(28.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(div().font_weight(FontWeight::EXTRA_BOLD).child(t("Why “isn't supported yet”?")))
                    .child(small(
                        "Our mods work with exact game versions. When a game gets a patch, we update the mod to match, and the \
                         update shows up in your Library. Until then, the mod waits.",
                    )),
            );
        let elsewhere = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .py(px(14.))
            .px(px(16.))
            .rounded(px(16.))
            .shadow(ring(1.5, LINE))
            .child(tile(None).bg(rgb(BG_PAGE)).shadow(ring(2., LINE)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(t("Game somewhere else?")),
                    )
                    .child(small("Point us to the folder and we'll check it.")),
            )
            .child(self.choose_button(cx));
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .mt_auto()
            .child(self.back("Back", Page::Welcome, cx))
            .child(
                button("done", Style::Primary, None, "Go to my library", true)
                    .h(px(52.))
                    .px(px(24.))
                    .text_size(px(17.))
                    .child(icon("next", 20., NIGHT))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        let change = SettingsChange {
                            welcome_done: Some(true),
                            ..Default::default()
                        };
                        if let Err(e) = app::set_settings(&shell.app, change) {
                            shell.show(Banner::error("Couldn't save that.", e), cx);
                        }
                        shell.go(Page::Library, window, cx);
                    })),
            );
        page.when(!setup, |d| d.child(self.back("Library", Page::Library, cx)))
            .child(head)
            .child(self.game_rows(false, cx))
            .when(unsupported, |d| d.child(why))
            .child(elsewhere)
            .when(setup, |d| d.child(foot))
    }

    pub fn rescan_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = !self.rescanning;
        button("rescan", Style::Ghost, None, "", on)
            .aria_label("Rescan")
            .child(if on {
                icon("refresh", 20., TEXT).into_any_element()
            } else {
                spinner("refresh", 20., TEXT_SUBTLE)
            })
            .child(if !on && cx.reduce_motion() {
                "Looking…"
            } else {
                "Rescan"
            })
            .when(on, |b| {
                b.on_click(cx.listener(|shell, _, window, cx| {
                    shell.rescanning = true;
                    cx.notify();
                    cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(700))
                            .await;
                        let _ = this.update_in(cx, |shell, window, cx| shell.games_changed(window, cx));
                    })
                    .detach();
                }))
            })
    }

    pub fn choose_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        button("choose", Style::Ghost, None, "Choose folder…", true).on_click(cx.listener(|shell, _, window, cx| {
            if shell.choosing || shell.action_runs(cx) {
                return;
            }
            shell.choosing = true;
            shell.banners.retain(|b| b.key != "choose");
            let prompt = Some("Choose the game folder".into());
            let picked = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt,
            });
            cx.spawn_in(window, async move |this, cx| {
                let picked = picked.await;
                let _ = this.update_in(cx, |shell, window, cx| {
                    shell.choosing = false;
                    let path = match picked {
                        Ok(Ok(Some(paths))) => paths.into_iter().next(),
                        Ok(Err(e)) => {
                            shell.show(
                                Banner::error("Your system's folder picker didn't open.", e.to_string()),
                                cx,
                            );
                            None
                        }
                        _ => None,
                    };
                    let Some(path) = path else {
                        return;
                    };
                    match library::add_folder(&shell.app, path) {
                        Ok(()) => {
                            shell.rescanning = true;
                            shell.games_changed(window, cx);
                        }
                        Err(e) => {
                            let banner = Banner::error("That's not a game folder we know.", e);
                            shell.show(
                                Banner {
                                    key: "choose",
                                    ..banner
                                },
                                cx,
                            );
                        }
                    }
                });
            })
            .detach();
        }))
    }

    pub fn game_rows(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let installs = self.games.as_ref().map(|g| g.installs.as_slice()).unwrap_or_default();
        let several = installs.len() > 1;
        let rows: Vec<_> = installs
            .iter()
            .enumerate()
            .map(|(i, g)| self.game_row(i, g, several, compact, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(if compact { 8. } else { 10. }))
            .children(rows)
    }

    fn game_row(
        &self,
        index: usize,
        install: &GameInstall,
        several: bool,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut about = words::store(install.store, install.prefix.as_ref());
        if let Some(version) = &install.version {
            about += &format!(" · game version {version}");
        }
        if several && install.picked {
            about += " · the mods go here";
        }
        let status = match (install.supported, install.unchecked) {
            (Some(true), _) => tag(Kind::Ok, "Supported"),
            (Some(false), _) => tag(Kind::Danger, "This game version isn't supported yet"),
            (None, Some("failed")) => tag(Kind::Neutral, "Couldn't check for updates"),
            (None, Some("noRelease")) => tag(Kind::Neutral, "No mod release yet"),
            (None, _) if self.checking => tag(Kind::Neutral, "Checking for updates…"),
            (None, _) => tag(Kind::Neutral, "Not checked for updates yet"),
        };
        let can_pick = several && !install.picked && (install.supported != Some(false) || install.recorded);
        let (pick, remove) = (install.path.clone(), install.path.clone());
        let buttons = div()
            .flex()
            .gap(px(12.))
            .children(can_pick.then(|| {
                button("pick", Style::Link, None, "Install mods here", true).on_click(cx.listener(
                    move |shell, _, window, cx| {
                        if shell.action_runs(cx) {
                            return;
                        }
                        for row in shell.games.iter_mut().flat_map(|g| &mut g.installs) {
                            row.picked = row.path == pick;
                        }
                        cx.notify();
                        let (app, path) = (shell.app.clone(), pick.clone());
                        let picked = cx.background_spawn(async move { library::pick_install_for_mods(&app, path) });
                        cx.spawn_in(window, async move |this, cx| {
                            let picked = picked.await;
                            let _ = this.update_in(cx, |shell, window, cx| {
                                if let Err(e) = picked {
                                    shell.show(Banner::error("Couldn't pick that install.", e), cx);
                                }
                                shell.games_changed(window, cx);
                            });
                        })
                        .detach();
                    },
                ))
            }))
            .children(install.chosen.then(|| {
                button("remove", Style::Link, None, "Remove", true).on_click(cx.listener(
                    move |shell, _, window, cx| {
                        if shell.action_runs(cx) {
                            return;
                        }
                        match library::remove_folder(&shell.app, remove.clone()) {
                            Ok(()) => {
                                if let Some(games) = &mut shell.games {
                                    games.installs.retain(|g| g.path != remove);
                                }
                                shell.games_changed(window, cx);
                            }
                            Err(e) => shell.show(Banner::error("Couldn't save that.", e), cx),
                        }
                    },
                ))
            }));
        div()
            .id(("game", index))
            .flex()
            .items_center()
            .gap(px(16.))
            .map(|d| {
                if compact {
                    d.py(px(10.)).px(px(12.)).bg(rgb(BG_DEEP))
                } else {
                    d.py(px(14.)).px(px(16.)).bg(rgb(BG_RAISED))
                }
            })
            .rounded(px(16.))
            .child(tile(Some(install.store)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(t(install.game_title))
                            .child(meta(about).font_weight(FontWeight::BOLD)),
                    )
                    .child(path(install.path.display().to_string())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_end()
                    .gap(px(4.))
                    .when(can_pick || install.chosen, |d| d.child(buttons))
                    .child(status),
            )
    }

    pub fn save(&mut self, change: SettingsChange, cx: &mut Context<Self>) -> bool {
        let saved = app::set_settings(&self.app, change);
        if let Err(e) = &saved {
            self.show(Banner::error("Couldn't save that.", e.clone()), cx);
        }
        saved.is_ok()
    }
}

fn tile(store: Option<Store>) -> Div {
    let tile = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(44.))
        .rounded(px(12.))
        .bg(rgb(BG_SURFACE))
        .text_color(rgb(TEXT_MUTED))
        .text_size(px(13.))
        .font_weight(FontWeight::BLACK);
    match store {
        Some(Store::Steam) => tile.child("ST"),
        Some(Store::EaApp) => tile.child("EA"),
        _ => tile.child(icon("folder", 20., TEXT_MUTED)),
    }
}
