// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use futures::channel::oneshot;
use gpui::{
    AnyElement, AsyncWindowContext, Context, FontWeight, Role, SharedString, WeakEntity, div, prelude::*, px, rgb, rgba,
};

use super::Shell;
use super::theme::*;
use super::words::{self, Kind, Style};
use crate::actions::Action;
use crate::library::{Details, LibraryEntry, Restores};
use crate::state::ForeignLoader;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Cancel,
    Confirm(bool),
    Skip,
}

pub enum Part {
    Text(SharedString),
    Path(SharedString),
    List(Vec<SharedString>),
    Switch(SharedString, SharedString),
}

pub struct Dialog {
    pub icon: (Kind, &'static str),
    pub title: SharedString,
    pub parts: Vec<Part>,
    pub cancel: (Style, &'static str),
    pub skip: Option<&'static str>,
    pub confirm: Option<(Style, SharedString)>,
    pub switched: bool,
}

impl Dialog {
    fn new(
        icon: (Kind, &'static str),
        title: impl Into<SharedString>,
        parts: Vec<Part>,
        confirm: &'static str,
    ) -> Dialog {
        Dialog {
            icon,
            title: title.into(),
            parts,
            cancel: (Style::Ghost, "Cancel"),
            skip: None,
            confirm: Some((Style::Primary, confirm.into())),
            switched: false,
        }
    }
}

fn text(text: impl Into<SharedString>) -> Part {
    Part::Text(text.into())
}

pub fn permission(path: &str) -> Dialog {
    let parts = vec![
        text("Your game is in a protected folder, which is normal for the EA app:"),
        Part::Path(path.to_string().into()),
        text(
            "Windows will ask whether its folder permission tool (icacls) may make changes. Choose Yes: your Windows user \
             can then write to this one folder, so we can install the mod there now and update it later without asking \
             again.",
        ),
    ];
    Dialog::new(
        (Kind::Info, "shield"),
        "Windows will ask for permission",
        parts,
        "Continue",
    )
}

pub fn backup(name: &str) -> Dialog {
    let parts = vec![text(format!(
        "{name} plays on the host's saves in co-op. A backup keeps yours safe. It goes to your Downloads folder."
    ))];
    Dialog {
        skip: Some("Install without"),
        ..Dialog::new(
            (Kind::Info, "save"),
            "Back up your saves first?",
            parts,
            "Back up, then install",
        )
    }
}

pub fn offline() -> Dialog {
    let parts = vec![text(super::OFFLINE)];
    Dialog {
        cancel: (Style::Primary, "OK"),
        confirm: Some((Style::Ghost, "Try again".into())),
        ..Dialog::new((Kind::Info, "offline"), "You're offline", parts, "")
    }
}

pub fn others(entry: &LibraryEntry, action: Action) -> Option<Dialog> {
    let others = words::others_for(entry, action)?;
    let manager = others.loader == Some(ForeignLoader::ModManager);
    let fix = words::store_fix(entry);
    let found = words::others(others, true);
    let found = if found.is_empty() {
        "an ASI loader without the game's own file it needs"
    } else {
        &found
    };
    let mut parts = vec![text(format!("We found {found}."))];
    let icon = (Kind::Info, "info");
    let title = "Your game has other mods";
    if others.blocked {
        let first = if manager {
            "set it up again in ME3Tweaks Mod Manager, or restore your game from its backup"
        } else {
            fix
        };
        parts.push(text(format!(
            "We can't install {} like this: the ASI loader there isn't set up in a way we can keep. To install it, first \
             {first}.",
            entry.name
        )));
        return Some(Dialog {
            cancel: (Style::Primary, "OK"),
            confirm: None,
            ..Dialog::new(icon, title, parts, "")
        });
    }
    let mut advice = Vec::new();
    if manager || !others.dlc.is_empty() {
        advice.push("remove the mods in ME3Tweaks Mod Manager, or restore your game from its backup");
    }
    if !others.asi.is_empty() && !manager {
        advice.push("take the other .asi files out of the game's ASI folder");
    }
    if others.loader == Some(ForeignLoader::Other) {
        advice.push(fix);
    }
    parts.extend([
        text(format!(
            "{} might work with them, but we haven't tested that yet. Mods with their own menus and other ASI mods will \
             most likely cause trouble.",
            entry.name
        )),
        text("Everyone you play with needs the exact same mods, down to their version. We don't check that for you."),
        text(format!("If something doesn't work, try it without them: {}.", advice.join("; "))),
    ]);
    let confirm = format!("{} anyway", super::act::label(action));
    Some(Dialog {
        confirm: Some((Style::Primary, confirm.into())),
        ..Dialog::new(icon, title, parts, "")
    })
}

pub fn uninstall(details: &Details) -> Dialog {
    let name = details.entry.name;
    let loader = match details.restores_loader {
        Restores::All => "The loader we added is removed, and the game file we renamed gets its name back.",
        Restores::Some => {
            "The loader we added is removed, and the game file we renamed gets its name back, except where other mods still \
             use it or a game file check already did that."
        }
        Restores::None if details.loader_gone => {
            "The loader we added is already gone: a game file check put the game's own file back."
        }
        Restores::None => "The ASI loader stays: another mod manager set it up, or other mods still use it.",
    };
    let list = vec![
        format!("{name} is removed from your game folder.").into(),
        loader.into(),
        "Your saves stay where they are. Nothing is deleted from them.".into(),
        format!("{name}'s own settings and logs stay on this PC, in case you come back.").into(),
    ];
    let parts = vec![text("We'll put your game back the way it was:"), Part::List(list)];
    Dialog {
        cancel: (Style::Ghost, "Keep it"),
        confirm: Some((Style::Danger, "Uninstall".into())),
        ..Dialog::new((Kind::Danger, "trash"), format!("Uninstall {name}?"), parts, "")
    }
}

pub fn collect_logs(dumps: usize) -> Dialog {
    let parts = vec![
        Part::Switch(
            format!("Include {}", words::count(dumps, "crash report")).into(),
            "The game crashed recently. This helps us find out why.".into(),
        ),
        text("Crash reports can contain personal data. We scrub them before they go into the zip."),
    ];
    Dialog::new(
        (Kind::Info, "archive"),
        "Collect logs for a bug report",
        parts,
        "Collect logs",
    )
}

pub fn clear_logs(count: usize) -> Dialog {
    let body = if count == 1 {
        "The zip has a copy of the game log. Clear it now, so your next bug report has only what happens from here on?"
            .into()
    } else {
        format!(
            "The zip has a copy of the {count} game logs. Clear them now, so your next bug report has only what happens from \
             here on?"
        )
    };
    let parts = vec![text(body), text("Your saves and the mod's settings stay.")];
    Dialog {
        cancel: (Style::Ghost, "Keep them"),
        ..Dialog::new((Kind::Info, "archive"), "Clear the logs?", parts, "Clear the logs")
    }
}

pub async fn ask(this: &WeakEntity<Shell>, cx: &mut AsyncWindowContext, dialog: Dialog) -> Answer {
    let (answer, answered) = oneshot::channel();
    let shown = this.update_in(cx, |shell, window, cx| {
        shell.focus_before = window.focused(cx);
        shell.dialog = Some((dialog, answer));
        window.focus(&shell.dialog_focus, cx);
        cx.notify();
    });
    if shown.is_err() {
        return Answer::Cancel;
    }
    answered.await.unwrap_or(Answer::Cancel)
}

impl Shell {
    pub fn answer(&mut self, answer: Answer, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some((dialog, asked)) = self.dialog.take() else {
            return;
        };
        let answer = match answer {
            Answer::Confirm(_) => Answer::Confirm(dialog.switched),
            answer => answer,
        };
        let _ = asked.send(answer);
        let focus = self.focus_before.take().unwrap_or_else(|| self.focus.clone());
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (dialog, _) = self.dialog.as_ref()?;
        let answers = |answer| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| this.answer(answer, window, cx))
        };
        let parts = dialog.parts.iter().map(|part| match part {
            Part::Text(text) => body(text.clone()).into_any_element(),
            Part::Path(path) => div()
                .px(px(14.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(rgb(BG_DEEP))
                .text_color(rgb(TEXT_MUTED))
                .child(mono(path.clone()).text_size(px(12.)))
                .into_any_element(),
            Part::List(items) => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(14.))
                .rounded(px(14.))
                .bg(rgb(BG_DEEP))
                .text_size(px(15.))
                .line_height(px(22.))
                .children(items.iter().map(|item| bullet(body(item.clone()))))
                .into_any_element(),
            Part::Switch(label, hint) => {
                let control =
                    switch("dialog-switch", label.clone(), dialog.switched).on_click(cx.listener(|this, _, _, cx| {
                        if let Some((dialog, _)) = &mut this.dialog {
                            dialog.switched = !dialog.switched;
                            cx.notify();
                        }
                    }));
                set_row(t(label.clone()), t(hint.clone()), control).into_any_element()
            }
        });
        let card = div()
            .id("dialog")
            .role(Role::Dialog)
            .aria_label(dialog.title.clone())
            .occlude()
            .flex()
            .flex_col()
            .gap(px(16.))
            .w_full()
            .max_w(px(480.))
            .max_h_full()
            .overflow_y_scroll()
            .p(px(28.))
            .rounded(px(28.))
            .bg(rgb(BG_RAISED))
            .border_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(14.))
                    .child(badge(dialog.icon.0, dialog.icon.1))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(DISPLAY)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(24.))
                            .line_height(px(30.))
                            .child(t(dialog.title.clone())),
                    ),
            )
            .children(parts.map(|part| div().flex_none().child(part)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(12.))
                    .pt(px(4.))
                    .child(
                        button("cancel", dialog.cancel.0, None, dialog.cancel.1, true)
                            .track_focus(&self.dialog_focus)
                            .on_click(answers(Answer::Cancel)),
                    )
                    .children(
                        dialog.skip.map(|label| {
                            button("skip", Style::Ghost, None, label, true).on_click(answers(Answer::Skip))
                        }),
                    )
                    .children(dialog.confirm.as_ref().map(|(style, label)| {
                        button("confirm", *style, None, label.clone(), true).on_click(answers(Answer::Confirm(false)))
                    })),
            );
        let scrim = div()
            .id("scrim")
            .absolute()
            .top(px(36.))
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .bg(rgba(0x0A101DC7));
        Some(scrim.child(card).into_any_element())
    }
}

pub fn bullet(content: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .gap(px(10.))
        .child(
            div()
                .flex_none()
                .mt(px(9.))
                .size(px(5.))
                .rounded_full()
                .bg(rgb(TEXT_SUBTLE)),
        )
        .child(div().flex_1().min_w_0().child(content))
}
