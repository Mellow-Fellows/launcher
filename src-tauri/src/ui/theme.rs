// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, BoxShadow, Div, ElementId, FontWeight, Hsla, Pixels, Role,
    ScrollHandle, SharedString, SpringAnimation, SpringConfig, Stateful, Styled, Svg, Text, Transformation, Window,
    canvas, div, fill, percentage, point, prelude::*, px, rgb, rgba, size, svg,
};

use super::words::{Kind, Style};

pub const BG_DEEP: u32 = 0x0A101D;
pub const BG_PAGE: u32 = 0x0E1526;
pub const BG_RAISED: u32 = 0x161F33;
pub const BG_SURFACE: u32 = 0x1D273E;
pub const LINE: u32 = 0x2A3550;
pub const LINE_STRONG: u32 = 0x5E6A88;
pub const TEXT: u32 = 0xFBEBCD;
pub const TEXT_MUTED: u32 = 0xB7B0A0;
pub const TEXT_SUBTLE: u32 = 0x948F7E;
pub const NIGHT: u32 = 0x0E1526;
pub const SAGE: u32 = 0x98A17E;
const SAGE_LIP: u32 = 0x7E8767;
const SAGE_TINT: u32 = 0x2C3428;
pub const SAGE_ON_TINT: u32 = 0xB9C29E;
pub const HONEY: u32 = 0xE3B25A;
const HONEY_LIP: u32 = 0xC9963F;
const HONEY_TINT: u32 = 0x3A3020;
pub const HONEY_ON_TINT: u32 = 0xEBC77F;
pub const EMBER: u32 = 0xE07A5F;
const EMBER_LIP: u32 = 0xB9604A;
const EMBER_TINT: u32 = 0x3A2420;
const EMBER_ON_TINT: u32 = 0xF0A893;
pub const DUSK: u32 = 0xA596C4;
pub const DUSK_TINT: u32 = 0x2A2740;
pub const DUSK_ON_TINT: u32 = 0xC4B8E0;

pub const DISPLAY: &str = "Fraunces";
pub const SANS: &str = "Nunito";
pub const MONO: &str = "JetBrains Mono";

thread_local! {
    static BEHIND: Cell<bool> = const { Cell::new(false) };
    static SCROLLS: RefCell<Option<ScrollHandle>> = const { RefCell::new(None) };
    static FOLLOW: Cell<bool> = const { Cell::new(false) };
}

pub fn behind<T>(behind: bool, draw: impl FnOnce() -> T) -> T {
    let before = BEHIND.replace(behind);
    let drawn = draw();
    BEHIND.set(before);
    drawn
}

pub fn scrolls<T>(handle: &ScrollHandle, draw: impl FnOnce() -> T) -> T {
    SCROLLS.set(Some(handle.clone()));
    let drawn = draw();
    SCROLLS.set(None);
    drawn
}

pub fn follow_focus() {
    FOLLOW.set(true);
}

const FOCUSED: u32 = 0x0E152600;

pub fn follow() -> Option<impl IntoElement> {
    let scroll = SCROLLS.with_borrow(Clone::clone)?;
    let look = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        let focused = window.text_style().background_color == Some(rgba(FOCUSED).into());
        if !focused || !FOLLOW.replace(false) {
            return;
        }
        let (view, room) = (scroll.bounds(), px(24.));
        let up = (view.top() + room - bounds.top()).max(px(0.));
        let down = (bounds.bottom() + room - view.bottom()).max(px(0.));
        if up > px(0.) || down > px(0.) {
            let y = (scroll.offset().y + up - down).clamp(-scroll.max_offset().y, px(0.));
            scroll.set_offset(point(px(0.), y));
            window.request_animation_frame();
        }
    };
    Some(canvas(look, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
}

pub fn focused_text<S: Styled>(style: S) -> S {
    style.text_bg(rgba(FOCUSED))
}

pub const BAR: f32 = 12.;

pub fn thumb(scroll: &ScrollHandle) -> Option<(Pixels, Pixels)> {
    let (view, more) = (scroll.bounds().size.height, scroll.max_offset().y);
    if more <= px(0.) || view <= px(0.) {
        return None;
    }
    let height = (view * (view / (view + more))).max(px(32.));
    Some(((view - height) * (-scroll.offset().y / more), height))
}

pub fn scrollbar(id: &'static str, scroll: &ScrollHandle) -> Stateful<Div> {
    let scroll = scroll.clone();
    let look = move |_: Bounds<Pixels>, _: &mut Window, _: &mut App| thumb(&scroll);
    let paint = |bounds: Bounds<Pixels>, thumb: Option<(Pixels, Pixels)>, window: &mut Window, _: &mut App| {
        if let Some((top, height)) = thumb {
            let at = point(bounds.left() + px(4.), bounds.top() + top + px(2.));
            let bar = fill(Bounds::new(at, size(px(6.), height - px(4.))), rgb(LINE_STRONG));
            window.paint_quad(bar.corner_radii(px(3.)));
        }
    };
    div()
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(BAR))
        .child(canvas(look, paint).size_full())
}

