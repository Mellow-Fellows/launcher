// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::Instant;

use crate::launcher::Launcher;
use serde::Serialize;

use crate::catalog::{CATALOG, CatalogEntry};
use crate::games::{self, Install};
use crate::github::GitHub;
use crate::install;
use crate::manifest::{Channel, Manifest, part_folder};
use crate::record::{InstallRecord, Records};
use crate::settings::{self, Settings};
use crate::source::{CheckError, Failing, Fetched, LocalDir, Origin, ReleaseSource, Want};
use crate::state::{self, ModState, PartState};

#[derive(Clone)]
pub struct ModReleases {
    pub list: Option<ReleaseList>,
    pub check: Check,
}

#[derive(Clone)]
pub struct ReleaseList {
    pub releases: Arc<Vec<Manifest>>,
    pub source: Option<Arc<dyn ReleaseSource>>,
    pub origin: Origin,
    pub checked: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Check {
    NotChecked,
    NoSource,
    Done,
    Failed(CheckError),
}

pub struct Sources {
    dir: PathBuf,
    mods: Mutex<HashMap<&'static str, (u64, ModReleases)>>,
    checks: std::sync::atomic::AtomicU64,
    offline: std::sync::atomic::AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    No,
    Check,
    Quietly,
    Anew,
}

impl Sources {
    pub fn new(dir: PathBuf) -> Sources {
        Sources {
            dir,
            mods: Mutex::new(HashMap::new()),
            checks: std::sync::atomic::AtomicU64::new(0),
            offline: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub fn offline(&self) -> bool {
        self.offline.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn releases(&self, entry: &'static CatalogEntry, settings: &Settings, ask: Ask) -> ModReleases {
        self.releases_from(entry, || source_for(entry, settings), ask)
    }

    fn releases_from(
        &self,
        entry: &'static CatalogEntry,
        source_for: impl FnOnce() -> Option<Arc<dyn ReleaseSource>>,
        ask: Ask,
    ) -> ModReleases {
        let mods = || self.mods.lock().unwrap_or_else(|e| e.into_inner());
        if ask == Ask::No {
            if let Some((_, known)) = mods().get(entry.id) {
                return known.clone();
            }
            let first = match source_for() {
                None => ModReleases {
                    list: None,
                    check: Check::NoSource,
                },
                Some(source) => ModReleases {
                    list: self.kept(entry, &source.origin()),
                    check: Check::NotChecked,
                },
            };
            return mods().entry(entry.id).or_insert((0, first)).1.clone();
        }
        let seq = self.checks.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let Some(source) = source_for() else {
            log!("{}: no release source", entry.id);
            let none = ModReleases {
                list: None,
                check: Check::NoSource,
            };
            mods().insert(entry.id, (seq, none.clone()));
            return none;
        };
        let origin = source.origin();
        match &origin {
            Origin::GitHub { repo, private: false } => log!("{}: checking GitHub {repo}", entry.id),
            Origin::GitHub { repo, private: true } => {
                log!("{}: checking the private GitHub repository {repo}", entry.id)
            }
            Origin::Folder(dir) => log!("{}: checking the folder {}", entry.id, dir.display()),
        }
        let installed = match Records::load(self.dir.join("installs.json")) {
            Ok(records) => records.versions(entry.id),
            Err(e) => {
                log!("{}: the install records can't be read: {e}", entry.id);
                Vec::new()
            }
        };
        let want = Want {
            installed,
            ..Want::of(entry)
        };
        let known = crate::kept::known(&self.dir, entry.id, &origin);
        let answer = outcome(entry.id, source.releases(&want, &known));
        let offline = matches!(&answer, Err(e) if e.offline);
        self.offline.store(offline, std::sync::atomic::Ordering::SeqCst);
        if offline
            && ask == Ask::Quietly
            && let Some((_, known)) = mods().get(entry.id)
        {
            log!("{}: offline, so it stays as last checked", entry.id);
            return known.clone();
        }
        let result = match answer {
            Ok(fetched) => {
                let checked = crate::log::unix_now();
                let mut mods = mods();
                if let Some((later, newer)) = mods.get(entry.id).filter(|(by, _)| *by > seq) {
                    log!("{}: check {seq} finished after check {later}; not used", entry.id);
                    return newer.clone();
                }
                let kept = crate::kept::save(&self.dir, entry.id, &origin, checked, &fetched.found, &fetched.rejected);
                if let Err(e) = kept {
                    log!("{}: couldn't keep the releases: {e}", entry.id);
                }
                let found = fetched.found;
                let result = ModReleases {
                    list: Some(ReleaseList {
                        releases: Arc::new(found.into_iter().map(|f| f.manifest).collect()),
                        source: Some(source),
                        origin,
                        checked,
                    }),
                    check: Check::Done,
                };
                mods.insert(entry.id, (seq, result.clone()));
                return result;
            }
            Err(e) => {
                log!(
                    "{}: the release check failed (offline: {}): {}",
                    entry.id,
                    e.offline,
                    e.reason
                );
                let session = mods()
                    .get(entry.id)
                    .and_then(|(_, m)| m.list.clone())
                    .filter(|l| l.origin.same(&origin));
                let list = session.or_else(|| self.kept(entry, &origin));
                match &list {
                    Some(l) => log!(
                        "{}: keeping the {} releases checked {}",
                        entry.id,
                        l.releases.len(),
                        crate::log::stamp(l.checked)
                    ),
                    None => log!("{}: no releases to keep", entry.id),
                }
                ModReleases {
                    list,
                    check: Check::Failed(e),
                }
            }
        };
        let mut mods = mods();
        if let Some((later, newer)) = mods.get(entry.id).filter(|(by, _)| *by > seq) {
            log!("{}: check {seq} finished after check {later}; not used", entry.id);
            return newer.clone();
        }
        mods.insert(entry.id, (seq, result.clone()));
        result
    }

    fn kept(&self, entry: &'static CatalogEntry, origin: &Origin) -> Option<ReleaseList> {
        let (found, checked) = crate::kept::load(&self.dir, &Want::of(entry), origin)?;
        log!(
            "{}: {} releases kept from {}",
            entry.id,
            found.len(),
            crate::log::stamp(checked)
        );
        Some(ReleaseList {
            releases: Arc::new(found.into_iter().map(|f| f.manifest).collect()),
            source: None,
            origin: origin.clone(),
            checked,
        })
    }
}

fn outcome(mod_id: &str, fetched: Result<Fetched, CheckError>) -> Result<Fetched, CheckError> {
    let fetched = fetched?;
    if fetched.found.is_empty() && fetched.others > 0 && fetched.foreign == fetched.skipped {
        log!(
            "{mod_id}: no releases, {} of other mods ({} by their manifest)",
            fetched.others + fetched.foreign,
            fetched.foreign
        );
        if fetched.cut_off {
            return Err(
                "the repository's newest releases are all other mods': this one's are further back than the launcher \
                 reads. Let us know"
                    .to_string()
                    .into(),
            );
        }
        return Ok(fetched);
    }
    if fetched.found.is_empty() && fetched.skipped > 0 {
        log!("{mod_id}: not one release could be read ({} skipped)", fetched.skipped);
        if fetched.foreign == fetched.skipped {
            return Err(
                "the repository has no releases of this mod: check it (Settings › Private builds)"
                    .to_string()
                    .into(),
            );
        }
        return Err(format!(
            "none of the {} releases could be read: a newer launcher may be needed",
            fetched.skipped
        )
        .into());
    }
    log!(
        "{mod_id}: {} releases, {} skipped",
        fetched.found.len(),
        fetched.skipped
    );
    Ok(fetched)
}

pub fn offline_for_testing() -> bool {
    cfg!(debug_assertions)
        && std::env::var_os("MF_OFFLINE").is_some_and(|v| v == "1" || std::path::Path::new(&v).exists())
}

fn source_for(entry: &CatalogEntry, settings: &Settings) -> Option<Arc<dyn ReleaseSource>> {
    let source = online_source(entry, settings)?;
    if offline_for_testing() {
        return Some(Arc::new(Failing {
            origin: source.origin(),
            error: CheckError {
                offline: true,
                reason: "can't reach GitHub: are you online? (MF_OFFLINE)".into(),
            },
        }));
    }
    Some(source)
}

fn online_source(entry: &CatalogEntry, settings: &Settings) -> Option<Arc<dyn ReleaseSource>> {
    if cfg!(debug_assertions)
        && let Some(dir) = std::env::var_os("MF_RELEASES_DIR")
    {
        return Some(Arc::new(LocalDir::new(PathBuf::from(dir))));
    }
    if let Some(repo) = settings.private_repos.get(entry.id).filter(|r| settings::is_repo(r)) {
        match settings::token() {
            Ok(Some(token)) => return Some(Arc::new(GitHub::new(repo, Some(token)))),
            Ok(None) => {}
            Err(e) => {
                return Some(Arc::new(Failing {
                    origin: Origin::GitHub {
                        repo: repo.clone(),
                        private: true,
                    },
                    error: CheckError::from(format!(
                        "the token couldn't be read from your system's credential store ({e}): unlock it, or save \
                         the token again (Settings › Private builds)"
                    )),
                }));
            }
        }
    }
    entry
        .repo
        .map(|repo| Arc::new(GitHub::new(repo, None)) as Arc<dyn ReleaseSource>)
}

pub fn latest(releases: &[Manifest], test_builds: bool) -> Option<&Manifest> {
    releases.iter().find(|m| test_builds || m.channel == Channel::Stable)
}

pub struct Current {
    pub releases: ModReleases,
    pub latest: Option<Manifest>,
    pub install: Option<Install>,
    pub record: Option<InstallRecord>,
    pub records_error: Option<String>,
    pub others: Option<state::OtherMods>,
    pub new_others: Option<state::OtherMods>,
    pub parts: Vec<(String, PartState)>,
    pub running: bool,
    pub state: Option<Card>,
    pub tests_hidden: bool,
}

pub fn current(sources: &Sources, settings: &Settings, entry: &'static CatalogEntry, ask: Ask) -> Current {
    let releases = sources.releases(entry, settings, ask);
    let list = releases.list.as_ref().map(|l| l.releases.clone());
    let test_builds = settings.test_builds_for(entry.id);
    let latest = list.as_ref().and_then(|r| latest(r, test_builds).cloned());
    let tests_hidden = latest.is_none() && list.as_ref().is_some_and(|r| !r.is_empty());
    let (records, records_error) = match Records::load(sources.dir.join("installs.json")) {
        Ok(records) => (Some(records), None),
        Err(e) => {
            log!("{}: the install records can't be read: {e}", entry.id);
            (None, Some(e))
        }
    };
    let record_at = |path: &Path| records.as_ref().and_then(|r| r.get(path, entry.id)).cloned();
    let installs = games::find(entry.game_id, &settings.folders);
    let found = !installs.is_empty();
    let picked = settings.picked.get(entry.game_id);
    let install = pick_install(installs, latest.as_ref(), picked, |path| record_at(path).is_some());
    let record = install.as_ref().and_then(|i| record_at(&i.path));
    let state = match (&install, &latest, &record) {
        _ if !found => Some(Card::GameNotFound {
            looked_in: games::searched(),
        }),
        (Some(install), Some(latest), _) => Some(Card::Mod(state::read(
            &install.path,
            list.as_deref().map_or(&[], Vec::as_slice),
            latest,
            record.as_ref(),
        ))),
        (Some(install), None, Some(record)) => Some(Card::Recorded(state::from_record(&install.path, record))),
        _ => None,
    };
    let running = install
        .as_ref()
        .is_some_and(|i| touches_running(entry.game_id, &i.path, latest.as_ref(), record.as_ref()));
    let parts = match (&install, &latest) {
        (Some(install), Some(latest)) => state::parts(&install.path, latest)
            .into_iter()
            .map(|(part, state)| (part.part.clone(), state))
            .collect(),
        _ => Vec::new(),
    };
    let others = match (&install, &latest) {
        (Some(install), Some(latest)) => Some(state::other_mods(&install.path, latest, record.as_ref())),
        _ => None,
    };
    let new_others = match (&install, &latest) {
        (Some(install), Some(latest)) => Some(state::other_mods_in_new_parts(&install.path, latest, record.as_ref())),
        _ => None,
    };
    Current {
        releases,
        latest,
        install,
        record,
        records_error,
        others: others.filter(state::OtherMods::any),
        new_others: new_others.filter(state::OtherMods::any),
        parts,
        running,
        state,
        tests_hidden,
    }
}

pub fn touches_running(game: &str, install: &Path, release: Option<&Manifest>, record: Option<&InstallRecord>) -> bool {
    let running = games::running(game, install);
    touches(&running, release, record)
}

fn touches(running: &[&str], release: Option<&Manifest>, record: Option<&InstallRecord>) -> bool {
    running.iter().any(|part| {
        let folder = format!("Game/{part}");
        let mut parts = release.into_iter().flat_map(|r| &r.parts);
        let mut files = record.into_iter().flat_map(|r| &r.files);
        parts.any(|p| p.part == *part) || files.any(|f| part_folder(&f.path) == folder)
    })
}

pub fn pick_install(
    mut installs: Vec<Install>,
    latest: Option<&Manifest>,
    picked: Option<&PathBuf>,
    recorded: impl Fn(&Path) -> bool,
) -> Option<Install> {
    let supported = |i: &Install| latest.is_some_and(|l| !state::supported(&i.path, l).is_empty());
    let pick = picked
        .and_then(|p| installs.iter().position(|i| games::same_folder(&i.path, p)))
        .or_else(|| installs.iter().position(|i| supported(i) && recorded(&i.path)))
        .or_else(|| installs.iter().position(supported))
        .or_else(|| installs.iter().position(|i| recorded(&i.path)))
        .unwrap_or(0);
    (!installs.is_empty()).then(|| installs.swap_remove(pick))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub game: &'static str,
    pub game_title: &'static str,
    pub description: &'static str,
    pub about: &'static str,
    pub disclaimer: &'static str,
    pub check: Check,
    pub last_checked: Option<u64>,
    pub latest: Option<Release>,
    pub install: Option<Install>,
    pub game_version: Option<String>,
    pub games: Vec<GamePart>,
    pub state: Option<Card>,
    pub others: Option<state::OtherMods>,
    pub new_others: Option<state::OtherMods>,
    pub running: bool,
    pub next: String,
    pub saves: bool,
    pub tests_hidden: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamePart {
    pub title: &'static str,
    pub state: PartState,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Card {
    GameNotFound {
        looked_in: &'static [&'static str],
    },
    Recorded(state::Recorded),
    #[serde(untagged)]
    Mod(ModState),
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    pub channel: Channel,
    pub released: String,
    pub size: u64,
}

impl Release {
    fn of(m: &Manifest, install: Option<&Install>) -> Release {
        let here: u64 = install.map_or(0, |i| state::supported(&i.path, m).iter().map(|s| s.part.size()).sum());
        Release {
            version: m.version.to_string(),
            channel: m.channel,
            released: m.released.clone(),
            size: match here {
                0 => m.parts.iter().map(crate::manifest::Part::size).sum(),
                size => size,
            },
        }
    }
}

static STARTED: OnceLock<Instant> = OnceLock::new();

pub fn started() {
    STARTED.get_or_init(Instant::now);
}

struct Timed {
    what: &'static str,
    from: Instant,
}

impl Timed {
    fn new(what: &'static str) -> Timed {
        Timed {
            what,
            from: Instant::now(),
        }
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        const SLOW_MS: u128 = 200;
        static FIRST: Once = Once::new();
        let (what, took) = (self.what, self.from.elapsed().as_millis());
        let mut logged = false;
        FIRST.call_once(|| {
            logged = true;
            let since = STARTED.get().map_or(0, |s| s.elapsed().as_millis());
            log!("{what}: read in {took} ms, {since} ms after the start");
        });
        if !logged && took >= SLOW_MS {
            log!("{what}: read in {took} ms");
        }
    }
}

pub fn library(app: &Launcher, ask: Ask) -> Vec<LibraryEntry> {
    let _time = Timed::new(if ask == Ask::No {
        "the Library"
    } else {
        "the Library, with a check"
    });
    let settings = app.settings.get();
    let sources = &app.sources;
    if ask == Ask::Anew {
        crate::seen::forget();
    }
    CATALOG
        .iter()
        .map(|entry| library_entry(entry, current(sources, &settings, entry, ask)))
        .collect()
}

fn library_entry(entry: &'static CatalogEntry, current: Current) -> LibraryEntry {
    let install = current.install.as_ref();
    let ModReleases { list, check } = current.releases;
    LibraryEntry {
        id: entry.id,
        name: entry.name,
        game: entry.game,
        game_title: entry.game_title,
        description: entry.description,
        about: entry.about,
        disclaimer: entry.disclaimer,
        last_checked: list.filter(|_| !matches!(check, Check::Done)).map(|l| l.checked),
        check,
        latest: current.latest.as_ref().map(|m| Release::of(m, install)),
        game_version: install.and_then(|i| game_version(entry.game_id, &i.path, &current.parts)),
        games: current
            .parts
            .iter()
            .map(|(part, state)| GamePart {
                title: games::title(entry.game_id, part),
                state: *state,
            })
            .collect(),
        next: entry.next.replace("{games}", &games_text(entry, &current.parts)),
        saves: install.is_some_and(|i| games::has_saves(entry.game_id, i)),
        install: current.install,
        state: current.state,
        others: current.others,
        new_others: current.new_others,
        running: current.running,
        tests_hidden: current.tests_hidden,
    }
}

fn game_version(game: &str, install: &Path, parts: &[(String, PartState)]) -> Option<String> {
    let of = |wanted: PartState| parts.iter().find(|(_, state)| *state == wanted);
    match of(PartState::Supported).or_else(|| of(PartState::NotSupported)) {
        Some((part, _)) => games::exe_version(game, part, install),
        None if !parts.is_empty() => None,
        None => games::versions(game, install).into_iter().next().map(|(_, v)| v),
    }
}

fn games_text(entry: &CatalogEntry, parts: &[(String, PartState)]) -> String {
    let here = parts.iter().filter(|(_, state)| *state == PartState::Supported);
    let titles: Vec<&str> = here.map(|(part, _)| games::title(entry.game_id, part)).collect();
    match titles.as_slice() {
        [] => entry.game_title.into(),
        [one] => (*one).into(),
        [first @ .., last] => format!("{} or {last}", first.join(", ")),
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub entry: LibraryEntry,
    pub notes: Vec<Notes>,
    pub files: Vec<FileInfo>,
    pub loaders: Vec<LoaderInfo>,
    pub commit: Option<String>,
    pub source: Option<String>,
    pub game_build: Option<String>,
    pub saves: Option<String>,
    pub restores_loader: Restores,
    pub recorded: Option<String>,
    pub loader_gone: bool,
}

#[derive(Copy, PartialEq, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Restores {
    None,
    Some,
    All,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notes {
    pub version: String,
    pub channel: Channel,
    pub released: String,
    pub notes: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderInfo {
    pub name: String,
    pub version: String,
    pub path: String,
    pub original: String,
    pub sha256: String,
    pub will_install: bool,
}

pub fn details(app: &Launcher, mod_id: String) -> Result<Details, String> {
    let _time = Timed::new("Mod details");
    let entry = CATALOG.iter().find(|e| e.id == mod_id).ok_or("no such mod")?;
    let settings = app.settings.get();
    let current = current(&app.sources, &settings, entry, Ask::No);
    let releases = current.releases.list.as_ref().map(|l| l.releases.clone());
    let latest = current.latest.clone();
    let install = current.install.clone();
    let listed = releases.clone().unwrap_or_default();
    let mut details = Details {
        saves: install
            .as_ref()
            .and_then(|i| games::saves_dir(entry.game_id, i))
            .map(|p| p.display().to_string()),
        restores_loader: {
            let ours = current.record.as_ref().map_or(0, |r| r.loaders.len());
            let restored = install.as_ref().map_or(0, |i| {
                install::restored_loaders(&i.path, current.record.as_ref(), &listed[..]).len()
            });
            match restored {
                0 => Restores::None,
                n if n < ours => Restores::Some,
                _ => Restores::All,
            }
        },
        recorded: current.record.as_ref().map(|r| r.version.clone()),
        loader_gone: install.as_ref().is_some_and(|i| {
            current.record.iter().flat_map(|r| &r.loaders).any(|l| {
                let at = |p: &str| crate::seen::sha256(&i.path.join(p));
                at(&l.path).is_some_and(|h| h != l.sha256 && Some(&h) == at(&l.original).as_ref())
            })
        }),
        entry: library_entry(entry, current),
        notes: Vec::new(),
        files: Vec::new(),
        loaders: Vec::new(),
        commit: None,
        source: None,
        game_build: None,
    };
    let (Some(releases), Some(latest)) = (releases, latest) else {
        return Ok(details);
    };
    let shown = releases
        .iter()
        .filter(|m| settings.test_builds_for(entry.id) || m.channel == Channel::Stable);
    details.notes = shown
        .map(|m| Notes {
            version: m.version.to_string(),
            channel: m.channel,
            released: m.released.clone(),
            notes: m.notes.clone(),
        })
        .collect();
    let supported = install
        .as_ref()
        .map_or_else(Vec::new, |i| state::supported(&i.path, &latest));
    let shown: Vec<&crate::manifest::Part> = match supported.as_slice() {
        [] => latest.parts.iter().collect(),
        parts => parts.iter().map(|s| s.part).collect(),
    };
    details.files = shown
        .iter()
        .flat_map(|p| &p.files)
        .map(|f| FileInfo {
            path: f.path.clone(),
            sha256: f.sha256.clone(),
            size: f.size,
        })
        .collect();
    details.commit = Some(latest.commit.clone());
    details.source = Some(latest.source.clone());
    let mut builds: Vec<&str> = supported.iter().map(|s| s.build.version.as_str()).collect();
    builds.dedup();
    details.game_build = (!builds.is_empty()).then(|| builds.join(", "));
    if let Some(install) = &install {
        let info = |part: &crate::manifest::Part| {
            let l = part.loader.as_ref()?;
            let build = supported.iter().find(|s| s.part.part == part.part).map(|s| s.build);
            Some(LoaderInfo {
                name: l.name.clone(),
                version: l.version.clone(),
                path: l.path.clone(),
                original: l.original.clone(),
                sha256: l.sha256.clone(),
                will_install: build.is_some_and(|b| {
                    matches!(
                        state::loader_state(&install.path, l, b),
                        state::LoaderState::Undone | state::LoaderState::Missing
                    )
                }),
            })
        };
        details.loaders = shown.iter().filter_map(|p| info(p)).collect();
    }
    Ok(details)
}

pub fn records_path(app: &Launcher) -> PathBuf {
    app.dir.join("installs.json")
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInstall {
    pub game_title: &'static str,
    pub store: games::Store,
    pub path: PathBuf,
    pub prefix: Option<games::Prefix>,
    pub version: Option<String>,
    pub supported: Option<bool>,
    pub unchecked: Option<&'static str>,
    pub chosen: bool,
    pub picked: bool,
    pub recorded: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesPage {
    pub looked_in: &'static [&'static str],
    pub installs: Vec<GameInstall>,
}

pub fn games(app: &Launcher) -> GamesPage {
    let _time = Timed::new("the games found");
    let settings = app.settings.get();
    let sources = &app.sources;
    let records = Records::load(sources.dir.join("installs.json")).ok();
    let mut installs: Vec<GameInstall> = Vec::new();
    for entry in CATALOG {
        let releases = sources.releases(entry, &settings, Ask::No);
        let latest = releases
            .list
            .as_ref()
            .and_then(|l| latest(&l.releases, settings.test_builds_for(entry.id)).cloned());
        let unchecked = match (&latest, &releases.check) {
            (Some(_), _) => None,
            (None, _) if releases.list.is_some() => Some("noRelease"),
            (None, Check::NotChecked) => Some("notChecked"),
            (None, Check::Failed(_)) => Some("failed"),
            (None, Check::NoSource | Check::Done) => Some("noRelease"),
        };
        let recorded = |path: &Path| records.as_ref().is_some_and(|r| r.get(path, entry.id).is_some());
        let found = games::find(entry.game_id, &settings.folders);
        let picked = pick_install(
            found.clone(),
            latest.as_ref(),
            settings.picked.get(entry.game_id),
            recorded,
        )
        .map(|i| i.path);
        for install in found {
            let supported = latest.as_ref().map(|l| !state::supported(&install.path, l).is_empty());
            let is_picked = picked.as_ref() == Some(&install.path);
            let is_recorded = recorded(&install.path);
            if let Some(known) = installs.iter_mut().find(|i| i.path == install.path) {
                known.supported = match (known.supported, supported) {
                    (Some(a), Some(b)) => Some(a && b),
                    (a, b) => a.or(b),
                };
                known.picked |= is_picked;
                known.recorded |= is_recorded;
                known.unchecked = known.unchecked.or(unchecked);
                continue;
            }
            installs.push(GameInstall {
                game_title: entry.game_title,
                store: install.store,
                version: games::versions(entry.game_id, &install.path)
                    .into_iter()
                    .next()
                    .map(|(_, v)| v),
                chosen: settings.folders.iter().any(|f| f == &install.path),
                picked: is_picked,
                recorded: is_recorded,
                path: install.path,
                prefix: install.prefix,
                supported,
                unchecked,
            });
        }
    }
    GamesPage {
        looked_in: games::searched(),
        installs,
    }
}

pub fn add_folder(app: &Launcher, path: PathBuf) -> Result<(), String> {
    let root = CATALOG
        .iter()
        .find_map(|e| games::root_of(e.game_id, &path))
        .ok_or("That folder doesn't hold any of the games our mods are for.")?;
    app.settings.update(|s| {
        if !s.folders.contains(&root) {
            s.folders.push(root);
        }
    })?;
    Ok(())
}

pub fn pick_install_for_mods(app: &Launcher, path: PathBuf) -> Result<(), String> {
    let busy = &app.busy;
    let _held = busy
        .hold()
        .ok_or("Wait until the install, update, repair or uninstall is done, then pick again.")?;
    let settings = app.settings.get();
    let game = CATALOG
        .iter()
        .find(|e| games::find(e.game_id, &settings.folders).iter().any(|i| i.path == path))
        .ok_or("That isn't one of the installs we found.")?;
    log!("{}: the mods go into {}", game.game_id, path.display());
    app.settings.update(|s| {
        s.picked.insert(game.game_id.to_string(), path);
    })?;
    Ok(())
}

pub fn remove_folder(app: &Launcher, path: PathBuf) -> Result<(), String> {
    app.settings.update(|s| s.folders.retain(|f| f != Path::new(&path)))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::source::{Found, Known};

    fn sources(name: &str) -> (Sources, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mf-launcher-sources-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (Sources::new(dir.clone()), dir)
    }

    struct Fake {
        origin: Origin,
        offline: AtomicBool,
        versions: Vec<&'static str>,
        asked: Mutex<Vec<semver::Version>>,
        hold: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }

    impl Fake {
        fn new(repo: &str, versions: &[&'static str]) -> Arc<Fake> {
            Arc::new(Fake {
                origin: Origin::GitHub {
                    repo: repo.into(),
                    private: false,
                },
                offline: AtomicBool::new(false),
                versions: versions.to_vec(),
                asked: Mutex::new(Vec::new()),
                hold: Mutex::new(None),
            })
        }
    }

    impl ReleaseSource for Fake {
        fn origin(&self) -> Origin {
            self.origin.clone()
        }

        fn releases(&self, want: &Want, _: &Known) -> Result<Fetched, CheckError> {
            *self.asked.lock().unwrap() = want.installed.clone();
            let hold = self.hold.lock().unwrap().take();
            if let Some(hold) = hold {
                let _ = hold.recv();
            }
            if self.offline.load(Ordering::SeqCst) {
                return Err(CheckError {
                    offline: true,
                    reason: "can't reach GitHub: are you online?".into(),
                });
            }
            let found = self
                .versions
                .iter()
                .map(|version| {
                    let raw = serde_json::json!({
                        "schema": 1, "mod": want.mod_id, "version": version, "channel": "stable",
                        "released": "2026-10-28", "commit": "0".repeat(40), "source": "https://example.invalid/",
                        "game": {"id": want.game_id, "part": "ME1"},
                        "builds": [{"version": "1", "files": [{"path": "Game/ME1/a.exe", "sha256": "a".repeat(64)}]}],
                        "loader": null,
                        "files": [{"path": "Game/ME1/m.dll", "sha256": "a".repeat(64), "size": 3, "url": "m.dll"}]
                    });
                    Found {
                        manifest: Manifest::from_value(&raw).unwrap(),
                        raw,
                        tag: format!("v{version}"),
                        prerelease: false,
                        key: String::new(),
                    }
                })
                .collect();
            Ok(Fetched {
                found,
                skipped: 0,
                foreign: 0,
                others: 0,
                cut_off: false,
                rejected: Vec::new(),
            })
        }

        fn fetch(&self, _: &Manifest, _: &str) -> Result<Vec<u8>, String> {
            Err("no downloads here".into())
        }
    }

    fn me_coop() -> &'static CatalogEntry {
        CATALOG.iter().find(|e| e.id == "me-coop").unwrap()
    }

    fn check(sources: &Sources, fake: &Arc<Fake>) -> ModReleases {
        let source = fake.clone() as Arc<dyn ReleaseSource>;
        sources.releases_from(me_coop(), || Some(source), Ask::Check)
    }

    #[test]
    fn a_failed_check_keeps_the_releases_that_worked() {
        let (sources, dir) = sources("failed");
        let fake = Fake::new("a/b", &["1.3.0", "1.2.0"]);
        let first = check(&sources, &fake);
        assert!(matches!(first.check, Check::Done));
        fake.offline.store(true, Ordering::SeqCst);
        let second = check(&sources, &fake);
        assert!(matches!(&second.check, Check::Failed(e) if e.offline));
        let list = second.list.expect("the list that worked stays");
        assert_eq!(list.releases.len(), 2);
        assert!(list.source.is_some(), "this session's source still knows the downloads");
        let now = sources.releases_from(me_coop(), || None, Ask::No);
        assert!(now.list.is_some() && matches!(now.check, Check::Failed(_)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_check_by_itself_leaves_everything_as_it_was_when_offline() {
        let (sources, dir) = sources("quietly");
        let fake = Fake::new("a/b", &["1.3.0"]);
        let quietly = || {
            let source = fake.clone() as Arc<dyn ReleaseSource>;
            sources.releases_from(me_coop(), || Some(source), Ask::Quietly)
        };
        assert!(matches!(check(&sources, &fake).check, Check::Done));
        fake.offline.store(true, Ordering::SeqCst);
        assert!(matches!(quietly().check, Check::Done));
        assert!(sources.offline(), "so it's asked again soon");
        assert!(
            matches!(check(&sources, &fake).check, Check::Failed(_)),
            "the player asked"
        );
        fake.offline.store(false, Ordering::SeqCst);
        assert!(matches!(quietly().check, Check::Done));
        assert!(!sources.offline());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_check_at_start_uses_the_kept_releases() {
        let (sources, dir) = sources("at-start");
        let fake = Fake::new("a/b", &["1.3.0", "1.2.0"]);
        check(&sources, &fake);
        let next = Sources::new(dir.clone());
        fake.offline.store(true, Ordering::SeqCst);
        let offline = check(&next, &fake);
        assert!(matches!(offline.check, Check::Failed(_)));
        let list = offline.list.expect("the releases kept from the last session");
        assert_eq!(list.releases.len(), 2);
        assert!(list.source.is_none(), "kept releases don't know their downloads");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_first_look_uses_the_kept_releases_without_checking() {
        let (sources, dir) = sources("first-look");
        let fake = Fake::new("a/b", &["1.3.0"]);
        check(&sources, &fake);
        let next = Sources::new(dir.clone());
        fake.offline.store(true, Ordering::SeqCst);
        let source = fake.clone() as Arc<dyn ReleaseSource>;
        let first = next.releases_from(me_coop(), || Some(source), Ask::No);
        assert!(matches!(first.check, Check::NotChecked));
        assert_eq!(first.list.unwrap().releases.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_sources_releases_are_not_kept() {
        let (sources, dir) = sources("another");
        check(&sources, &Fake::new("a/b", &["1.3.0"]));
        let other = Fake::new("a/private", &["1.4.0"]);
        other.offline.store(true, Ordering::SeqCst);
        assert!(check(&sources, &other).list.is_none());
        let none = sources.releases_from(me_coop(), || None, Ask::Check);
        assert!(none.list.is_none() && matches!(none.check, Check::NoSource));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_supported_install_with_our_record_is_picked() {
        let install = |path: &str| Install {
            store: games::Store::Folder,
            path: PathBuf::from(path),
            prefix: None,
        };
        let installs = || vec![install("/a"), install("/b"), install("/c")];
        let picked = pick_install(installs(), None, None, |p| p == Path::new("/b"));
        assert_eq!(picked.unwrap().path, Path::new("/b"));
        assert_eq!(
            pick_install(installs(), None, None, |_| false).unwrap().path,
            Path::new("/a")
        );
        assert!(pick_install(Vec::new(), None, None, |_| true).is_none());
        let root = std::env::temp_dir().join(format!("mf-launcher-picked-{}", std::process::id()));
        for name in ["a", "b"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
        }
        let real = || {
            vec![
                install(&root.join("a").display().to_string()),
                install(&root.join("b").display().to_string()),
            ]
        };
        let pick = root.join("a/../b");
        let picked = pick_install(real(), None, Some(&pick), |p| p.ends_with("a"));
        assert_eq!(picked.unwrap().path, root.join("b"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_running_game_counts_when_the_mod_is_in_it_or_goes_into_it() {
        let part = |p: &str| {
            serde_json::json!({
                "part": p, "loader": null, "files": [],
                "builds": [{"version": "1", "files": [{"path": format!("Game/{p}/x.exe"), "sha256": "a".repeat(64)}]}]
            })
        };
        let release = |parts: &[&str]| {
            let raw = serde_json::json!({
                "schema": 2, "mod": "me-coop", "version": "2.0.0", "channel": "stable", "released": "2026-12-22",
                "commit": "", "source": "", "game": {"id": "me-le"},
                "parts": parts.iter().map(|p| part(p)).collect::<Vec<_>>()
            });
            Manifest::from_value(&raw).unwrap()
        };
        let record = InstallRecord {
            version: "1.0.0".into(),
            files: vec![crate::manifest::KnownFile {
                path: "Game/ME3/Binaries/Win64/ASI/M.asi".into(),
                sha256: String::new(),
            }],
            loaders: Vec::new(),
            dirs: Vec::new(),
            logs: Vec::new(),
            game: Vec::new(),
            kept_loaders: Vec::new(),
        };
        let all = release(&["ME1", "ME2", "ME3"]);
        assert!(
            touches(&["ME3"], Some(&all), None),
            "ME3 runs during an install into it"
        );
        let one = release(&["ME1"]);
        assert!(!touches(&["ME3"], Some(&one), None), "a game the release leaves alone");
        assert!(!touches(&["ME3"], None, None));
        assert!(touches(&["ME3"], None, Some(&record)));
        assert!(touches(&["ME2", "ME3"], Some(&one), Some(&record)));
        assert!(!touches(&[], Some(&all), Some(&record)));
    }

    #[test]
    fn the_games_a_release_goes_into_are_named() {
        let state = |parts: &[(&str, PartState)]| -> Vec<(String, PartState)> {
            parts.iter().map(|(p, s)| (p.to_string(), *s)).collect()
        };
        let text = |parts: &[(&str, PartState)]| games_text(me_coop(), &state(parts));
        use PartState::{NotSupported, NotThere, Supported};
        assert_eq!(text(&[]), "Mass Effect Legendary Edition");
        assert_eq!(text(&[("ME1", Supported)]), "Mass Effect 1");
        assert_eq!(
            text(&[("ME1", Supported), ("ME2", NotThere), ("ME3", Supported)]),
            "Mass Effect 1 or Mass Effect 3"
        );
        assert_eq!(
            text(&[("ME1", Supported), ("ME2", Supported), ("ME3", Supported)]),
            "Mass Effect 1, Mass Effect 2 or Mass Effect 3"
        );
        assert_eq!(text(&[("ME1", NotSupported)]), "Mass Effect Legendary Edition");
    }

    #[test]
    fn a_check_that_reads_no_good_release_fails() {
        let none = || Fetched {
            found: Vec::new(),
            skipped: 0,
            foreign: 0,
            others: 0,
            cut_off: false,
            rejected: Vec::new(),
        };
        assert!(outcome("x", Ok(none())).unwrap().found.is_empty());
        let all_skipped = Fetched { skipped: 3, ..none() };
        let error = outcome("x", Ok(all_skipped)).unwrap_err();
        assert!(error.reason.contains("a newer launcher may be needed"), "{error:?}");
        let foreign = Fetched {
            skipped: 3,
            foreign: 3,
            ..none()
        };
        let error = outcome("x", Ok(foreign)).unwrap_err();
        assert!(error.reason.contains("no releases of this mod"), "{error:?}");
        let others = Fetched { others: 5, ..none() };
        assert!(outcome("x", Ok(others)).unwrap().found.is_empty());
        let others = Fetched {
            others: 5,
            skipped: 1,
            foreign: 1,
            ..none()
        };
        assert!(outcome("x", Ok(others)).unwrap().found.is_empty());
        let cut_off = Fetched {
            others: 300,
            cut_off: true,
            ..none()
        };
        let error = outcome("x", Ok(cut_off)).unwrap_err();
        assert!(
            error.reason.contains("further back than the launcher reads"),
            "{error:?}"
        );
    }

    #[test]
    fn installed_versions_are_wanted() {
        let (sources, dir) = sources("wanted");
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{"/games/a": {"me-coop": {"version": "1.2.0", "files": [], "loader": null, "dirs": []}},
                       "/games/b": {"me-coop": {"version": "1.0.0", "files": [], "loader": null, "dirs": []}}}"#;
        std::fs::write(dir.join("installs.json"), json).unwrap();
        let fake = Fake::new("a/b", &["1.3.0"]);
        check(&sources, &fake);
        let mut asked = fake.asked.lock().unwrap().clone();
        asked.sort();
        assert_eq!(asked, [semver::Version::new(1, 0, 0), semver::Version::new(1, 2, 0)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_slow_failed_check_doesnt_overwrite_a_later_good_one() {
        let (sources, dir) = sources("order");
        let sources = Arc::new(sources);
        let slow = Fake::new("a/b", &["1.3.0"]);
        slow.offline.store(true, Ordering::SeqCst);
        let (go, hold) = std::sync::mpsc::channel();
        *slow.hold.lock().unwrap() = Some(hold);
        let first = {
            let (sources, slow) = (sources.clone(), slow.clone());
            std::thread::spawn(move || check(&sources, &slow))
        };
        while slow.hold.lock().unwrap().is_some() {
            std::thread::yield_now();
        }
        let later = check(&sources, &Fake::new("a/b", &["1.3.0", "1.2.0"]));
        assert!(matches!(later.check, Check::Done));
        go.send(()).unwrap();
        first.join().unwrap();
        let now = sources.releases_from(me_coop(), || None, Ask::No);
        assert!(matches!(now.check, Check::Done), "{:?}", now.check);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore]
    fn library_here() {
        let dir = std::env::temp_dir().join(format!("mf-launcher-library-here-{}", std::process::id()));
        let sources = Sources::new(dir);
        let settings = Settings::default();
        for entry in CATALOG {
            let result = library_entry(entry, current(&sources, &settings, entry, Ask::Check));
            println!("{}", serde_json::to_string_pretty(&result).unwrap());
        }
        for again in ["again", "and again"] {
            let from = Instant::now();
            for entry in CATALOG {
                current(&sources, &settings, entry, Ask::No);
            }
            println!("{again}: {} ms", from.elapsed().as_millis());
        }
        crate::seen::forget();
        let from = Instant::now();
        for entry in CATALOG {
            current(&sources, &settings, entry, Ask::No);
        }
        println!("nothing remembered: {} ms", from.elapsed().as_millis());
        let _ = std::fs::remove_dir_all(&sources.dir);
    }
}
