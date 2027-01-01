// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
mod about;
mod act;
mod details;
mod dialog;
mod games;
mod input;
mod library;
mod settings;
mod theme;
mod words;

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use gpui::{
    AnyElement, App, AssetSource, Bounds, Context, Entity, FocusHandle, FontWeight, KeyBinding, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Result, Role, ScrollHandle, SharedString, TitlebarOptions,
    UniformListScrollHandle, Window, WindowBounds, WindowControlArea, WindowDecorations, WindowOptions, actions, div,
    img, point, prelude::*, px, rgb, size,
};

use crate::app::{SettingsView, TokenState};
use crate::launcher::{Launcher, VERSION};
use crate::launcher_update::{self, Update};
use crate::library::{Ask, Check, Details, GamesPage, LibraryEntry};
use act::Run;
use dialog::{Answer, Dialog};
use input::Input;
use theme::*;
use words::{Kind, Style};

actions!(launcher, [Tab, TabPrev, Escape]);

const TITLE: &str = "Mellow Fellows Mod Launcher";
pub const OFFLINE: &str = "We can't check for updates right now. That's fine: your installed mods keep working, and you can \
                           still uninstall. Installing and updating wait until you're back online.";

const LINKS: [&str; 5] = [
    "https://mellow-fellows.eu/",
    "https://www.patreon.com/cw/MellowFellows",
    "https://www.youtube.com/@MellowFellowsOfficial",
    "https://www.reddit.com/user/TheMellowFellows/",
    "https://github.com/",
];

macro_rules! assets {
    ($($path:literal),* $(,)?) => {
        const ASSETS: &[(&str, &[u8])] = &[$(($path, include_bytes!(concat!("../../assets/", $path)))),*];
    };
}
assets!(
    "brands/github.svg",
    "brands/reddit.svg",
    "brands/youtube.svg",
    "fellow-honey.svg",
    "fellow-sage.svg",
    "icons/alert.svg",
    "icons/archive.svg",
    "icons/back.svg",
    "icons/check.svg",
    "icons/close.svg",
    "icons/copy.svg",
    "icons/download.svg",
    "icons/external.svg",
    "icons/folder.svg",
    "icons/globe.svg",
    "icons/heart.svg",
    "icons/info.svg",
    "icons/library.svg",
    "icons/maximize.svg",
    "icons/minimize.svg",
    "icons/next.svg",
    "icons/offline.svg",
    "icons/refresh.svg",
    "icons/repair.svg",
    "icons/restore.svg",
    "icons/save.svg",
    "icons/settings.svg",
    "icons/shield.svg",
    "icons/trash.svg",
    "icons/verified.svg",
    "logo.svg",
    "monogram.svg",
    "sparkle.svg",
);
macro_rules! fonts {
    ($($file:literal),* $(,)?) => {
        vec![$(Cow::Borrowed(include_bytes!(concat!("../../assets/fonts/", $file)).as_slice())),*]
    };
}

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ASSETS
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, data)| Cow::Borrowed(*data)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ASSETS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| (*p).into())
            .collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Welcome,
    Setup,
    Library,
    Mod(&'static str),
    Games,
    Settings,
    About,
    Notices,
}

#[derive(Clone)]
pub enum Do {
    CollectLogs(&'static str),
    CheckAgain,
    UpdateLauncher,
}

#[derive(Clone)]
pub struct Button {
    pub label: &'static str,
    pub run: Do,
}

#[derive(Clone)]
pub struct Banner {
    pub key: &'static str,
    pub kind: Kind,
    pub icon: &'static str,
    pub title: String,
    pub text: String,
    pub button: Option<Button>,
}

impl Banner {
    fn new(kind: Kind, icon: &'static str, title: &str, text: impl Into<String>) -> Banner {
        let text = words::capital(&text.into());
        Banner {
            key: "page",
            kind,
            icon,
            title: title.into(),
            text,
            button: None,
        }
    }

    pub fn error(title: &str, text: impl Into<String>) -> Banner {
        Banner::new(Kind::Danger, "alert", title, text)
    }

    pub fn ok(title: &str, text: impl Into<String>) -> Banner {
        Banner::new(Kind::Ok, "check", title, text)
    }

