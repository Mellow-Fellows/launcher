// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use crate::actions::Action;
use crate::games::{Prefix, Store};
use crate::library::{Card, Check, LibraryEntry};
use crate::state::{ForeignLoader, LoaderState, ModState, OtherMods, PartState};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Ok,
    Info,
    Warn,
    Danger,
    Neutral,
    Progress,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Bit {
    Text(String),
    Mono(String),
    Warn(String),
    Dot,
    Verified(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Primary,
    Secondary,
    Ghost,
    Danger,
    DangerGhost,
    Link,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Act(Action),
    Games,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Main {
    pub style: Style,
    pub icon: Option<&'static str>,
    pub label: String,
    pub what: What,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub tag: (Kind, &'static str),
    pub description: Option<String>,
    pub line: Vec<Bit>,
    pub action: Option<Main>,
}

pub fn size(bytes: u64) -> String {
    match bytes {
        1_000_000.. => format!("{:.1} MB", bytes as f64 / 1e6),
        1_000.. => format!("{} KB", (bytes as f64 / 1e3).round()),
        _ => format!("{bytes} B"),
    }
}

pub fn date(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = date.split('-').map(|p| p.parse::<usize>().ok());
    match (parts.next().flatten(), parts.next().flatten(), parts.next().flatten()) {
        (Some(y), Some(m @ 1..=12), Some(d)) => format!("{d} {} {y}", MONTHS[m - 1]),
        _ => date.to_string(),
    }
}

pub fn when(seconds: u64) -> String {
    let zone = jiff::tz::TimeZone::system();
    let Ok(then) = jiff::Timestamp::from_second(seconds as i64) else {
        return "a while ago".into();
    };
    day(
        then.to_zoned(zone.clone()).date(),
        jiff::Timestamp::now().to_zoned(zone).date(),
    )
}

fn day(then: jiff::civil::Date, today: jiff::civil::Date) -> String {
    match today.since((jiff::Unit::Day, then)).map(|s| s.get_days()) {
        Ok(..=0) => "earlier today".into(),
        Ok(1) => "yesterday".into(),
        _ => format!("on {}", date(&then.to_string())),
    }
}

pub fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

pub fn list(items: &[impl AsRef<str>]) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_string(),
        [first @ .., last] => {
            let first: Vec<&str> = first.iter().map(AsRef::as_ref).collect();
            format!("{} and {}", first.join(", "), last.as_ref())
        }
    }
}

pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

pub fn sentence(text: &str) -> String {
    let text = capital(text.trim());
    if text.is_empty() || text.ends_with(['.', '?', '!']) {
        text
    } else {
        text + "."
    }
}

pub fn store(store: Store, prefix: Option<&Prefix>) -> String {
    let store = match store {
        Store::Steam => "Steam",
        Store::EaApp => "EA app",
        Store::Folder => "Folder",
    };
    let Some(Prefix { kind, name, .. }) = prefix else {
        return store.into();
    };
    let place = match *kind {
        "crossOver" => format!("CrossOver bottle “{name}”"),
        "whisky" => format!("Whisky bottle “{name}”"),
        "bottles" => format!("Bottles bottle “{name}”"),
        "heroic" => format!("Heroic prefix “{name}”"),
        "lutris" => format!("Lutris prefix “{name}”"),
        "proton" => format!("Proton prefix “{name}”"),
        _ => format!("Wine prefix {name}"),
    };
    format!("{store} in {place}")
}

pub fn store_fix(entry: &LibraryEntry) -> &'static str {
    match entry.install.as_ref().map(|i| i.store) {
        Some(Store::Steam) => "verify the game's files in Steam",
        Some(Store::EaApp) => "repair the game in the EA app",
        _ => "verify or repair the game in its store",
    }
}

pub struct Installed<'a> {
    pub recorded: bool,
    pub version: Option<&'a str>,
    pub missing: usize,
    pub changed: usize,
    pub loader: Option<LoaderState>,
    pub update: Option<&'a str>,
    pub game_changed: bool,
}

pub fn installed(state: Option<&Card>) -> Option<Installed<'_>> {
    match state? {
        Card::Mod(ModState::Installed {
            version,
            missing,
            changed,
            loader,
            update,
        }) => Some(Installed {
            recorded: false,
            version: version.as_deref(),
            missing: *missing,
            changed: *changed,
            loader: Some(*loader),
            update: update.as_deref(),
            game_changed: false,
        }),
        Card::Recorded(r) => Some(Installed {
            recorded: true,
            version: Some(&r.version),
            missing: r.missing,
            changed: r.changed,
            loader: r.loader,
            update: None,
            game_changed: r.game_changed,
        }),
        _ => None,
    }
}

