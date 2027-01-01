// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, InspectorElementId, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, PaintQuad, Pixels, Point, Role, ShapedLine, SharedString, Style, TextRun,
    UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative, rgb, rgba, size,
};

use super::theme::{BG_DEEP, HONEY, LINE_STRONG, MONO, TEXT, TEXT_SUBTLE, focused_text, follow, ring};

actions!(
    input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy
    ]
);

pub fn bind(cx: &mut App) {
    let at = Some("Input");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, at),
        KeyBinding::new("delete", Delete, at),
        KeyBinding::new("left", Left, at),
        KeyBinding::new("right", Right, at),
        KeyBinding::new("shift-left", SelectLeft, at),
        KeyBinding::new("shift-right", SelectRight, at),
        KeyBinding::new("ctrl-a", SelectAll, at),
        KeyBinding::new("ctrl-v", Paste, at),
        KeyBinding::new("shift-insert", Paste, at),
        KeyBinding::new("ctrl-c", Copy, at),
        KeyBinding::new("ctrl-x", Cut, at),
        KeyBinding::new("home", Home, at),
        KeyBinding::new("end", End, at),
    ]);
}

const DOT: &str = "•";

pub struct Input {
    focus: FocusHandle,
    label: SharedString,
    pub placeholder: SharedString,
    secret: bool,
    pub off: bool,
    text: String,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    line: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    selecting: bool,
}