    pub fn info(title: &str, text: impl Into<String>) -> Banner {
        Banner::new(Kind::Info, "info", title, text)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Layout {
    Compact,
    Usual,
    Deck,
}

impl Layout {
    fn of(window: &Window) -> Layout {
        let size = window.viewport_size();
        match () {
            _ if size.width < px(900.) => Layout::Compact,
            _ if size.width >= px(1200.) && size.height >= px(760.) => Layout::Deck,
            _ => Layout::Usual,
        }
    }

    pub fn pick(self, compact: f32, usual: f32, deck: f32) -> gpui::Pixels {
        px(match self {
            Layout::Compact => compact,
            Layout::Usual => usual,
            Layout::Deck => deck,
        })
    }
}

pub struct Shell {
    app: Arc<Launcher>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    notices_scroll: UniformListScrollHandle,
    dragged: Option<(ScrollHandle, Pixels)>,
    page: Page,
    ticket: usize,
    reading: usize,
    slow: bool,
    cards: usize,
    banners: Vec<Banner>,
    dialog: Option<(Dialog, oneshot::Sender<Answer>)>,
    dialog_focus: FocusHandle,
    focus_before: Option<FocusHandle>,

    entries: Vec<LibraryEntry>,
    details: Option<Details>,
    games: Option<GamesPage>,
    settings: Option<SettingsView>,

    checking: bool,
    checked: bool,
    stale: bool,
    source_changes: usize,
    check_dismissed: bool,

    run: Option<Run>,
    collecting: bool,
    backing_up: bool,
    rescanning: bool,
    choosing: bool,
    saving_token: bool,
    token_state: TokenState,
    reading_token: bool,
    token_changes: usize,
    update: Option<Update>,
    update_closed: Option<semver::Version>,
    checking_launcher: bool,
    last_check: SystemTime,
    updating: bool,

    all_notes: bool,
    installs_open: bool,
    copied: bool,

    token: Entity<Input>,
    repos: Vec<(&'static str, Entity<Input>)>,
    typed: String,
}

fn check_every() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(seconds) = std::env::var("MF_CHECK_EVERY").ok().and_then(|s| s.parse().ok()) {
        return Duration::from_secs(seconds);
    }
    Duration::from_secs(60 * 60)
}

impl Shell {
    fn new(app: Arc<Launcher>, window: &mut Window, cx: &mut Context<Self>) -> Shell {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_activation(window, |shell, window, cx| {
            if window.is_window_active() {
                shell.ask_for_motion(cx);
                shell.check_when_due(window, cx);
            }
            let running = shell.entries.iter().any(|e| e.running);
            let shown = matches!(shell.page, Page::Library | Page::Mod(_));
            if window.is_window_active() && running && shown && shell.idle() {
                shell.reload(window, cx);
            }
        })
        .detach();
        cx.on_focus_lost(window, |shell, window, cx| window.focus(&shell.focus, cx))
            .detach();
        let shell = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            shell
                .update(cx, |shell, cx| shell.may_close(window, cx))
                .unwrap_or(true)
        });
        Shell {
            app,
            focus,
            scroll: ScrollHandle::new(),
            notices_scroll: UniformListScrollHandle::new(),
            dragged: None,
            page: Page::Library,
            ticket: 0,
            reading: 0,
            slow: false,
            cards: 0,
            banners: Vec::new(),
            dialog: None,
            dialog_focus: cx.focus_handle().tab_stop(true),
            focus_before: None,
            entries: Vec::new(),
            details: None,
            games: None,
            settings: None,
            checking: false,
            checked: false,
            stale: false,
            source_changes: 0,
            check_dismissed: false,
            run: None,
            collecting: false,
            backing_up: false,
            rescanning: false,
            choosing: false,
            saving_token: false,
            token_state: TokenState::default(),
            reading_token: false,
            token_changes: 0,
            update: None,
            update_closed: None,
            checking_launcher: false,
            last_check: SystemTime::now(),
            updating: false,
            all_notes: false,
            installs_open: false,
            copied: false,
            token: cx.new(|cx| Input::new("GitHub token", "github_pat_…", true, cx)),
            repos: Vec::new(),
            typed: String::new(),
        }
    }

    fn ask_for_motion(&mut self, cx: &mut Context<Self>) {
        let asked = cx.background_spawn(async { crate::motion::reduced() });
        cx.spawn(async move |_, cx| {
            let Some(less) = asked.await else { return };
            cx.update(|cx| {
                if less != cx.reduce_motion() {
                    log!("the system wants less motion: {less}");
                    cx.set_reduce_motion(less);
                }
            });
        })
        .detach();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_for_motion(cx);
        let settings = self.app.settings.get();
        self.page = if settings.welcome_done {
            Page::Library
        } else {
            Page::Welcome
        };
        #[cfg(debug_assertions)]
        self.open_named(&std::env::var("MF_PAGE").unwrap_or_default());
        self.reload(window, cx);
        if self.page != Page::Library {
            self.reread_cards(window, cx);
        }
        if settings.check_at_start {
            self.check(Ask::Check, window, cx);
            self.check_launcher(false, |_, _, _| {}, window, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(check_every() / 12).await;
                let _ = this.update_in(cx, |shell, window, cx| shell.check_when_due(window, cx));
                if this.upgrade().is_none() {
                    break;
                }
            }
        })
        .detach();
    }

