// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Context, Div, FontWeight, Pixels, Role, SharedString, div, img, prelude::*, px, rgb, svg, uniform_list};

use super::settings::two;
use super::theme::*;
use super::words::{self, Style};
use super::{Layout, Page, Shell};
use crate::launcher::{BUILD, VERSION};
use crate::launcher_update;

const PATREON: &str = "https://www.patreon.com/cw/MellowFellows";
const DISCLAIMER: &str = "The Mellow Fellows make unofficial fan mods. We are not affiliated with or endorsed by the \
                          publishers or developers of these games. All game names, trademarks and content belong to their \
                          respective owners.";

impl Shell {
    fn socials(&self, labelled: bool, cx: &mut Context<Self>) -> Div {
        const BRANDS: [(&str, &str, &str); 3] = [
            (
                "brands/youtube.svg",
                "YouTube",
                "https://www.youtube.com/@MellowFellowsOfficial",
            ),
            (
                "brands/reddit.svg",
                "Reddit",
                "https://www.reddit.com/user/TheMellowFellows/",
            ),
            ("brands/github.svg", "GitHub", "https://github.com/mellow-fellows"),
        ];
        let social = |label: String, url: &'static str| {
            clickable(SharedString::from(url), Role::Link, label)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .h(px(44.))
                .min_w(px(44.))
                .rounded(px(12.))
                .bg(rgb(BG_SURFACE))
                .hover(|s| s.bg(rgb(LINE)))
                .on_click(cx.listener(move |shell, _, _, cx| shell.open(url, cx)))
        };
        let site = social("Website, mellow-fellows.eu".into(), "https://mellow-fellows.eu/")
            .child(icon("globe", 20., TEXT))
            .when(labelled, |d| {
                d.px(px(14.))
                    .text_size(px(15.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child("mellow-fellows.eu")
            });
        let brands = BRANDS.map(|(file, name, url)| {
            social(format!("{name}, the Mellow Fellows"), url)
                .child(svg().path(file).size(px(20.)).text_color(rgb(TEXT)))
        });
        let row = div().flex().flex_wrap().gap(px(8.));
        if labelled {
            row.child(site).children(brands)
        } else {
            row.children(brands).child(site)
        }
    }

    fn tip_us(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        button("patreon", Style::Secondary, None, "Tip us on Patreon", true)
            .self_start()
            .child(icon("external", 20., NIGHT))
            .on_click(cx.listener(|shell, _, _, cx| shell.open(PATREON, cx)))
    }

    pub fn about(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let built = if BUILD == "dev" {
            "development build".into()
        } else {
            format!("build {}", &BUILD[..7])
        };
        let built = if launcher_update::internal_repo().is_some() {
            format!("internal build · {built}")
        } else {
            built
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(22.))
            .child(img("logo.svg").w(px(112.)).flex_none())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(6.))
                    .child(title("Mellow Fellows Mod Launcher", 28., 34.))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(mono(format!("v{VERSION}")))
                            .child(mono(format!("· {built}")).text_color(rgb(TEXT_MUTED))),
                    )
                    .child(self.socials(true, cx)),
            );
        let heart = |text: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("heart", 20., TEXT))
                .child(h3(text))
        };
        let support = panel()
            .child(heart("Support us"))
            .child(small(
                "We make these mods in our spare time, and they're free. If you'd like to leave a tip, Patreon is the place. \
                 Never needed, always appreciated.",
            ))
            .child(self.tip_us(cx));
        const TERM: f32 = 110.;
        let notices = clickable("notices", Role::Link, "Third-party notices")
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(HONEY))
            .underline()
            .hover(|s| s.text_color(rgb(HONEY_ON_TINT)))
            .on_click(cx.listener(|shell, _, window, cx| shell.go(Page::Notices, window, cx)))
            .child("Third-party notices");
        let source = "https://github.com/Mellow-Fellows/launcher";
        let license = "https://github.com/Mellow-Fellows/launcher/blob/main/LICENSE.md";
        let wrap = |link: gpui::AnyElement| div().flex().child(link);
        let source = wrap(self.link("On GitHub", source, cx).into_any_element());
        let license = wrap(self.link("Noncommercial License 1.0", license, cx).into_any_element());
        let credits = panel().child(h3("Source and credits")).child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(row("Source code", TERM, source))
                .child(row("License", TERM, license))
                .child(row("Others' software", TERM, wrap(notices.into_any_element())))
                .child(row("Built with", TERM, t("GPUI")))
                .child(row("ASI loader", TERM, t("LEBinkProxy by ME3Tweaks")))
                .child(row("Fonts", TERM, t("Fraunces, Nunito, JetBrains Mono · SIL OFL 1.1")))
                .child(row("Icons", TERM, t("Simple Icons · CC0"))),
        );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(16.))
            .child(head)
            .child(two(layout, support, credits))
            .child(meta(DISCLAIMER).mt_auto().text_size(px(12.)).line_height(px(18.)))
    }

    pub fn notices(&self, width: Pixels, cx: &mut Context<Self>) -> Div {
        thread_local! {
            static LINES: RefCell<(usize, Rc<Vec<String>>)> = RefCell::default();
        }
        let columns = ((f32::from(width) - 2. * 16. - BAR) / 7.2).max(20.) as usize;
        let lines = LINES.with_borrow_mut(|(at, lines)| {
            if *at != columns {
                (*at, *lines) = (
                    columns,
                    Rc::new(words::wrap(crate::app::third_party_notices(), columns)),
                );
            }
            lines.clone()
        });
        let list = uniform_list("notices", lines.len(), move |range, _, _| {
            let line = |line: &String| div().h(px(18.)).whitespace_nowrap().child(line.clone());
            lines[range].iter().map(line).collect::<Vec<_>>()
        });
        let scroll = self.notices_scroll.0.borrow().base_handle.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(14.))
            .child(self.back("About", Page::About, cx))
            .child(title("Third-party notices", 28., 34.))
            .child(small(
                "The launcher is built with software by others, under their own licenses. Their notices, as this build carries \
                 them (also in THIRD-PARTY-NOTICES.txt, in the launcher's install folder or AppImage):",
            ))
            .child(
                div()
                    .flex_1()
                    .min_h(px(280.))
                    .p(px(16.))
                    .rounded(px(22.))
                    .bg(rgb(BG_RAISED))
                    .font_family(MONO)
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .relative()
                    .child(list.track_scroll(&self.notices_scroll).size_full())
                    .child(self.bar("notices-bar", &scroll, cx)),
            )
    }

    pub fn welcome(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let start = button("start", Style::Primary, None, "Get started", true)
            .h(px(52.))
            .px(px(24.))
            .text_size(px(17.))
            .child(icon("next", 20., NIGHT))
            .on_click(cx.listener(|shell, _, window, cx| shell.go(Page::Setup, window, cx)));
        div()
            .flex()
            .flex_1()
            .items_center()
            .gap(layout.pick(32., 48., 64.))
            .child(img("logo.svg").w(layout.pick(170., 240., 240.)).flex_none())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(20.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(label("Welcome", HONEY))
                            .child(title("Co-op mods, ready in a click.", 36., 42.).font_weight(FontWeight::EXTRA_BOLD))
                            .child(
                                body(
                                    "This launcher installs, updates and repairs the Mellow Fellows' mods. Then you start your \
                                     game the way you always do.",
                                )
                                .text_size(px(17.))
                                .line_height(px(26.)),
                            ),
                    )
                    .child(
                        panel()
                            .py(px(22.))
                            .px(px(24.))
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(icon("heart", 20., TEXT))
                                    .child(h3("Free, and made for fun")),
                            )
                            .child(body(
                                "We build these mods in our spare time, because we love these games and enjoy making things \
                                 for them. They're free. If you'd like to leave a tip, you can do that on Patreon. It's never \
                                 needed, and always appreciated.",
                            ))
                            .child(
                                div().flex().flex_wrap().gap(px(12.)).child(self.tip_us(cx)).child(self.socials(false, cx)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(24.))
                            .child(meta(DISCLAIMER).flex_1().min_w_0().text_size(px(12.)).line_height(px(18.)))
                            .child(start),
                    ),
            )
    }
}
