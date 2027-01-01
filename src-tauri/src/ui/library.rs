// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use gpui::{
    AnimationExt, Context, Div, FontWeight, HighlightStyle, InteractiveText, Role, StyledText, div, img, prelude::*,
    px, relative, rgb,
};

use super::act::{self, STEPS};
use super::theme::*;
use super::words::{self, Bit, Kind, Main, Span, Style, What};
use super::{Layout, Page, Shell};
use crate::install::Step;
use crate::library::LibraryEntry;
use crate::manifest::Channel;

#[track_caller]
pub fn rich(spans: &[Span], color: u32) -> Div {
    let mut text = String::new();
    let mut styles = Vec::new();
    for span in spans {
        let (part, style) = match span {
            Span::Text(part) => (part, None),
            Span::Code(part) => {
                let background = Some(rgb(BG_SURFACE).into());
                (
                    part,
                    Some(HighlightStyle {
                        color: Some(rgb(TEXT).into()),
                        background_color: background,
                        ..Default::default()
                    }),
                )
            }
            Span::Bold(part) => {
                let weight = Some(FontWeight::EXTRA_BOLD);
                (
                    part,
                    Some(HighlightStyle {
                        color: Some(rgb(TEXT).into()),
                        font_weight: weight,
                        ..Default::default()
                    }),
                )
            }
        };
        let from = text.len();
        text += part;
        styles.extend(style.map(|s| (from..text.len(), s)));
    }
    let id = text_id(&text);
    let text = StyledText::new(text).with_highlights(styles);
    div().text_color(rgb(color)).child(InteractiveText::new(id, text))
}

pub fn line(bits: Vec<Bit>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .children(bits.into_iter().map(|bit| match bit {
            Bit::Text(text) => div().child(t(text)),
            Bit::Mono(text) => mono(text).text_color(rgb(TEXT)),
            Bit::Warn(text) => div().text_color(rgb(HONEY_ON_TINT)).child(t(text)),
            Bit::Dot => div().text_color(rgb(LINE_STRONG)).child("·"),
            Bit::Verified(version) => verified(&version),
        }))
}

pub fn verified(version: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(SAGE_ON_TINT))
        .child(icon("verified", 16., SAGE_ON_TINT))
        .child(t("Installed ·"))
        .child(mono(format!("v{version}")))
        .child(t("· Verified"))
}

pub fn unstable() -> Div {
    tag(Kind::Info, "Unstable")
}

pub fn is_test(entry: &LibraryEntry) -> bool {
    entry.latest.as_ref().is_some_and(|l| l.channel == Channel::Test)
}

pub fn progress(step: Step) -> impl IntoElement {
    let (done, what) = act::step(step);
    let text = if done == STEPS {
        what.to_string()
    } else {
        format!("Step {} of {STEPS} · {what}", done + 1)
    };
    let percent = done * 100 / STEPS;
    div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(rgb(TEXT_MUTED))
                .child(t(text.clone()))
                .child(mono(format!("{percent} %"))),
        )
        .child(
            div()
                .id("progress")
                .role(Role::ProgressIndicator)
                .aria_label(text)
                .aria_numeric_value(percent as f64)
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(100.)
                .h(px(8.))
                .w_full()
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(BG_SURFACE))
                .child(div().h_full().rounded_full().bg(rgb(HONEY)).with_spring(
                    "done",
                    glide(percent as f32 / 100.),
                    |bar, done| bar.w(relative(done)),
                )),
        )
}