#[track_caller]
pub fn t(text: impl Into<SharedString>) -> Text {
    let text = text.into();
    Text::new(text_id(&text), text)
}

#[track_caller]
pub fn text_id(text: &str) -> ElementId {
    let mut hash = DefaultHasher::new();
    let place = std::panic::Location::caller();
    (text, place.line(), place.column()).hash(&mut hash);
    ElementId::Integer(hash.finish())
}

pub fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

pub fn spinner(name: &str, size: f32, color: u32) -> AnyElement {
    icon(name, size, color)
        .with_animation(
            "spin",
            Animation::new(Duration::from_millis(900)).repeat(),
            |icon, turn| icon.with_transformation(Transformation::rotate(percentage(turn))),
        )
        .into_any_element()
}

pub fn ring(width: f32, color: u32) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(0.), Hsla::from(rgb(color)))
            .spread_radius(px(width))
            .inset(),
    ]
}

fn lip(color: u32) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(-4.), Hsla::from(rgb(color))).inset()]
}

fn pressed(style: gpui::StyleRefinement, shade: u32) -> gpui::StyleRefinement {
    style.bg(rgb(shade)).shadow(Vec::new()).pt(px(2.)).pb(px(0.))
}

pub fn glide<T: gpui::SpringTarget>(to: T) -> SpringAnimation<T> {
    SpringAnimation::new(SpringConfig::new(900., 60., 1.)).to(to)
}

pub fn clickable(id: impl Into<ElementId>, role: Role, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(role)
        .aria_label(label.into())
        .focusable()
        .tab_stop(!BEHIND.get())
        .cursor_pointer()
        .focus_visible(|s| focused_text(s.border_2().border_color(rgb(TEXT))))
        .children(follow())
}