impl Installed<'_> {
    pub fn damage(&self) -> String {
        let mut parts = Vec::new();
        if self.missing > 0 {
            parts.push(format!("{} missing", count(self.missing, "file")));
        }
        if self.changed > 0 {
            parts.push(format!("{} changed", count(self.changed, "file")));
        }
        match self.loader {
            Some(LoaderState::Undone) => parts.push("loader removed".into()),
            Some(LoaderState::Missing) => parts.push("loader missing".into()),
            Some(LoaderState::Unknown) => parts.push("loader unknown".into()),
            _ => {}
        }
        parts.join(" · ")
    }
}

pub fn others(others: &OtherMods, names: bool) -> String {
    let named = |list: &[String], word: &str| {
        let n = count(list.len(), word);
        if !names {
            return n;
        }
        let more = if list.len() > 3 { ", …" } else { "" };
        format!("{n} ({}{more})", list[..list.len().min(3)].join(", "))
    };
    let mut parts = Vec::new();
    match others.loader {
        Some(ForeignLoader::ModManager) => parts.push("ME3Tweaks Mod Manager's loader".to_string()),
        Some(ForeignLoader::Other) => parts.push("another ASI loader".to_string()),
        None => {}
    }
    if !others.asi.is_empty() {
        parts.push(named(&others.asi, "ASI plugin"));
    }
    if !others.dlc.is_empty() {
        parts.push(named(&others.dlc, "DLC mod"));
    }
    list(&parts)
}

pub fn others_for(entry: &LibraryEntry, action: Action) -> Option<&OtherMods> {
    match action {
        Action::Uninstall => None,
        Action::Install => entry.others.as_ref(),
        _ => entry.new_others.as_ref(),
    }
}