    fn check_when_due(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let due = self.last_check.elapsed().map_or(true, |since| since >= check_every());
        if !due || self.checking || self.updating || !self.idle() || !self.app.settings.get().check_at_start {
            return;
        }
        let mods = |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
            if shell.idle() {
                shell.last_check = SystemTime::now();
                shell.check(Ask::Quietly, window, cx);
            }
        };
        self.check_launcher(false, mods, window, cx);
    }

    fn check_launcher(
        &mut self,
        asked: bool,
        then: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if asked {
            self.update_closed = None;
        }
        if self.checking_launcher || self.updating {
            return;
        }
        self.checking_launcher = true;
        let check = cx.background_spawn(async { launcher_update::check() });
        cx.spawn_in(window, async move |this, cx| {
            let found = check.await;
            let _ = this.update_in(cx, |shell, window, cx| {
                shell.checking_launcher = false;
                let offline = matches!(&found, Err(e) if e.offline);
                if let Ok(update) = found
                    && !shell.updating
                {
                    shell.update = update;
                    cx.notify();
                }
                if !offline {
                    then(shell, window, cx);
                }
            });
        })
        .detach();
    }

    pub fn check_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.last_check = SystemTime::now();
        self.check(Ask::Anew, window, cx);
        self.check_launcher(true, |_, _, _| {}, window, cx);
    }

    #[cfg(debug_assertions)]
    fn open_named(&mut self, name: &str) {
        self.page = match name {
            "welcome" => Page::Welcome,
            "setup" => Page::Setup,
            "library" => Page::Library,
            "games" => Page::Games,
            "settings" => Page::Settings,
            "about" => Page::About,
            "notices" => Page::Notices,
            _ => match crate::catalog::CATALOG
                .iter()
                .find(|m| Some(m.id) == name.strip_prefix("mod/"))
            {
                Some(m) => Page::Mod(m.id),
                None => return,
            },
        };
    }

    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.app.busy.writing() {
            return true;
        }
        log!("closing waits: the game folder is being changed");
        let text = "Close the launcher once it's done: stopped halfway, a mod would stay half installed.";
        self.show(
            Banner {
                key: "closing",
                ..Banner::info("Still working on it.", text)
            },
            cx,
        );
        window.activate_window();
        false
    }

    fn idle(&self) -> bool {
        self.run.is_none() && self.dialog.is_none()
    }

    pub fn show(&mut self, banner: Banner, cx: &mut Context<Self>) {
        match self.banners.iter_mut().find(|b| b.key == banner.key) {
            Some(same) => *same = banner,
            None => self.banners.push(banner),
        }
        cx.notify();
    }

    pub fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.banners.retain(|b| b.key == "closing");
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.details = self.details.take().filter(|d| page == Page::Mod(d.entry.id));
        (self.all_notes, self.installs_open, self.copied) = (false, false, false);
        self.typed.clear();
        window.focus(&self.focus, cx);
        self.reload(window, cx);
        self.check_stale(window, cx);
        cx.notify();
    }

    fn check_stale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stale && matches!(self.page, Page::Library | Page::Mod(_)) {
            self.check(Ask::Check, window, cx);
        }
    }

    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ticket += 1;
        (self.reading, self.slow) = (0, false);
        let app = self.app.clone();
        let failed = "This page didn't load.";
        match self.page {
            Page::Library => self.reread_cards(window, cx),
            Page::Mod(id) => self.read_page(
                window,
                cx,
                move || crate::library::details(&app, id.into()).map(Box::new),
                move |shell, details, _, cx| match details {
                    Ok(details) => {
                        if let Some(entry) = shell.entries.iter_mut().find(|e| e.id == id) {
                            *entry = details.entry.clone();
                        }
                        shell.details = Some(*details);
                    }
                    Err(e) => shell.show(Banner::error(failed, e), cx),
                },
            ),
            Page::Games | Page::Setup => self.read_games(window, cx),
            Page::Settings => {
                self.show_settings(cx);
                self.read_games(window, cx);
                self.read_token(cx);
            }
            Page::Welcome | Page::About | Page::Notices => {}
        }
    }

    fn read_games(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.app.clone();
        let read = move || crate::library::games(&app);
        self.read_page(window, cx, read, |shell, games, _, _| {
            shell.games = Some(games);
            shell.rescanning = false;
        });
    }

    fn read_page<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        read: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Shell, T, &mut Window, &mut Context<Shell>) + 'static,
    ) {
        self.reading += 1;
        let ticket = self.ticket;
        let read = cx.background_spawn(async move { read() });
        cx.spawn_in(window, async move |this, cx| {
            let data = read.await;
            let _ = this.update_in(cx, |shell, window, cx| {
                if shell.ticket == ticket {
                    shell.reading -= 1;
                    then(shell, data, window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
        self.say_when_slow(cx);
    }

    fn say_when_slow(&mut self, cx: &mut Context<Self>) {
        let ticket = self.ticket;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let _ = this.update(cx, |shell, cx| {
                if shell.ticket == ticket {
                    shell.slow = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn loading(&self) -> Option<gpui::Text> {
        (self.slow && (self.reading > 0 || self.entries.is_empty())).then(|| t("Loading…"))
    }

    pub fn reread_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cards += 1;
        let (cards, app) = (self.cards, self.app.clone());
        let read = cx.background_spawn(async move { crate::library::library(&app, Ask::No) });
        cx.spawn_in(window, async move |this, cx| {
            let entries = read.await;
            let _ = this.update(cx, |shell, cx| {
                if shell.cards == cards {
                    shell.show_cards(entries, cx);
                }
            });
        })
        .detach();
        self.say_when_slow(cx);
    }

    pub fn set_cards(&mut self, entries: Vec<LibraryEntry>, cx: &mut Context<Self>) {
        self.cards += 1;
        self.show_cards(entries, cx);
    }

    fn show_cards(&mut self, entries: Vec<LibraryEntry>, cx: &mut Context<Self>) {
        if let Some(details) = &mut self.details
            && let Some(entry) = entries.iter().find(|e| e.id == details.entry.id)
        {
            details.entry = entry.clone();
        }
        self.entries = entries;
        cx.notify();
    }

    pub fn games_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload(window, cx);
        self.reread_cards(window, cx);
    }

    pub fn check(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking || self.run.is_some() {
            return;
        }
        self.checking = true;
        cx.notify();
        let (changes, cards, app) = (self.source_changes, self.cards, self.app.clone());
        let began = std::time::Instant::now();
        let check = cx.background_spawn(async move { crate::library::library(&app, ask) });
        cx.spawn_in(window, async move |this, cx| {
            let entries = check.await;
            if ask == Ask::Anew {
                cx.background_executor()
                    .timer(Duration::from_millis(700).saturating_sub(began.elapsed()))
                    .await;
            }
            let _ = this.update_in(cx, |shell, window, cx| {
                shell.checking = false;
                shell.stale = shell.source_changes != changes;
                if shell.app.sources.offline() {
                    shell.last_check = SystemTime::UNIX_EPOCH;
                    if ask == Ask::Quietly {
                        cx.notify();
                        return;
                    }
                }
                if shell.cards == cards {
                    shell.checked(entries, cx);
                } else {
                    (shell.checked, shell.check_dismissed) = (true, false);
                    shell.reread_cards(window, cx);
                }
                if shell.idle() && matches!(shell.page, Page::Mod(_) | Page::Games | Page::Setup | Page::Settings) {
                    shell.reload(window, cx);
                }
                shell.check_stale(window, cx);
            });
        })
        .detach();
    }

    fn checked(&mut self, entries: Vec<LibraryEntry>, cx: &mut Context<Self>) {
        self.checked = true;
        self.check_dismissed = false;
        self.set_cards(entries, cx);
    }

    pub fn open(&mut self, url: &str, cx: &mut Context<Self>) {
        if LINKS.iter().any(|ours| url.starts_with(ours)) {
            cx.open_url(url);
        } else {
            log!("not a link we open: {url}");
        }
    }

    fn pressed(&mut self, what: Do, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            Do::CollectLogs(id) => self.collect_logs(id, "logs", window, cx),
            Do::CheckAgain => self.check_now(window, cx),
            Do::UpdateLauncher => {
                let Some(update) = self.update.clone().filter(|_| !self.updating) else {
                    return;
                };
                self.updating = true;
                cx.notify();
                let app = self.app.clone();
                let install = cx.background_spawn(async move { launcher_update::install(&app, &update) });
                cx.spawn(async move |this, cx| match install.await {
                    Ok(()) => launcher_update::restart(),
                    Err(e) => {
                        let _ = this.update(cx, |shell, cx| {
                            shell.updating = false;
                            shell.show(Banner::error("The launcher's update didn't go through.", e), cx);
                        });
                    }
                })
                .detach();
            }
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let typing = std::iter::once(&self.token).chain(self.repos.iter().map(|(_, i)| i));
        let in_field = typing
            .into_iter()
            .any(|i| gpui::Focusable::focus_handle(i, cx).is_focused(window));
        if self.page == Page::Settings && !in_field && !event.keystroke.modifiers.modified() {
            self.type_hidden(&event.keystroke.key, window, cx);
        }
        if in_field || self.dialog.is_some() || event.keystroke.modifiers.modified() {
            return;
        }
        let scroll = if self.page == Page::Notices {
            &self.notices_scroll.0.borrow().base_handle
        } else {
            &self.scroll
        };
        let view = scroll.bounds().size.height;
        let by = match event.keystroke.key.as_str() {
            "up" => px(48.),
            "down" => px(-48.),
            "pageup" => view - px(48.),
            "pagedown" => px(48.) - view,
            "home" => scroll.max_offset().y,
            "end" => -scroll.max_offset().y,
            _ => return,
        };
        scroll_to(scroll, scroll.offset().y + by);
        cx.notify();
    }

    pub fn bar(&self, id: &'static str, scroll: &ScrollHandle, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let handle = scroll.clone();
        theme::scrollbar(id, scroll).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |shell, event: &MouseDownEvent, _, cx| {
                let Some((top, height)) = theme::thumb(&handle) else {
                    return;
                };
                let at = event.position.y - handle.bounds().top();
                let on_thumb = at >= top && at < top + height;
                shell.dragged = Some((handle.clone(), if on_thumb { at - top } else { height / 2. }));
                shell.drag(event.position.y, cx);
                cx.stop_propagation();
            }),
        )
    }

    fn drag(&mut self, y: Pixels, cx: &mut Context<Self>) {
        if let Some((scroll, grabbed)) = &self.dragged
            && let Some((_, height)) = theme::thumb(scroll)
        {
            let (view, top) = (scroll.bounds(), y - *grabbed);
            let part = (top - view.top()) / (view.size.height - height);
            scroll_to(scroll, -scroll.max_offset().y * part);
            cx.notify();
        }
    }

    fn title_bar(&self, window: &Window) -> impl IntoElement {
        let maximized = window.is_maximized();
        let control = |id: &'static str, label: &'static str, name: &'static str, area: WindowControlArea| {
            let close = area == WindowControlArea::Close;
            let button = div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .window_control_area(area)
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .w(px(46.))
                .h_full()
                .hover(move |s| s.bg(rgb(if close { EMBER } else { BG_SURFACE })))
                .child(icon(name, 16., TEXT_MUTED));
            #[cfg(not(windows))]
            let button = button
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| match area {
                    WindowControlArea::Min => window.minimize_window(),
                    WindowControlArea::Max => window.zoom_window(),
                    _ => window.dispatch_action(Box::new(Close), cx),
                });
            button
        };
        let bar = div()
            .id("title-bar")
            .window_control_area(WindowControlArea::Drag)
            .flex()
            .flex_none()
            .items_center()
            .h(px(36.))
            .pl(px(16.))
            .bg(rgb(BG_DEEP))
            .border_b_1()
            .border_color(rgb(LINE));
        #[cfg(not(windows))]
        let bar = bar.on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        });
        let (max, max_icon) = if maximized {
            ("Restore", "restore")
        } else {
            ("Maximize", "maximize")
        };
        bar.child(
            div()
                .flex_1()
                .text_size(px(13.))
                .line_height(px(16.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(TEXT_SUBTLE))
                .child(TITLE),
        )
        .child(control("minimize", "Minimize", "minimize", WindowControlArea::Min))
        .child(control("maximize", max, max_icon, WindowControlArea::Max))
        .child(control("close", "Close", "close", WindowControlArea::Close))
    }

    fn side(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let waiting = self
            .entries
            .iter()
            .filter_map(|e| words::card(e, false).action)
            .filter(|a| {
                use crate::actions::Action::{Repair, Update};
                matches!(a.what, words::What::Act(Update | Repair))
            });
        let waiting = waiting.count();
        let here = match self.page {
            Page::Settings => "Settings",
            Page::About | Page::Notices => "About",
            _ => "Library",
        };
        let item = |label: &'static str, name: &'static str, page: Page, count: usize| {
            let current = here == label;
            let spoken = if count > 0 {
                format!("{label}, needs attention: {count}")
            } else {
                label.into()
            };
            clickable(label, Role::Link, spoken)
                .flex()
                .items_center()
                .gap(px(12.))
                .h(layout.pick(44., 44., 52.))
                .px(px(12.))
                .rounded(px(14.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(if current { TEXT } else { TEXT_MUTED }))
                .map(|d| {
                    if current {
                        d.bg(rgb(BG_SURFACE))
                    } else {
                        d.hover(|s| s.bg(rgb(BG_RAISED)).text_color(rgb(TEXT)))
                    }
                })
                .on_click(cx.listener(move |shell, _, window, cx| shell.go(page, window, cx)))
                .child(icon(name, 20., if current { HONEY } else { TEXT_MUTED }))
                .child(div().flex_1().child(label))
                .when(count > 0, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .min_w(px(22.))
                            .h(px(22.))
                            .px(px(7.))
                            .rounded_full()
                            .bg(rgb(DUSK_TINT))
                            .text_color(rgb(DUSK_ON_TINT))
                            .text_size(px(12.))
                            .child(count.to_string()),
                    )
                })
        };
        let library = item("Library", "library", Page::Library, waiting);
        let settings = item("Settings", "settings", Page::Settings, 0);
        let about = item("About", "info", Page::About, 0);
        let word = |text: &'static str, color| div().text_color(rgb(color)).child(text);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .w(layout.pick(176., 200., 236.))
            .py(px(20.))
            .px(px(12.))
            .bg(rgb(BG_DEEP))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .pt(px(4.))
                    .px(px(12.))
                    .pb(px(20.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child(
                        div()
                            .flex()
                            .gap(px(5.))
                            .text_size(px(19.))
                            .child(word("Mellow", SAGE))
                            .child(word("Fellows", HONEY)),
                    )
                    .child(label("Mod launcher", TEXT_SUBTLE)),
            )
            .children([library, settings, about])
    }

    fn foot(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(layout.pick(44., 44., 52.))
            .pl(px(16.))
            .pr(px(12.))
            .bg(rgb(BG_DEEP))
            .border_t_1()
            .border_color(rgb(LINE))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(rgb(TEXT_SUBTLE))
            .child(
                div()
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .border_2()
                    .border_color(rgb(HONEY))
                    .child(img("monogram.svg").size(px(20.))),
            )
            .child(div().flex_1().child(t("by the Mellow Fellows")))
            .child(mono(format!("Launcher v{VERSION}")).text_size(px(12.)))
            .child(div().w(px(1.)).h(px(16.)).bg(rgb(LINE)))
            .child(
                clickable("support", Role::Link, "Support us")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(40.))
                    .px(px(10.))
                    .rounded(px(10.))
                    .hover(|s| s.bg(rgb(BG_RAISED)))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(rgb(HONEY))
                    .on_click(cx.listener(|shell, _, window, cx| shell.go(Page::About, window, cx)))
                    .child(icon("heart", 16., HONEY))
                    .child("Support us"),
            )
    }

    fn all_banners(&self) -> Vec<Banner> {
        let mut banners = self.banners.clone();
        let shown = |u: &&Update| self.page == Page::Library && self.update_closed.as_ref() != Some(&u.version);
        if let Some(update) = self.update.as_ref().filter(shown) {
            let label = if self.updating {
                "Updating…"
            } else {
                "Restart to update"
            };
            let title = format!("A new version of the launcher is ready (v{}).", update.version);
            banners.push(Banner {
                key: "launcher",
                icon: "refresh",
                button: Some(Button {
                    label,
                    run: Do::UpdateLauncher,
                }),
                ..Banner::info(&title, "Restarting takes a few seconds.")
            });
        }
        let shows_check = matches!(self.page, Page::Library | Page::Mod(_) | Page::Games | Page::Setup);
        let failed = self.entries.iter().find_map(|e| match &e.check {
            Check::Failed(e) => Some(e),
            _ => None,
        });
        if let Some(e) = failed.filter(|_| shows_check && !self.check_dismissed) {
            let banner = if e.offline {
                Banner {
                    icon: "offline",
                    ..Banner::info("You're offline.", OFFLINE)
                }
            } else {
                let keep = "Your installed mods keep working, and you can still uninstall.";
                Banner::error(
                    "We couldn't check for updates.",
                    format!("{} {keep}", words::sentence(&e.reason)),
                )
            };
            banners.push(Banner {
                key: "check",
                button: Some(Button {
                    label: "Try again",
                    run: Do::CheckAgain,
                }),
                ..banner
            });
        }
        banners
    }

    fn banner(&self, banner: Banner, cx: &mut Context<Self>) -> impl IntoElement {
        let key = banner.key;
        let on = self.run.is_none() && !(key == "launcher" && self.updating) && !(key == "check" && self.checking);
        div()
            .id(key)
            .role(Role::Alert)
            .aria_label(SharedString::from(format!("{} {}", banner.title, banner.text)))
            .flex()
            .items_center()
            .gap(px(14.))
            .min_h(px(64.))
            .py(px(10.))
            .pl(px(16.))
            .pr(px(10.))
            .rounded(px(16.))
            .bg(rgb(BG_RAISED))
            .border_1()
            .border_color(rgb(LINE))
            .child(badge(banner.kind, banner.icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .child(library::rich(
                        &[
                            words::Span::Bold(banner.title),
                            words::Span::Text(format!(" {}", banner.text)),
                        ],
                        TEXT_MUTED,
                    )),
            )
            .children(banner.button.map(|b| {
                let what = b.run;
                button("banner-action", Style::Ghost, None, b.label, on).when(on, |d| {
                    d.on_click(cx.listener(move |shell, _, window, cx| shell.pressed(what.clone(), window, cx)))
                })
            }))
            .child(
                clickable("dismiss", Role::Button, "Dismiss")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(44.))
                    .rounded(px(12.))
                    .hover(|s| s.bg(rgb(BG_SURFACE)))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        match key {
                            "launcher" => shell.update_closed = shell.update.as_ref().map(|u| u.version.clone()),
                            "check" => shell.check_dismissed = true,
                            _ => shell.banners.retain(|b| b.key != key),
                        }
                        cx.notify();
                    }))
                    .child(icon("close", 20., TEXT_MUTED)),
            )
    }

    fn current_page(&self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.page {
            Page::Welcome => self.welcome(layout, cx).into_any_element(),
            Page::Library => self.library(layout, cx).into_any_element(),
            Page::Mod(_) => self.mod_details(layout, cx).into_any_element(),
            Page::Games | Page::Setup => self.finding_games(cx).into_any_element(),
            Page::Settings => self.settings_page(layout, window, cx).into_any_element(),
            Page::About => self.about(layout, cx).into_any_element(),
            Page::Notices => {
                let sides = layout.pick(176. + 48., 200. + 64., 236. + 96.);
                self.notices(window.viewport_size().width - sides, cx)
                    .into_any_element()
            }
        }
    }

    pub fn back(&self, label: &'static str, page: Page, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        clickable("back", Role::Link, label)
            .flex()
            .flex_none()
            .self_start()
            .items_center()
            .gap(px(6.))
            .h(px(40.))
            .mt(px(-8.))
            .mb(px(-6.))
            .ml(px(-4.))
            .pl(px(4.))
            .pr(px(10.))
            .rounded(px(10.))
            .text_size(px(15.))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_color(rgb(TEXT_MUTED))
            .hover(|s| s.bg(rgb(BG_RAISED)).text_color(rgb(TEXT)))
            .on_click(cx.listener(move |shell, _, window, cx| shell.go(page, window, cx)))
            .child(icon("back", 20., TEXT_MUTED))
            .child(label)
    }

    pub fn link(&self, label: &'static str, url: impl Into<SharedString>, cx: &mut Context<Self>) -> AnyElement {
        let (label, url) = (SharedString::from(label), url.into());
        clickable(label.clone(), Role::Link, label.clone())
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(HONEY))
            .underline()
            .hover(|s| s.text_color(rgb(HONEY_ON_TINT)))
            .on_click(cx.listener(move |shell, _, _, cx| shell.open(&url, cx)))
            .child(label)
            .into_any_element()
    }
}