pub fn button(
    id: impl Into<ElementId>,
    style: Style,
    icon_name: Option<&str>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let label = label.into();
    let color = match style {
        _ if !on => TEXT_SUBTLE,
        Style::Primary | Style::Secondary | Style::Danger => NIGHT,
        Style::Ghost => TEXT,
        Style::DangerGhost => EMBER_ON_TINT,
        Style::Link => HONEY,
    };
    let lipped = matches!(style, Style::Primary | Style::Secondary | Style::Danger);
    clickable(id, Role::Button, label.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .h(px(44.))
        .px(px(if style == Style::Link { 8. } else { 16. }))
        .rounded(px(12.))
        .text_size(px(15.))
        .line_height(px(20.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(rgb(color))
        .whitespace_nowrap()
        .when(on && lipped, |b| b.pb(px(3.)))
        .map(|b| match style {
            _ if !on => b.bg(rgb(BG_SURFACE)).cursor_not_allowed().tab_stop(false),
            Style::Primary => b
                .bg(rgb(HONEY))
                .shadow(lip(HONEY_LIP))
                .hover(|s| s.bg(rgb(0xE8BC6A)))
                .active(|s| pressed(s, 0xD7A149)),
            Style::Secondary => b
                .bg(rgb(SAGE))
                .shadow(lip(SAGE_LIP))
                .hover(|s| s.bg(rgb(0xA2AB88)))
                .active(|s| pressed(s, 0x8B9573)),
            Style::Danger => b
                .bg(rgb(EMBER))
                .shadow(lip(EMBER_LIP))
                .hover(|s| s.bg(rgb(0xE68A71)))
                .active(|s| pressed(s, EMBER_LIP)),
            Style::Ghost => b.shadow(ring(2., LINE_STRONG)).hover(|s| s.bg(rgb(BG_SURFACE))),
            Style::DangerGhost => b.shadow(ring(2., 0x8A4A3B)).hover(|s| s.bg(rgb(EMBER_TINT))),
            Style::Link => b.underline().hover(|s| s.text_color(rgb(HONEY_ON_TINT))),
        })
        .children(icon_name.map(|name| icon(name, 20., color)))
        .when(!label.is_empty(), |b| b.child(label))
}

pub fn tag(kind: Kind, text: impl Into<SharedString>) -> Div {
    let dot = div().flex_none().size(px(8.));
    let (bg, color, dot) = match kind {
        Kind::Ok => (SAGE_TINT, SAGE_ON_TINT, dot.rounded_full().bg(rgb(SAGE))),
        Kind::Info => (
            DUSK_TINT,
            DUSK_ON_TINT,
            dot.size(px(10.)).rounded_full().shadow(ring(2., DUSK)),
        ),
        Kind::Warn => (HONEY_TINT, HONEY_ON_TINT, dot.rounded(px(2.)).bg(rgb(HONEY))),
        Kind::Danger => (EMBER_TINT, EMBER_ON_TINT, dot.rounded(px(2.)).bg(rgb(EMBER))),
        Kind::Neutral => (BG_SURFACE, TEXT_MUTED, dot.rounded_full().shadow(ring(2., LINE_STRONG))),
        Kind::Progress => (BG_SURFACE, TEXT, dot.rounded_full().bg(rgb(HONEY))),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .py(px(5.))
        .px(px(12.))
        .rounded_full()
        .bg(rgb(bg))
        .text_color(rgb(color))
        .text_size(px(13.))
        .line_height(px(16.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .whitespace_nowrap()
        .child(dot)
        .child(t(text))
}

pub fn badge(kind: Kind, icon_name: &str) -> Div {
    let (bg, radius) = match kind {
        Kind::Danger => (EMBER, 7.),
        Kind::Warn => (HONEY, 8.),
        Kind::Ok => (SAGE, 16.),
        _ => (DUSK, 16.),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded(px(radius))
        .bg(rgb(bg))
        .child(icon(icon_name, 16., NIGHT))
}

fn heading(text: SharedString, level: usize) -> Stateful<Div> {
    div()
        .id(text.clone())
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(text.clone())
        .child(text)
}

pub fn title(text: impl Into<SharedString>, size: f32, line: f32) -> Stateful<Div> {
    heading(text.into(), 1)
        .font_family(DISPLAY)
        .font_weight(FontWeight::BOLD)
        .text_size(px(size))
        .line_height(px(line))
}

pub fn h3(text: impl Into<SharedString>) -> Stateful<Div> {
    heading(text.into(), 2)
        .text_size(px(17.))
        .line_height(px(24.))
        .font_weight(FontWeight::EXTRA_BOLD)
}

pub fn label(text: &str, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(rgb(color))
        .child(t(text.to_uppercase()))
}

pub fn body(text: impl Into<SharedString>) -> Div {
    div().text_color(rgb(TEXT_MUTED)).child(t(text))
}

pub fn small(text: impl Into<SharedString>) -> Div {
    body(text).text_size(px(14.)).line_height(px(21.))
}

pub fn meta(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(rgb(TEXT_SUBTLE))
        .child(t(text))
}

pub fn mono(text: impl Into<SharedString>) -> Div {
    div().font_family(MONO).text_size(px(13.)).child(t(text))
}

pub fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(10.))
        .py(px(18.))
        .px(px(20.))
        .rounded(px(22.))
        .bg(rgb(BG_RAISED))
}

pub fn row(term: &str, width: f32, value: impl IntoElement) -> Div {
    div()
        .flex()
        .gap(px(20.))
        .text_size(px(14.))
        .line_height(px(20.))
        .child(
            div()
                .flex_none()
                .w(px(width))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_SUBTLE))
                .child(t(term.to_string())),
        )
        .child(div().flex_1().min_w_0().child(value))
}

pub fn switch(id: &'static str, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    clickable(id, Role::Switch, label)
        .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
        .flex()
        .flex_none()
        .items_center()
        .w(px(52.))
        .h(px(32.))
        .px(px(6.))
        .rounded_full()
        .map(|s| {
            if on {
                s.bg(rgb(SAGE))
            } else {
                s.bg(rgb(BG_SURFACE)).shadow(ring(2., LINE_STRONG))
            }
        })
        .child(
            div()
                .size(px(20.))
                .rounded_full()
                .bg(rgb(if on { NIGHT } else { TEXT_MUTED }))
                .with_spring("thumb", glide(px(if on { 20. } else { 0. })), |thumb, at| thumb.ml(at)),
        )
}

pub fn set_row(label: impl IntoElement, hint: impl IntoElement, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .min_h(px(56.))
        .py(px(6.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .line_height(px(22.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(rgb(TEXT_SUBTLE))
                        .child(hint),
                ),
        )
        .child(control)
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .bg(rgb(BG_SURFACE))
            .border_1()
            .border_color(rgb(LINE_STRONG))
            .font_family(SANS)
            .text_size(px(13.))
            .text_color(rgb(TEXT))
            .child(self.0.clone())
    }
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

pub fn path(text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(text.clone())
        .font_family(MONO)
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(TEXT_SUBTLE))
        .truncate()
        .tooltip(tip(text.clone()))
        .child(t(text))
}