pub fn card(entry: &LibraryEntry, checking: bool) -> View {
    let view = |tag, line| View {
        tag,
        description: None,
        line,
        action: None,
    };
    let text = |t: &str| vec![Bit::Text(t.into())];
    let main = |style, icon, label: &str, what| {
        Some(Main {
            style,
            icon,
            label: label.into(),
            what,
            on: true,
        })
    };
    if let Some(Card::GameNotFound { looked_in }) = &entry.state {
        return View {
            tag: (Kind::Neutral, "Game not found"),
            description: Some(format!(
                "We couldn't find {} on this PC. If it's installed somewhere else, show us the folder.",
                entry.game_title
            )),
            line: vec![Bit::Text(format!("Looked in {}", list(looked_in)))],
            action: main(Style::Ghost, Some("folder"), "Find my game", What::Games),
        };
    }
    let there = installed(entry.state.as_ref());
    let recorded = there.as_ref().is_some_and(|i| i.recorded);
    let latest = match &entry.latest {
        Some(latest) => Some(latest),
        None if recorded => None,
        None => {
            return match &entry.check {
                Check::NotChecked if checking => {
                    view((Kind::Neutral, "Not checked yet"), text("Checking for updates…"))
                }
                Check::NotChecked => view(
                    (Kind::Neutral, "Not checked yet"),
                    text("Updates aren't checked automatically (Settings)."),
                ),
                Check::Failed(e) if e.offline => view(
                    (Kind::Neutral, "Couldn't check"),
                    text("You're offline, so we couldn't check for updates."),
                ),
                Check::Failed(_) => view(
                    (Kind::Neutral, "Couldn't check"),
                    text("We couldn't check for updates."),
                ),
                Check::NoSource => view(
                    (Kind::Neutral, "Not checked yet"),
                    text("Nowhere to check for updates (Settings › Private builds)."),
                ),
                Check::Done if entry.tests_hidden => view(
                    (Kind::Neutral, "No release yet"),
                    text("Only test builds so far: turn on Test builds in Settings to see them."),
                ),
                Check::Done => view(
                    (Kind::Neutral, "No release yet"),
                    text("There's nothing to install yet."),
                ),
            };
        }
    };
    let Some(there) = there else {
        if matches!(entry.state, Some(Card::Mod(ModState::NotSupported))) {
            let patched = match &entry.game_version {
                Some(version) => format!("The game was patched to {version}."),
                None => "Your game's version isn't supported yet.".into(),
            };
            return View {
                tag: (Kind::Danger, "Game version not supported yet"),
                description: Some(format!(
                    "{patched} We're updating the mod to match; the update shows up here when it's ready."
                )),
                line: Vec::new(),
                action: main(Style::Link, None, "Why is that?", What::Games),
            };
        }
        let mut line = Vec::new();
        if let Some(latest) = latest {
            line = vec![
                Bit::Text("Latest".into()),
                Bit::Mono(format!("v{}", latest.version)),
                Bit::Dot,
                Bit::Mono(size(latest.size)),
            ];
        }
        return View {
            tag: (Kind::Neutral, "Not installed"),
            description: None,
            line,
            action: main(Style::Primary, Some("download"), "Install", What::Act(Action::Install)),
        };
    };
    let version = || match there.version {
        Some(v) => vec![Bit::Text("Installed".into()), Bit::Mono(format!("v{v}"))],
        None => text("Installed version unknown"),
    };
    let could_check = matches!(entry.check, Check::NotChecked | Check::Failed(_));
    if recorded && there.game_changed {
        let known = match entry.check {
            Check::NotChecked | Check::Failed(_) => "We'll know once we've checked for updates.",
            Check::Done => "There's no release for this version yet.",
            Check::NoSource => "Set up where to check for updates in Settings › Private builds.",
        };
        return View {
            tag: (Kind::Danger, "Game updated since"),
            description: Some(format!(
                "{} changed since we installed {}, so the mod may not work with it. {known}",
                entry.game_title, entry.name
            )),
            line: version(),
            action: None,
        };
    }
    let broken = there.damage();
    if !broken.is_empty() {
        let can_repair = !recorded || could_check;
        let mut line = version();
        line.extend([Bit::Dot, Bit::Text(broken)]);
        let tag = (Kind::Warn, "Needs repair");
        let none = "There's no release to repair it with right now; you can uninstall it in Details.";
        let or = |fix: &str| if can_repair { fix.to_string() } else { none.to_string() };
        if there.loader == Some(LoaderState::Unknown) {
            let then = if can_repair { ", then come back to Repair" } else { "" };
            let manager = entry
                .others
                .as_ref()
                .is_some_and(|o| o.loader == Some(ForeignLoader::ModManager));
            let description = if manager {
                format!(
                    "ME3Tweaks Mod Manager set up the loader here, and a file check undid it, so Repair can't put it \
                     right. Set it up again in Mod Manager, or restore your game from its backup{then}."
                )
            } else {
                format!(
                    "The loader in your game isn't set up in a way we can repair. First {}{then}.",
                    store_fix(entry)
                )
            };
            return View {
                tag,
                description: Some(description),
                line,
                action: None,
            };
        }
        let description = if there.version.is_none() {
            "These files don't match any of our releases, maybe a build of your own. Repair puts the latest release in."
                .to_string()
        } else if there.loader == Some(LoaderState::Missing) {
            format!(
                "The mod's loader is missing; an antivirus may have taken it. {}",
                or(
                    "Repair puts it back in a few seconds; if it keeps going missing, add the game's folder to your \
                    antivirus's exceptions."
                )
            )
        } else if there.loader == Some(LoaderState::Undone) {
            let check = match entry.install.as_ref().map(|i| i.store) {
                Some(Store::Steam) => "A Steam “verify files”",
                Some(Store::EaApp) => "An EA app repair",
                _ => "A file check",
            };
            format!(
                "{check} put some original game files back, so part of the mod is gone. {}",
                or("That's normal after a file check; Repair puts it back in a few seconds.")
            )
        } else {
            format!(
                "Some of the mod's files are missing or changed. {}",
                or("Repair puts them back in a few seconds.")
            )
        };
        let action = main(Style::Primary, Some("repair"), "Repair", What::Act(Action::Repair));
        return View {
            tag,
            description: Some(description),
            line,
            action: action.filter(|_| can_repair),
        };
    }
    let now = there.version.unwrap_or("?").to_string();
    if let Some(update) = there.update {
        return View {
            tag: (Kind::Info, "Update available"),
            description: None,
            line: vec![
                Bit::Mono(format!("v{now} → v{update}")),
                Bit::Dot,
                Bit::Text(format!("Your friends need v{update} too.")),
            ],
            action: main(Style::Primary, Some("download"), "Update", What::Act(Action::Update)),
        };
    }
    let mut line = vec![Bit::Verified(now)];
    if recorded {
        let why = match entry.check {
            Check::NotChecked => "Not checked for updates yet",
            Check::Failed(_) => "Couldn't check for updates",
            Check::NoSource => "Nowhere to check for updates (Settings › Private builds)",
            Check::Done => "No release found",
        };
        line.extend([Bit::Dot, Bit::Text(why.into())]);
    }
    let up_to_date = !recorded && matches!(entry.check, Check::Done);
    view((Kind::Ok, if up_to_date { "Up to date" } else { "Installed" }), line)
}