actions!(launcher, [Close]);

fn scroll_to(scroll: &ScrollHandle, y: Pixels) {
    scroll.set_offset(point(px(0.), y.clamp(-scroll.max_offset().y, px(0.))));
}

#[cfg(not(windows))]
fn edges(window: &Window) -> Vec<AnyElement> {
    use gpui::{CursorStyle as C, ResizeEdge as E};
    if window.is_maximized() || window.is_fullscreen() {
        return Vec::new();
    }
    let edge = |id: &'static str, edge: E, cursor: C| {
        div()
            .id(id)
            .absolute()
            .cursor(cursor)
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.start_window_resize(edge);
                cx.stop_propagation();
            })
    };
    let (thin, corner, none) = (px(6.), px(12.), px(0.));
    vec![
        edge("n", E::Top, C::ResizeUpDown)
            .top(none)
            .left(corner)
            .right(corner)
            .h(px(4.)),
        edge("s", E::Bottom, C::ResizeUpDown)
            .bottom(none)
            .left(corner)
            .right(corner)
            .h(thin),
        edge("w", E::Left, C::ResizeLeftRight)
            .left(none)
            .top(corner)
            .bottom(corner)
            .w(thin),
        edge("e", E::Right, C::ResizeLeftRight)
            .right(none)
            .top(corner)
            .bottom(corner)
            .w(thin),
        edge("nw", E::TopLeft, C::ResizeUpLeftDownRight)
            .left(none)
            .top(none)
            .size(thin),
        edge("ne", E::TopRight, C::ResizeUpRightDownLeft)
            .right(none)
            .top(none)
            .size(thin),
        edge("sw", E::BottomLeft, C::ResizeUpRightDownLeft)
            .left(none)
            .bottom(none)
            .size(corner),
        edge("se", E::BottomRight, C::ResizeUpLeftDownRight)
            .right(none)
            .bottom(none)
            .size(corner),
    ]
    .into_iter()
    .map(IntoElement::into_any_element)
    .collect()
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = Layout::of(window);
        let bare = matches!(self.page, Page::Welcome | Page::Setup);
        let gap = layout.pick(16., 20., 24.);
        let content = theme::behind(self.dialog.is_some(), || {
            let scroll = self.scroll.clone();
            let (banners, page) = theme::scrolls(&scroll, || {
                let banners = self
                    .all_banners()
                    .into_iter()
                    .map(|b| self.banner(b, cx).into_any_element());
                (banners.collect::<Vec<_>>(), self.current_page(layout, window, cx))
            });
            let main = div()
                .id("main")
                .role(Role::Main)
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .map(|m| match (bare, layout) {
                    (true, Layout::Compact) => m.py(px(28.)).px(px(36.)),
                    (true, _) => m.py(px(36.)).px(px(56.)),
                    (_, Layout::Compact) => m.py(px(22.)).px(px(24.)),
                    (_, Layout::Usual) => m.py(px(28.)).px(px(32.)),
                    (_, Layout::Deck) => m.py(px(40.)).px(px(48.)),
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .min_h_full()
                        .w_full()
                        .gap(gap)
                        .when(!banners.is_empty(), |d| {
                            d.child(div().flex().flex_col().flex_none().gap(px(12.)).children(banners))
                        })
                        .child(page),
                );
            let bar = self.bar("page-bar", &scroll, cx);
            let side = (!bare).then(|| self.side(layout, cx).into_any_element());
            let foot = (!bare).then(|| self.foot(layout, cx).into_any_element());
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .children(side)
                        .child(main)
                        .child(bar),
                )
                .children(foot)
        });
        let root = div()
            .id("window")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Tab, window, cx| {
                theme::follow_focus();
                window.focus_next(cx);
            }))
            .on_action(cx.listener(|_, _: &TabPrev, window, cx| {
                theme::follow_focus();
                window.focus_prev(cx);
            }))
            .on_action(cx.listener(|shell, _: &Escape, window, cx| shell.answer(Answer::Cancel, window, cx)))
            .on_action(cx.listener(|shell, _: &Close, window, cx| {
                if shell.may_close(window, cx) {
                    window.remove_window();
                }
            }))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_move(cx.listener(|shell, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    shell.drag(event.position.y, cx);
                } else {
                    shell.dragged = None;
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|shell, _, _, _| shell.dragged = None))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(BG_PAGE))
            .font_family(SANS)
            .text_size(px(16.))
            .line_height(px(24.))
            .text_color(rgb(TEXT))
            .child(self.title_bar(window))
            .child(content)
            .children(self.dialog(cx));
        #[cfg(not(windows))]
        let root = root.children(edges(window));
        root
    }
}