impl Input {
    pub fn new(
        label: impl Into<SharedString>,
        placeholder: &'static str,
        secret: bool,
        cx: &mut Context<Self>,
    ) -> Input {
        Input {
            focus: cx.focus_handle().tab_stop(true),
            label: label.into(),
            placeholder: placeholder.into(),
            secret,
            off: false,
            text: String::new(),
            selected: 0..0,
            reversed: false,
            marked: None,
            line: None,
            bounds: None,
            selecting: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_string();
        self.selected = text.len()..text.len();
        self.marked = None;
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn before(&self, at: usize) -> usize {
        self.text[..at].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn after(&self, at: usize) -> usize {
        self.text[at..].chars().next().map_or(at, |c| at + c.len_utf8())
    }

    fn move_to(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selected = at..at;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, at: usize, cx: &mut Context<Self>) {
        let anchor = if self.reversed {
            self.selected.end
        } else {
            self.selected.start
        };
        self.reversed = at < anchor;
        self.selected = at.min(anchor)..at.max(anchor);
        cx.notify();
    }

    fn shown(&self) -> String {
        if self.secret {
            DOT.repeat(self.text.chars().count())
        } else {
            self.text.clone()
        }
    }

    fn text_to_shown(&self, at: usize) -> usize {
        if self.secret {
            self.text[..at].chars().count() * DOT.len()
        } else {
            at
        }
    }

    fn shown_to_text(&self, at: usize) -> usize {
        if !self.secret {
            return at.min(self.text.len());
        }
        self.text
            .char_indices()
            .nth(at / DOT.len())
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        match (&self.line, &self.bounds) {
            (Some(line), Some(bounds)) if !self.text.is_empty() => {
                self.shown_to_text(line.closest_index_for_x(position.x - bounds.left()))
            }
            _ => 0,
        }
    }

    fn utf16_to_text(&self, range: &Range<usize>) -> Range<usize> {
        let byte = |at: usize| {
            let mut units = 0;
            for (i, c) in self.text.char_indices() {
                if units >= at {
                    return i;
                }
                units += c.len_utf16();
            }
            self.text.len()
        };
        byte(range.start)..byte(range.end)
    }

    fn text_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let units = |at: usize| self.text[..at].encode_utf16().count();
        units(range.start)..units(range.end)
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.selected.start = self.before(self.selected.start);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.selected.end = self.after(self.selected.end);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text.replace(['\r', '\n'], ""), window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.secret && !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_string()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.secret && !self.selected.is_empty() {
            self.copy(&Copy, window, cx);
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.off {
            return;
        }
        window.focus(&self.focus, cx);
        self.selecting = true;
        let at = self.index_at(event.position);
        match event.click_count {
            1 if event.modifiers.shift => self.select_to(at, cx),
            1 => self.move_to(at, cx),
            _ => {
                self.move_to(0, cx);
                self.select_to(self.text.len(), cx);
            }
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            let at = self.index_at(event.position);
            self.select_to(at, cx);
        }
    }
}

impl EntityInputHandler for Input {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        if self.secret {
            return None;
        }
        let range = self.utf16_to_text(&range);
        actual.replace(self.text_to_utf16(&range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.text_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = self.utf16_to_text(&range);
        self.reversed = false;
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.text_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.off {
            return;
        }
        let range = range
            .map(|r| self.utf16_to_text(&r))
            .or(self.marked.take())
            .unwrap_or(self.selected.clone());
        self.text.replace_range(range.clone(), text);
        let at = range.start + text.len();
        self.selected = at..at;
        self.reversed = false;
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.off {
            return;
        }
        let start = range
            .as_ref()
            .map(|r| self.utf16_to_text(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone())
            .start;
        self.replace_text_in_range(range, text, window, cx);
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        if let Some(selected) = selected {
            let units = self.text_to_utf16(&(0..start)).end;
            self.selected = self.utf16_to_text(&(units + selected.start..units + selected.end));
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.utf16_to_text(&range);
        let line = self.line.as_ref()?;
        let x = |at| bounds.left() + line.x_for_index(self.text_to_shown(at));
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let at = self.index_at(at);
        Some(self.text_to_utf16(&(0..at)).end)
    }
}

struct Line(Entity<Input>);

struct Drawn {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Option<Drawn>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Drawn> {
        let input = self.0.read(cx);
        let style = window.text_style();
        let empty = input.text.is_empty();
        let text: SharedString = if empty {
            input.placeholder.clone()
        } else {
            input.shown().into()
        };
        let run = |len, underline| TextRun {
            len,
            font: style.font(),
            color: if empty { rgb(TEXT_SUBTLE).into() } else { style.color },
            background_color: None,
            underline,
            strikethrough: None,
        };
        let runs = match input.marked.as_ref().filter(|_| !empty) {
            Some(marked) => {
                let (start, end) = (input.text_to_shown(marked.start), input.text_to_shown(marked.end));
                let underline = Some(UnderlineStyle {
                    color: None,
                    thickness: px(1.),
                    wavy: false,
                });
                let runs = [
                    run(start, None),
                    run(end - start, underline),
                    run(text.len() - end, None),
                ];
                runs.into_iter().filter(|r| r.len > 0).collect()
            }
            None => vec![run(text.len(), None)],
        };
        let line = window
            .text_system()
            .shape_line(text, style.font_size.to_pixels(window.rem_size()), &runs, None);
        let x = |at| bounds.left() + line.x_for_index(if empty { 0 } else { input.text_to_shown(at) });
        let selected = &input.selected;
        let selection = (!selected.is_empty()).then(|| {
            let corners = (
                point(x(selected.start), bounds.top()),
                point(x(selected.end), bounds.bottom()),
            );
            fill(Bounds::from_corners(corners.0, corners.1), rgba(0xE3B25A44))
        });
        let cursor = selected.is_empty().then(|| {
            let height = bounds.bottom() - bounds.top();
            fill(
                Bounds::new(point(x(input.cursor()), bounds.top()), size(px(2.), height)),
                rgb(HONEY),
            )
        });
        Some(Drawn {
            line,
            selection,
            cursor,
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        drawn: &mut Option<Drawn>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.0.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let Some(Drawn {
            line,
            selection,
            cursor,
        }) = drawn.take()
        else {
            return;
        };
        let focused = focus.is_focused(window);
        if let Some(selection) = selection.filter(|_| focused) {
            window.paint_quad(selection);
        }
        let _ = line.paint(
            bounds.origin,
            window.line_height(),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
        if let Some(cursor) = cursor.filter(|_| focused) {
            window.paint_quad(cursor);
        }
        self.0.update(cx, |input, _| {
            input.line = Some(line);
            input.bounds = Some(bounds);
        });
    }
}

impl Focusable for Input {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Input {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let moves = |to: fn(&Input) -> usize, select: bool| {
            move |this: &mut Input, cx: &mut Context<Input>| {
                let at = to(this);
                if select {
                    this.select_to(at, cx)
                } else {
                    this.move_to(at, cx)
                }
            }
        };
        let left = moves(
            |i| {
                if i.selected.is_empty() {
                    i.before(i.cursor())
                } else {
                    i.selected.start
                }
            },
            false,
        );
        let right = moves(
            |i| {
                if i.selected.is_empty() {
                    i.after(i.cursor())
                } else {
                    i.selected.end
                }
            },
            false,
        );
        let select_left = moves(|i| i.before(i.cursor()), true);
        let select_right = moves(|i| i.after(i.cursor()), true);
        div()
            .id("input")
            .role(Role::TextInput)
            .aria_label(self.label.clone())
            .aria_placeholder(self.placeholder.clone())
            .key_context("Input")
            .track_focus(&self.focus.clone().tab_stop(!self.off))
            .cursor(if self.off {
                CursorStyle::OperationNotAllowed
            } else {
                CursorStyle::IBeam
            })
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(move |this, _: &Left, _, cx| left(this, cx)))
            .on_action(cx.listener(move |this, _: &Right, _, cx| right(this, cx)))
            .on_action(cx.listener(move |this, _: &SelectLeft, _, cx| select_left(this, cx)))
            .on_action(cx.listener(move |this, _: &SelectRight, _, cx| select_right(this, cx)))
            .on_action(cx.listener(|this, _: &Home, _, cx| this.move_to(0, cx)))
            .on_action(cx.listener(|this, _: &End, _, cx| this.move_to(this.text.len(), cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.move_to(0, cx);
                this.select_to(this.text.len(), cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.selecting = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.selecting = false))
            .flex()
            .items_center()
            .flex_1()
            .min_w(px(200.))
            .h(px(44.))
            .px(px(14.))
            .overflow_hidden()
            .rounded(px(12.))
            .bg(rgb(BG_DEEP))
            .shadow(ring(2., if focused { HONEY } else { LINE_STRONG }))
            .when(self.off, |d| d.opacity(0.5))
            .font_family(MONO)
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(rgb(TEXT))
            .when(focused, focused_text)
            .children(follow())
            .child(Line(cx.entity()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn typing_accents_and_secrets(cx: &mut TestAppContext) {
        let (input, cx) = cx.add_window_view(|_, cx| Input::new("Name", "name", false, cx));
        input.update_in(cx, |input, window, cx| {
            input.replace_text_in_range(None, "Möppe", window, cx);
            input.backspace(&Backspace, window, cx);
            assert_eq!(input.text(), "Möpp");
            input.move_to(input.before(3), cx);
            assert_eq!(input.selected, 1..1);
            input.delete(&Delete, window, cx);
            assert_eq!(input.text(), "Mpp");
            input.move_to(1, cx);
            input.replace_and_mark_text_in_range(None, "´", None, window, cx);
            assert_eq!(input.marked, Some(1..3));
            input.replace_text_in_range(None, "ó", window, cx);
            assert_eq!((input.text(), &input.marked), ("Mópp", &None));
            assert_eq!(input.text_to_utf16(&(0..3)), 0..2);
            assert_eq!(input.utf16_to_text(&(2..4)), 3..5);
            input.off = true;
            input.replace_and_mark_text_in_range(None, "´", Some(1..1), window, cx);
            input.replace_text_in_range(None, "x", window, cx);
            assert_eq!((input.text(), &input.marked), ("Mópp", &None));
            input.off = false;
        });
        input.update_in(cx, |input, window, cx| {
            input.secret = true;
            assert_eq!(input.shown(), "••••");
            assert_eq!(input.shown_to_text(input.text_to_shown(3)), 3);
            input.select_to(0, cx);
            input.cut(&Cut, window, cx);
            assert_eq!(input.text(), "Mópp");
        });
    }
}