pub fn shown(entry: &LibraryEntry, checking: bool) -> View {
    let mut view = card(entry, checking);
    let Some(Main {
        what: What::Act(action),
        on,
        ..
    }) = &mut view.action
    else {
        return view;
    };
    if entry.running {
        *on = false;
        let close = Bit::Text("Close the game to install or update.".into());
        view.line = match action {
            Action::Update => vec![view.line[0].clone(), Bit::Dot, close],
            _ => vec![close],
        };
        view.tag = (Kind::Neutral, "Game is running");
    }
    view
}

pub fn also(entry: &LibraryEntry) -> Vec<Bit> {
    let mut bits = Vec::new();
    if entry.others.is_some() && !matches!(entry.state, None | Some(Card::GameNotFound { .. })) {
        bits.push(Bit::Text("Other mods found".into()));
    }
    let titles = |state| {
        entry
            .games
            .iter()
            .filter(move |g| g.state == state)
            .map(|g| g.title)
            .collect::<Vec<_>>()
    };
    let patched = titles(PartState::NotSupported);
    if !patched.is_empty() && !titles(PartState::Supported).is_empty() {
        bits.push(Bit::Warn(format!("{}: version not supported yet", list(&patched))));
    }
    bits
}

pub fn aim(entry: &LibraryEntry, action: Action) -> Option<String> {
    if card(entry, false).action?.what != What::Act(action) {
        return None;
    }
    let version = match action {
        Action::Repair => installed(entry.state.as_ref()).and_then(|i| i.version.map(String::from)),
        _ => entry.latest.as_ref().map(|l| l.version.clone()),
    };
    Some(format!("{version:?} {:?}", entry.install.as_ref().map(|i| &i.path)))
}

pub fn failure(reason: &str) -> String {
    const CONNECTION: [&str; 4] = ["can't reach GitHub", "stopped answering", "file server", "broke off"];
    if reason.contains("doesn't match its checksum") {
        "The download didn't match our checksums, so nothing was installed. Your game and your saves are exactly as they \
         were. This usually means the download was cut off. Try again; if it keeps happening, send us the logs and we'll \
         take a look."
            .into()
    } else if CONNECTION.iter().any(|c| reason.contains(c)) {
        "We couldn't finish the download. Check your connection and try again.".into()
    } else {
        sentence(reason)
    }
}

pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        while let Some((most, _)) = rest.char_indices().nth(columns) {
            let indent = rest.len() - rest.trim_start().len();
            let next = rest[most..].chars().next().map_or(0, char::len_utf8);
            let at = rest[..most + next].rfind(' ').filter(|at| *at > indent).unwrap_or(most);
            out.push(rest[..at].to_string());
            rest = rest[at..].trim_start();
        }
        out.push(rest.to_string());
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Heading(Vec<Span>),
    Item(Vec<Span>),
    Paragraph(Vec<Span>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text(String),
    Code(String),
    Bold(String),
}

pub fn notes(text: &str) -> Vec<Note> {
    let mut out: Vec<Note> = Vec::new();
    let mut open: Option<String> = None;
    for line in text.lines().map(str::trim).chain([""]) {
        let heading = line.trim_start_matches('#');
        let level = line.len() - heading.len();
        let item = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
        let is_heading = (1..=6).contains(&level) && heading.starts_with(' ');
        if !line.is_empty() && !is_heading && item.is_none() {
            open = Some(open.map_or_else(|| line.to_string(), |o| o + " " + line));
            continue;
        }
        if let Some(paragraph) = open.take() {
            out.push(Note::Paragraph(spans(&paragraph)));
        }
        if is_heading {
            out.push(Note::Heading(spans(heading.trim())));
        } else if let Some(item) = item {
            out.push(Note::Item(spans(item.trim())));
        }
    }
    out
}

fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let found = [("`", false), ("**", true)].into_iter().find_map(|(mark, bold)| {
            let inner = rest.strip_prefix(mark)?;
            let end = inner.find(mark).filter(|end| *end > 0)?;
            Some((inner[..end].to_string(), bold, &inner[end + mark.len()..]))
        });
        if let Some((inner, bold, after)) = found {
            if !plain.is_empty() {
                out.push(Span::Text(std::mem::take(&mut plain)));
            }
            out.push(if bold { Span::Bold(inner) } else { Span::Code(inner) });
            rest = after;
        } else {
            let c = rest.chars().next().unwrap_or_default();
            plain.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    if !plain.is_empty() {
        out.push(Span::Text(plain));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::Install;
    use crate::library::{GamePart, Release};
    use crate::manifest::Channel;
    use crate::source::CheckError;
    use crate::state::Recorded;

    fn entry(state: Option<Card>, latest: Option<&str>, check: Check) -> LibraryEntry {
        LibraryEntry {
            id: "me-coop",
            name: "ME-Coop",
            game: "Mass Effect Legendary Edition",
            game_title: "Mass Effect Legendary Edition",
            description: "",
            about: "",
            disclaimer: "",
            check,
            last_checked: None,
            latest: latest.map(|v| Release {
                version: v.into(),
                channel: Channel::Stable,
                released: "2026-12-27".into(),
                size: 48_300_000,
            }),
            install: Some(Install {
                store: Store::Steam,
                path: "/game".into(),
                prefix: None,
            }),
            game_version: Some("2.0.0.48602".into()),
            games: Vec::new(),
            state,
            others: None,
            new_others: None,
            running: false,
            next: String::new(),
            saves: false,
            tests_hidden: false,
        }
    }

    fn there(missing: usize, loader: LoaderState, update: Option<&str>) -> Option<Card> {
        Some(Card::Mod(ModState::Installed {
            version: Some("1.0.1".into()),
            missing,
            changed: 0,
            loader,
            update: update.map(String::from),
        }))
    }

    fn recorded(missing: usize, game_changed: bool) -> Option<Card> {
        let version = "1.0.1".into();
        Some(Card::Recorded(Recorded {
            version,
            missing,
            changed: 0,
            loader: None,
            game_changed,
        }))
    }

    fn failed(offline: bool) -> Check {
        Check::Failed(CheckError {
            offline,
            reason: "no".into(),
        })
    }

    fn action(view: &View) -> Option<What> {
        view.action.as_ref().map(|a| a.what)
    }

    #[test]
    fn a_card_in_every_state() {
        use LoaderState::{Missing, Ok as Fine, Undone, Unknown};
        let not_installed = || Some(Card::Mod(ModState::NotInstalled));
        let looked = Some(Card::GameNotFound {
            looked_in: &["Steam", "the EA app"],
        });
        let act = |a| Some(What::Act(a));
        let v = Some("1.0.2");
        let cases = [
            (looked, None, Check::NotChecked, "Game not found", Some(What::Games)),
            (not_installed(), None, Check::NotChecked, "Not checked yet", None),
            (not_installed(), None, failed(true), "Couldn't check", None),
            (not_installed(), None, Check::NoSource, "Not checked yet", None),
            (not_installed(), None, Check::Done, "No release yet", None),
            (not_installed(), v, Check::Done, "Not installed", act(Action::Install)),
            (
                Some(Card::Mod(ModState::NotSupported)),
                v,
                Check::Done,
                "Game version not supported yet",
                Some(What::Games),
            ),
            (there(0, Fine, None), v, Check::Done, "Up to date", None),
            (there(0, Fine, None), v, failed(true), "Installed", None),
            (
                there(0, Fine, v),
                v,
                Check::Done,
                "Update available",
                act(Action::Update),
            ),
            (there(2, Fine, v), v, Check::Done, "Needs repair", act(Action::Repair)),
            (
                there(0, Undone, None),
                v,
                Check::Done,
                "Needs repair",
                act(Action::Repair),
            ),
            (
                there(0, Missing, None),
                v,
                Check::Done,
                "Needs repair",
                act(Action::Repair),
            ),
            (there(0, Unknown, None), v, Check::Done, "Needs repair", None),
            (recorded(0, false), None, failed(true), "Installed", None),
            (recorded(0, true), None, failed(true), "Game updated since", None),
            (
                recorded(1, false),
                None,
                failed(true),
                "Needs repair",
                act(Action::Repair),
            ),
            (recorded(1, false), None, Check::Done, "Needs repair", None),
        ];
        for (state, latest, check, tag, what) in cases {
            let entry = entry(state, latest, check);
            let view = card(&entry, false);
            assert_eq!(
                (view.tag.1, action(&view)),
                (tag, what),
                "{:?} {:?}",
                entry.state,
                entry.check
            );
        }
        let checking = card(&entry(not_installed(), None, Check::NotChecked), true);
        assert_eq!(checking.line, [Bit::Text("Checking for updates…".into())]);
    }

    #[test]
    fn while_the_game_runs_nothing_changes_its_files() {
        let mut e = entry(there(0, LoaderState::Ok, Some("1.0.2")), Some("1.0.2"), Check::Done);
        e.running = true;
        let view = shown(&e, false);
        assert_eq!(view.tag.1, "Game is running");
        assert_eq!(view.line[0], Bit::Mono("v1.0.1 → v1.0.2".into()));
        assert!(!view.action.unwrap().on);
        let mut e = entry(there(0, LoaderState::Ok, None), Some("1.0.1"), Check::Done);
        e.running = true;
        assert_eq!(shown(&e, false).tag.1, "Up to date");
    }

    #[test]
    fn an_action_aims_at_what_the_card_showed() {
        let e = entry(there(0, LoaderState::Ok, Some("1.0.2")), Some("1.0.2"), Check::Done);
        let newer = entry(there(0, LoaderState::Ok, Some("1.0.3")), Some("1.0.3"), Check::Done);
        assert_eq!(aim(&e, Action::Update), aim(&e.clone(), Action::Update));
        assert_ne!(aim(&e, Action::Update), aim(&newer, Action::Update));
        assert_eq!(aim(&e, Action::Repair), None);
    }

    #[test]
    fn what_a_card_adds() {
        let mut e = entry(there(0, LoaderState::Ok, None), Some("1.0.1"), Check::Done);
        e.others = Some(OtherMods {
            loader: Some(ForeignLoader::ModManager),
            asi: ["A.asi", "B.asi", "C.asi", "D.asi"].map(String::from).to_vec(),
            dlc: vec!["DLC_MOD_X".into()],
            blocked: false,
        });
        let o = e.others.as_ref().unwrap();
        assert_eq!(
            others(o, true),
            "ME3Tweaks Mod Manager's loader, 4 ASI plugins (A.asi, B.asi, C.asi, …) and 1 DLC mod (DLC_MOD_X)"
        );
        assert_eq!(
            others(o, false),
            "ME3Tweaks Mod Manager's loader, 4 ASI plugins and 1 DLC mod"
        );
        assert!(others_for(&e, Action::Install).is_some() && others_for(&e, Action::Update).is_none());
        let part = |title, state| GamePart { title, state };
        e.games = vec![
            part("Mass Effect 1", PartState::Supported),
            part("Mass Effect 2", PartState::NotSupported),
        ];
        assert_eq!(
            also(&e),
            [
                Bit::Text("Other mods found".into()),
                Bit::Warn("Mass Effect 2: version not supported yet".into())
            ]
        );
    }

    #[test]
    fn sizes_dates_and_lists() {
        assert_eq!([size(54), size(2_400), size(48_300_000)], ["54 B", "2 KB", "48.3 MB"]);
        assert_eq!(date("2026-10-06"), "6 Oct 2026");
        assert_eq!(date("soon"), "soon");
        let d = |m, d| jiff::civil::date(2026, m, d);
        assert_eq!(day(d(12, 31), d(12, 31)), "earlier today");
        assert_eq!(day(d(11, 30), d(12, 1)), "yesterday");
        assert_eq!(day(d(10, 26), d(12, 31)), "on 26 Oct 2026");
        assert_eq!(list(&["A", "B", "C"]), "A, B and C");
        assert_eq!(sentence("the game wasn't found"), "The game wasn't found.");
        assert_eq!(sentence("Really?"), "Really?");
    }

    #[test]
    fn long_lines_wrap() {
        assert_eq!(wrap("  one two three\n\nfour", 9), ["  one two", "three", "", "four"]);
        assert_eq!(wrap("ääääääää", 3), ["äää", "äää", "ää"]);
    }

    #[test]
    fn release_notes() {
        let text = |t: &str| Span::Text(t.into());
        assert_eq!(
            notes("## New\n\n- **Faster** start\n- `a.log` and 2 * 3\n\nOne line\nand the next\n#no heading"),
            [
                Note::Heading(vec![text("New")]),
                Note::Item(vec![Span::Bold("Faster".into()), text(" start")]),
                Note::Item(vec![Span::Code("a.log".into()), text(" and 2 * 3")]),
                Note::Paragraph(vec![text("One line and the next #no heading")]),
            ]
        );
        assert_eq!(spans("an ` and ** alone"), [text("an ` and ** alone")]);
        assert!(notes("").is_empty());
    }
}