impl Shell {
    pub fn check_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = !self.checking && self.run.is_none();
        let label = "Check for updates";
        button("check", Style::Ghost, None, "", on)
            .aria_label(label)
            .child(if self.checking {
                spinner("refresh", 20., TEXT_SUBTLE)
            } else {
                icon("refresh", 20., TEXT).into_any_element()
            })
            .child(if self.checking && cx.reduce_motion() {
                "Checking…"
            } else {
                label
            })
            .when(on, |b| {
                b.on_click(cx.listener(|shell, _, window, cx| shell.check_now(window, cx)))
            })
    }

    pub fn main_button(&self, entry: &LibraryEntry, main: Main, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = main.on && self.run.is_none();
        let entry = entry.clone();
        button("action", main.style, main.icon, main.label, on).when(on, |b| {
            b.on_click(cx.listener(move |shell, _, window, cx| match main.what {
                What::Act(action) => shell.act(entry.clone(), action, window, cx),
                What::Games => shell.go(Page::Games, window, cx),
            }))
        })
    }

    pub fn library(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let checked = self.entries.iter().filter_map(|e| e.last_checked).min();
        let head = div()
            .flex()
            .items_end()
            .justify_between()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(4.))
                    .min_w_0()
                    .child(title("Library", 32., 40.))
                    .child(body(
                        "Get a mod ready here, then start your game the way you always do.",
                    ))
                    .children(checked.map(|at| meta(format!("Last checked for updates {}.", words::when(at))))),
            )
            .child(self.check_button(cx));
        let cards: Vec<_> = self
            .entries
            .iter()
            .map(|e| self.card(e, layout, cx).into_any_element())
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(layout.pick(16., 20., 24.))
            .child(head)
            .when(cards.is_empty(), |d| d.children(self.loading()))
            .child(div().flex().flex_col().gap(px(16.)).children(cards))
    }

    fn card(&self, entry: &LibraryEntry, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut view = words::shown(entry, self.checking);
        for bit in words::also(entry) {
            if !view.line.is_empty() {
                view.line.push(Bit::Dot);
            }
            view.line.push(bit);
        }
        let run = self.run.as_ref().filter(|r| r.id == entry.id);
        let status = match run {
            Some(run) => tag(Kind::Progress, run.doing),
            None => tag(view.tag.0, view.tag.1),
        };
        let page = Page::Mod(entry.id);
        let foot = match run.and_then(|r| r.step) {
            Some(step) => div().w_full().child(progress(step)),
            None => div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    line(view.line)
                        .flex_1()
                        .min_w(px(180.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(rgb(TEXT_MUTED)),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(px(12.))
                        .child(
                            button("details", Style::Ghost, None, "Details", self.run.is_none())
                                .when(self.run.is_none(), |b| {
                                    b.on_click(cx.listener(move |shell, _, window, cx| shell.go(page, window, cx)))
                                }),
                        )
                        .children(view.action.map(|main| self.main_button(entry, main, cx))),
                ),
        };
        let spark = |height: f32| img("sparkle.svg").absolute().h(px(height));
        let fellow = |name: &'static str, height| img(name).h(height);
        div()
            .id(entry.id)
            .flex()
            .min_h(px(188.))
            .rounded(px(22.))
            .bg(rgb(BG_RAISED))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .justify_end()
                    .gap(px(10.))
                    .w(layout.pick(132., 168., 168.))
                    .p(px(16.))
                    .rounded_l(px(22.))
                    .bg(rgb(BG_DEEP))
                    .child(spark(22.).top(px(18.)).right(px(22.)))
                    .child(spark(12.).top(px(52.)).left(px(22.)))
                    .child(spark(9.).top(px(30.)).left(px(72.)))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(2.))
                            .child(fellow("fellow-sage.svg", layout.pick(52., 52., 68.)))
                            .child(fellow("fellow-honey.svg", layout.pick(44., 44., 58.))),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(HONEY))
                            .child("CO-OP MOD"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(layout.pick(8., 8., 10.))
                    .py(layout.pick(16., 20., 26.))
                    .px(layout.pick(18., 24., 30.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.))
                            .child(label(entry.game, SAGE).flex_1())
                            .child(status)
                            .when(is_test(entry), |d| d.child(unstable())),
                    )
                    .child(
                        clickable("name", Role::Link, entry.name)
                            .self_start()
                            .font_family(DISPLAY)
                            .font_weight(FontWeight::BOLD)
                            .text_size(layout.pick(26., 26., 30.))
                            .line_height(layout.pick(32., 32., 36.))
                            .hover(|s| s.underline())
                            .when(self.run.is_none(), |d| {
                                d.on_click(cx.listener(move |shell, _, window, cx| shell.go(page, window, cx)))
                            })
                            .child(entry.name),
                    )
                    .child(
                        body(view.description.unwrap_or_else(|| entry.description.into()))
                            .text_size(px(15.))
                            .line_height(px(22.)),
                    )
                    .child(
                        div()
                            .mt_auto()
                            .pt(px(12.))
                            .border_t_1()
                            .border_color(rgb(LINE))
                            .child(foot),
                    ),
            )
    }
}