#[derive(Clone)]
pub struct Again(mpsc::UnboundedSender<()>);

impl Again {
    pub fn new() -> (Again, mpsc::UnboundedReceiver<()>) {
        let (sender, receiver) = mpsc::unbounded();
        (Again(sender), receiver)
    }

    pub fn set(&self) {
        let _ = self.0.unbounded_send(());
    }
}

pub fn run(app: Arc<Launcher>, mut again: mpsc::UnboundedReceiver<()>) {
    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx: &mut App| {
            let fonts: Vec<Cow<'static, [u8]>> = fonts![
                "Fraunces-Bold.ttf",
                "Fraunces-ExtraBold.ttf",
                "Nunito-Regular.ttf",
                "Nunito-Bold.ttf",
                "Nunito-ExtraBold.ttf",
                "Nunito-Black.ttf",
                "JetBrainsMono-Regular.ttf",
            ];
            if let Err(e) = cx.text_system().add_fonts(fonts) {
                log!("our fonts didn't load: {e:#}");
            }
            input::bind(cx);
            cx.bind_keys([
                KeyBinding::new("tab", Tab, None),
                KeyBinding::new("shift-tab", TabPrev, None),
                KeyBinding::new("escape", Escape, None),
            ]);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(960.), px(640.)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some(TITLE.into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_min_size: Some(size(px(800.), px(560.))),
                window_decorations: Some(WindowDecorations::Client),
                app_id: Some(crate::launcher::ID.into()),
                ..Default::default()
            };
            let window = cx.open_window(options, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = Shell::new(app, window, cx);
                    shell.start(window, cx);
                    shell
                })
            });
            cx.spawn(async move |cx| {
                let window = match window.await {
                    Ok(window) => window,
                    Err(e) => {
                        crate::fatal::no_window(&format!("{e:#}"));
                    }
                };
                while again.next().await.is_some() {
                    log!("started again: the open window comes forward");
                    let _ = window.update(cx, |_, window, _| window.activate_window());
                }
            })
            .detach();
        });
}
