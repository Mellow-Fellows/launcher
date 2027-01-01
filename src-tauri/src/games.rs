// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
#[cfg(not(windows))]
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::vdf::{self, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Store {
    Steam,
    EaApp,
    Folder,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    pub store: Store,
    pub path: PathBuf,
    pub prefix: Option<Prefix>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefix {
    pub kind: &'static str,
    pub name: String,
    pub path: PathBuf,
}

struct GameIds {
    steam_appid: &'static str,
    ea_folder: &'static str,
    markers: &'static [&'static str],
    parts: &'static [GamePart],
    saves: &'static str,
}

struct GamePart {
    id: &'static str,
    title: &'static str,
    exe: &'static str,
}

fn game_ids(game: &str) -> Option<GameIds> {
    match game {
        "me-le" => Some(GameIds {
            steam_appid: "1328670",
            ea_folder: "Mass Effect Legendary Edition",
            markers: &[
                "Game/ME1/Binaries/Win64/MassEffect1.exe",
                "Game/ME2/Binaries/Win64/MassEffect2.exe",
                "Game/ME3/Binaries/Win64/MassEffect3.exe",
                "Game/Launcher/MassEffectLauncher.exe",
            ],
            parts: &[
                GamePart {
                    id: "ME1",
                    title: "Mass Effect 1",
                    exe: "Game/ME1/Binaries/Win64/MassEffect1.exe",
                },
                GamePart {
                    id: "ME2",
                    title: "Mass Effect 2",
                    exe: "Game/ME2/Binaries/Win64/MassEffect2.exe",
                },
                GamePart {
                    id: "ME3",
                    title: "Mass Effect 3",
                    exe: "Game/ME3/Binaries/Win64/MassEffect3.exe",
                },
            ],
            saves: "BioWare/Mass Effect Legendary Edition/Save",
        }),
        _ => None,
    }
}

pub fn find(game: &str, chosen: &[PathBuf]) -> Vec<Install> {
    if cfg!(debug_assertions)
        && let Some(dir) = std::env::var_os("MF_GAME_DIR")
    {
        return vec![Install {
            store: Store::Folder,
            path: PathBuf::from(dir),
            prefix: None,
        }];
    }
    let Some(ids) = game_ids(game) else { return Vec::new() };
    let mut found = Vec::new();
    for path in steam_installs(&steam_roots(), &ids, &|p| PathBuf::from(p)) {
        push(&mut found, Store::Steam, path, None);
    }
    for path in ea_app_installs(&ids) {
        push(&mut found, Store::EaApp, path, None);
    }
    for prefix in wine_prefixes() {
        for (store, path) in prefix_installs(&prefix.path, &ids) {
            push(&mut found, store, path, Some(prefix.clone()));
        }
    }
    for path in chosen {
        if root_of(game, path).as_deref() == Some(path.as_path()) {
            push(&mut found, Store::Folder, path.clone(), prefix_of(path));
        }
    }
    found
}

pub fn root_of(game: &str, path: &Path) -> Option<PathBuf> {
    let ids = game_ids(game)?;
    path.ancestors()
        .find(|dir| ids.markers.iter().any(|m| dir.join(m).is_file()))
        .map(Path::to_path_buf)
}

fn part_of(game: &str, part: &str) -> Option<&'static GamePart> {
    game_ids(game)?.parts.iter().find(|p| p.id == part)
}

pub fn is_part(game: &str, part: &str) -> bool {
    part_of(game, part).is_some()
}

pub fn title(game: &str, part: &str) -> &'static str {
    part_of(game, part).map_or("", |p| p.title)
}

pub fn exe_version(game: &str, part: &str, install: &Path) -> Option<String> {
    crate::seen::version(&install.join(part_of(game, part)?.exe), pe_version)
}

pub fn exe_names(game: &str) -> Vec<&'static str> {
    let parts = game_ids(game).map_or(&[][..], |ids| ids.parts);
    parts.iter().filter_map(|p| p.exe.rsplit('/').next()).collect()
}

pub fn versions(game: &str, install: &Path) -> Vec<(&'static str, String)> {
    let parts = game_ids(game).map_or(&[][..], |ids| ids.parts);
    let version = |p: &GamePart| exe_version(game, p.id, install).map(|v| (p.id, v));
    parts.iter().filter_map(version).collect()
}

pub fn running(game: &str, install: &Path) -> Vec<&'static str> {
    let parts = game_ids(game).map_or(&[][..], |ids| ids.parts);
    let exes: Vec<&str> = parts.iter().map(|p| p.exe).collect();
    let runs = crate::running::running(install, &exes);
    parts
        .iter()
        .zip(runs)
        .filter(|(_, runs)| *runs)
        .map(|(p, _)| p.id)
        .collect()
}

fn pe_version(data: &[u8]) -> Option<String> {
    let signature = 0xFEEF04BDu32.to_le_bytes();
    let at = data.windows(4).position(|w| w == signature)?;
    let word = |offset: usize| -> Option<u32> {
        Some(u32::from_le_bytes(
            data.get(at + offset..at + offset + 4)?.try_into().ok()?,
        ))
    };
    let (ms, ls) = (word(8)?, word(12)?);
    Some(format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff))
}

pub fn saves_dir(game: &str, install: &Install) -> Option<PathBuf> {
    let ids = game_ids(game)?;
    if cfg!(debug_assertions)
        && let Some(dir) = std::env::var_os("MF_SAVES_DIR")
    {
        return Some(PathBuf::from(dir));
    }
    let documents: Vec<PathBuf> = if let Some(prefix) = &install.prefix {
        let users = prefix.path.join("drive_c/users");
        fs::read_dir(users)
            .ok()?
            .flatten()
            .map(|u| u.path().join("Documents"))
            .collect()
    } else if cfg!(windows) {
        vec![dirs::document_dir()?]
    } else {
        proton_documents(&install.path, ids.steam_appid, &steam_roots())?
    };
    documents.into_iter().map(|d| d.join(ids.saves)).find(|d| d.is_dir())
}

pub fn has_saves(game: &str, install: &Install) -> bool {
    fn has_file(dir: &Path) -> bool {
        fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
            let path = entry.path();
            if path.is_dir() { has_file(&path) } else { path.is_file() }
        })
    }
    saves_dir(game, install).is_some_and(|dir| has_file(&dir))
}

fn proton_documents(game: &Path, appid: &str, roots: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let common = game.parent()?;
    let steamapps = common.parent()?;
    if common.file_name()? != "common" || steamapps.file_name()? != "steamapps" {
        return None;
    }
    let libraries = std::iter::once(steamapps.to_path_buf()).chain(roots.iter().map(|r| r.join("steamapps")));
    Some(
        libraries
            .map(|s| {
                s.join("compatdata")
                    .join(appid)
                    .join("pfx/drive_c/users/steamuser/Documents")
            })
            .collect(),
    )
}

pub fn searched() -> &'static [&'static str] {
    if cfg!(windows) {
        &["Steam", "the EA app"]
    } else if cfg!(target_os = "macos") {
        &["CrossOver", "Whisky", "Wine"]
    } else {
        &["Steam", "Wine prefixes"]
    }
}

fn push(found: &mut Vec<Install>, store: Store, path: PathBuf, prefix: Option<Prefix>) {
    if !found.iter().any(|i| same_folder(&i.path, &path)) {
        found.push(Install { store, path, prefix });
    }
}

pub fn same_folder(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    a == b || real(a) == real(b)
}

#[cfg(windows)]
fn steam_roots() -> Vec<PathBuf> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let mut roots = Vec::new();
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam")
        && let Ok(path) = key.get_value::<String, _>("SteamPath")
    {
        roots.push(PathBuf::from(path));
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
    roots
}

#[cfg(not(windows))]
fn steam_roots() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    [
        ".steam/steam",
        ".steam/root",
        ".local/share/Steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        "snap/steam/common/.local/share/Steam",
        "snap/steam/common/.steam/steam",
    ]
    .iter()
    .map(|p| home.join(p))
    .collect()
}

fn steam_libraries(roots: &[PathBuf], path: &dyn Fn(&str) -> PathBuf) -> Vec<PathBuf> {
    let mut libraries: Vec<(PathBuf, PathBuf)> = Vec::new();
    for root in roots {
        let listed = read_vdf(&root.join("steamapps/libraryfolders.vdf"))
            .and_then(|vdf| {
                let folders = vdf.get("libraryfolders")?;
                Some(
                    folders
                        .entries()
                        .iter()
                        .filter_map(|(_, f)| f.get("path").and_then(Value::as_str).map(path))
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default();
        let own = root.join("steamapps").is_dir().then(|| root.clone());
        for library in listed.into_iter().chain(own) {
            if libraries.iter().any(|(l, _)| *l == library) {
                continue;
            }
            let real = fs::canonicalize(&library).unwrap_or_else(|_| library.clone());
            if !libraries.iter().any(|(_, r)| *r == real) {
                libraries.push((library, real));
            }
        }
    }
    libraries.into_iter().map(|(library, _)| library).collect()
}

fn steam_installs(roots: &[PathBuf], ids: &GameIds, path: &dyn Fn(&str) -> PathBuf) -> Vec<PathBuf> {
    let mut installs = Vec::new();
    for library in steam_libraries(roots, path) {
        let steamapps = library.join("steamapps");
        let Some(acf) = read_vdf(&steamapps.join(format!("appmanifest_{}.acf", ids.steam_appid))) else {
            continue;
        };
        let Some(dir) = acf
            .get("AppState")
            .and_then(|s| s.get("installdir"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let path = steamapps.join("common").join(dir);
        if is_game(ids, &path) && !installs.contains(&path) {
            installs.push(path);
        }
    }
    installs
}

fn read_vdf(path: &Path) -> Option<Value> {
    vdf::parse(&fs::read_to_string(path).ok()?).ok()
}

#[cfg(windows)]
fn ea_app_installs(ids: &GameIds) -> Vec<PathBuf> {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let mut candidates = Vec::new();
    for key in [r"SOFTWARE\WOW6432Node\BioWare", r"SOFTWARE\BioWare"] {
        let dir = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(format!(r"{key}\{}", ids.ea_folder))
            .and_then(|k| k.get_value::<String, _>("Install Dir"));
        if let Ok(dir) = dir {
            candidates.push(PathBuf::from(dir.trim_end_matches('\\')));
        }
    }
    candidates.push(Path::new(r"C:\Program Files\EA Games").join(ids.ea_folder));
    candidates.push(Path::new(r"C:\Program Files (x86)\Origin Games").join(ids.ea_folder));
    let mut found: Vec<PathBuf> = Vec::new();
    for path in candidates.into_iter().filter(|p| is_game(ids, p)) {
        if !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

#[cfg(not(windows))]
fn ea_app_installs(_ids: &GameIds) -> Vec<PathBuf> {
    Vec::new()
}

fn is_game(ids: &GameIds, path: &Path) -> bool {
    ids.markers.iter().any(|m| path.join(m).is_file())
}

#[cfg(not(windows))]
fn wine_prefixes() -> Vec<Prefix> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut each = |kind: &'static str, dir: PathBuf| {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if is_prefix(&path) {
                found.push(Prefix {
                    kind,
                    name: entry.file_name().to_string_lossy().into_owned(),
                    path,
                });
            }
        }
    };
    if cfg!(target_os = "macos") {
        each("crossOver", home.join("Library/Application Support/CrossOver/Bottles"));
        each(
            "whisky",
            home.join("Library/Containers/com.isaacmarovitz.Whisky/Bottles"),
        );
    } else {
        each("bottles", home.join(".local/share/bottles/bottles"));
        each(
            "bottles",
            home.join(".var/app/com.usebottles.bottles/data/bottles/bottles"),
        );
        each("heroic", home.join("Games/Heroic/Prefixes/default"));
        each("lutris", home.join("Games"));
    }
    if !cfg!(target_os = "macos") {
        found.extend(proton_prefixes(&steam_roots()));
    }
    let wine = home.join(".wine");
    if is_prefix(&wine) {
        found.push(Prefix {
            kind: "wine",
            name: "~/.wine".into(),
            path: wine,
        });
    }
    found
}

#[cfg(windows)]
fn wine_prefixes() -> Vec<Prefix> {
    Vec::new()
}

#[cfg(not(windows))]
fn proton_prefixes(roots: &[PathBuf]) -> Vec<Prefix> {
    let libraries = steam_libraries(roots, &|p| PathBuf::from(p));
    let names = shortcut_names(roots);
    let mut found = Vec::new();
    for library in &libraries {
        for entry in fs::read_dir(library.join("steamapps/compatdata"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let id = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path().join("pfx");
            if !id.parse::<u32>().is_ok_and(|n| n < 0x8000_0000) && is_prefix(&path) {
                found.push(Prefix {
                    kind: "proton",
                    name: names.get(&id).cloned().unwrap_or(id),
                    path,
                });
            }
        }
    }
    found
}

#[cfg(not(windows))]
fn shortcut_names(roots: &[PathBuf]) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for root in roots {
        for user in fs::read_dir(root.join("userdata")).into_iter().flatten().flatten() {
            let Ok(data) = fs::read(user.path().join("config/shortcuts.vdf")) else {
                continue;
            };
            for (appid, name) in vdf::shortcuts(&data) {
                names.entry(appid.to_string()).or_insert(name);
            }
        }
    }
    names
}

fn is_prefix(path: &Path) -> bool {
    path.join("drive_c").is_dir()
}

fn prefix_of(path: &Path) -> Option<Prefix> {
    let prefix = path.ancestors().find(|dir| is_prefix(dir))?;
    let at = prefix.to_string_lossy();
    let kind = [
        ("CrossOver/Bottles", "crossOver"),
        ("Whisky", "whisky"),
        ("bottles/bottles", "bottles"),
        ("Heroic", "heroic"),
    ]
    .iter()
    .find(|(part, _)| at.contains(part))
    .map_or("wine", |(_, kind)| kind);
    let name = prefix.file_name()?.to_string_lossy().into_owned();
    Some(Prefix {
        kind,
        name,
        path: prefix.to_path_buf(),
    })
}

fn prefix_installs(prefix: &Path, ids: &GameIds) -> Vec<(Store, PathBuf)> {
    let steam = resolve(prefix.join("drive_c"), "Program Files (x86)/Steam");
    let mut found: Vec<(Store, PathBuf)> = steam_installs(&[steam], ids, &|p| windows_path(prefix, p))
        .into_iter()
        .map(|path| (Store::Steam, path))
        .collect();
    let recorded = prefix_install_dir(prefix, ids.ea_folder).map(|dir| windows_path(prefix, &dir));
    let defaults = ["Program Files/EA Games", "Program Files (x86)/Origin Games"]
        .iter()
        .map(|base| resolve(prefix.join("drive_c"), &format!("{base}/{}", ids.ea_folder)));
    for path in recorded.into_iter().chain(defaults) {
        if is_game(ids, &path) && !found.iter().any(|(_, p)| *p == path) {
            found.push((Store::EaApp, path));
        }
    }
    found
}

fn prefix_install_dir(prefix: &Path, folder: &str) -> Option<String> {
    let folder = folder.to_lowercase();
    let dirs = crate::seen::bioware_dirs(&prefix.join("system.reg"), |p| {
        Some(bioware_dirs(&fs::read_to_string(p).ok()?))
    })?;
    dirs.into_iter().find(|(name, _)| *name == folder).map(|(_, dir)| dir)
}

fn bioware_dirs(text: &str) -> Vec<(String, String)> {
    let mut dirs = Vec::new();
    let mut key = None;
    for line in text.lines() {
        if line.starts_with('[') {
            let lower = line.to_lowercase();
            let name = [r"[software\\wow6432node\\bioware\\", r"[software\\bioware\\"]
                .iter()
                .find_map(|k| lower.strip_prefix(k));
            key = name.and_then(|n| n.split_once(']')).map(|(name, _)| name.to_string());
        } else if let Some(name) = &key
            && let Some(value) = line.strip_prefix(r#""Install Dir"=""#)
            && let Some(dir) = reg_string(value)
        {
            dirs.push((name.clone(), dir.trim_end_matches('\\').to_string()));
        }
    }
    dirs
}

fn reg_string(text: &str) -> Option<String> {
    let mut units: Vec<u16> = Vec::new();
    let mut chars = text.chars().peekable();
    let mut buf = [0u16; 2];
    loop {
        let unit = match chars.next()? {
            '"' => return Some(String::from_utf16_lossy(&units)),
            '\\' => match chars.next()? {
                'x' => {
                    let mut unit = None;
                    for _ in 0..4 {
                        let Some(digit) = chars.peek().and_then(|c| c.to_digit(16)) else {
                            break;
                        };
                        chars.next();
                        unit = Some(unit.unwrap_or(0) * 16 + digit);
                    }
                    unit.unwrap_or('x' as u32) as u16
                }
                first @ '0'..='7' => {
                    let mut unit = first as u32 - '0' as u32;
                    for _ in 0..2 {
                        let Some(digit) = chars.peek().and_then(|c| c.to_digit(8)) else {
                            break;
                        };
                        chars.next();
                        unit = unit * 8 + digit;
                    }
                    unit as u16
                }
                'a' => 0x07,
                'b' => 0x08,
                'e' => 0x1b,
                'f' => 0x0c,
                'n' => 0x0a,
                'r' => 0x0d,
                't' => 0x09,
                'v' => 0x0b,
                other => {
                    units.extend_from_slice(other.encode_utf16(&mut buf));
                    continue;
                }
            },
            other => {
                units.extend_from_slice(other.encode_utf16(&mut buf));
                continue;
            }
        };
        units.push(unit);
    }
}

fn windows_path(prefix: &Path, path: &str) -> PathBuf {
    let path = path.replace('\\', "/");
    match path.split_once(':') {
        Some((drive, rest)) if drive.len() == 1 => {
            let letter = drive.to_ascii_lowercase();
            let device = prefix.join("dosdevices").join(format!("{letter}:"));
            let base = if !device.exists() && letter == "c" {
                prefix.join("drive_c")
            } else {
                device
            };
            resolve(base, rest)
        }
        _ => PathBuf::from(path),
    }
}

fn resolve(base: PathBuf, rest: &str) -> PathBuf {
    let mut path = base;
    for part in rest.split('/').filter(|p| !p.is_empty()) {
        let exact = path.join(part);
        let found = if exact.exists() {
            None
        } else {
            fs::read_dir(&path)
                .ok()
                .and_then(|entries| {
                    entries
                        .flatten()
                        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(part))
                })
                .map(|e| e.path())
        };
        path = found.unwrap_or(exact);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_version_comes_from_the_version_resource() {
        let mut data = vec![0u8; 64];
        data.extend(0xFEEF04BDu32.to_le_bytes());
        data.extend(0x0001_0000u32.to_le_bytes());
        data.extend((2u32 << 16).to_le_bytes());
        data.extend(48602u32.to_le_bytes());
        assert_eq!(pe_version(&data).as_deref(), Some("2.0.0.48602"));
        assert_eq!(pe_version(b"no resource"), None);
    }

    #[test]
    fn a_chosen_subfolder_leads_to_the_games_folder() {
        let root = std::env::temp_dir().join(format!("mf-launcher-root-{}", std::process::id()));
        let exe = root.join("Game/ME1/Binaries/Win64/MassEffect1.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, "exe").unwrap();
        assert_eq!(root_of("me-le", &root.join("Game/ME1")), Some(root.clone()));
        assert_eq!(root_of("me-le", &root), Some(root.clone()));
        assert_eq!(root_of("me-le", &std::env::temp_dir()), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_parts_of_a_game() {
        assert!(["ME1", "ME2", "ME3"].iter().all(|p| is_part("me-le", p)));
        assert!(!is_part("me-le", "ME4") && !is_part("another", "ME1"));
        assert_eq!(title("me-le", "ME3"), "Mass Effect 3");
        let ids = game_ids("me-le").unwrap();
        for part in ids.parts {
            assert!(part.exe.starts_with(&format!("Game/{}/", part.id)), "{}", part.id);
            assert!(ids.markers.contains(&part.exe), "{}", part.id);
        }
        for e in crate::catalog::CATALOG {
            assert!(game_ids(e.game_id).is_some(), "{}", e.id);
        }
    }

    #[cfg(unix)]
    fn prefix(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("mf-launcher-prefix-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let prefix = root.join("Bottles/Steam");
        let other = root.join("games-drive");
        fs::create_dir_all(prefix.join("drive_c/users/crossover/Documents")).unwrap();
        fs::create_dir_all(prefix.join("dosdevices")).unwrap();
        fs::create_dir_all(&other).unwrap();
        std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
        std::os::unix::fs::symlink(&other, prefix.join("dosdevices/d:")).unwrap();
        (root, prefix)
    }

    #[cfg(unix)]
    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn steam_and_the_ea_app_in_a_prefix() {
        let (root, prefix) = prefix("find");
        let ids = game_ids("me-le").unwrap();
        let steam = prefix.join("drive_c/Program Files (x86)/Steam");
        write(
            steam.join("steamapps/libraryfolders.vdf"),
            r#""libraryfolders" { "0" { "path" "c:\\program files (x86)\\steam" } "1" { "path" "D:\\SteamLibrary" } }"#,
        );
        let library = root.join("games-drive/SteamLibrary/steamapps");
        write(
            library.join("appmanifest_1328670.acf"),
            r#""AppState" { "installdir" "Mass Effect Legendary Edition" }"#,
        );
        fs::create_dir_all(library.join("common/Mass Effect Legendary Edition")).unwrap();
        assert!(steam_installs(std::slice::from_ref(&steam), &ids, &|p| windows_path(&prefix, p)).is_empty());
        write(
            library.join("common/Mass Effect Legendary Edition/Game/ME1/Binaries/Win64/MassEffect1.exe"),
            "exe",
        );
        write(
            prefix.join(
                "drive_c/Program Files/EA Games/Mass Effect Legendary Edition/Game/ME1/Binaries/Win64/MassEffect1.exe",
            ),
            "exe",
        );

        let found = prefix_installs(&prefix, &ids);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].0, Store::Steam);
        assert!(
            found[0]
                .1
                .ends_with("SteamLibrary/steamapps/common/Mass Effect Legendary Edition"),
            "{found:?}"
        );
        assert_eq!(found[1].0, Store::EaApp);
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_ea_apps_record_in_a_prefix_finds_a_game_elsewhere() {
        let (root, prefix) = prefix("ea-record");
        let ids = game_ids("me-le").unwrap();
        write(
            prefix.join("system.reg"),
            "WINE REGISTRY Version 2\n\n[Software\\\\Wow6432Node\\\\BioWare\\\\Mass Effect Legendary Edition] 1792836116\n\
             #time=1dd639eb3ff6d6c\n\"DisplayName\"=\"Mass Effect\\x2122 Legendary Edition (English US)\"\n\
             \"Install Dir\"=\"C:\\\\EAGames\\\\Mass Effect Legendary Edition\\\\\"\n\"Language\"=\"en\"\n",
        );
        assert_eq!(
            prefix_install_dir(&prefix, ids.ea_folder).as_deref(),
            Some(r"C:\EAGames\Mass Effect Legendary Edition")
        );
        assert!(prefix_installs(&prefix, &ids).is_empty());
        write(
            prefix.join("drive_c/EAGames/Mass Effect Legendary Edition/Game/ME1/Binaries/Win64/MassEffect1.exe"),
            "exe",
        );
        let found = prefix_installs(&prefix, &ids);
        assert_eq!(found.len(), 1, "{found:?}");
        let real = fs::canonicalize(&found[0].1).unwrap();
        assert!(
            real.ends_with("drive_c/EAGames/Mass Effect Legendary Edition"),
            "{found:?}"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn registry_strings_lose_wines_escapes() {
        let value = |text: &str| reg_string(text);
        assert_eq!(
            value(r#"D:\\Jeux vid\xe9o\\Mass Effect Legendary Edition\\""#).as_deref(),
            Some(r"D:\Jeux vidéo\Mass Effect Legendary Edition\")
        );
        assert_eq!(
            value(r#"Z:\\home\\j\x00fcbin\x2122 \xd83c\xdfae""#).as_deref(),
            Some(r"Z:\home\jübin™ 🎮")
        );
        assert_eq!(value(r#"a\"b\tc\033d\qe""#).as_deref(), Some("a\"b\tc\x1bdqe"));
        assert_eq!(value(r#"\x""#).as_deref(), Some("x"));
        assert_eq!(value(r#"no end"#), None);
        assert_eq!(value(r#"ends in \"#), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_ea_apps_record_with_a_folder_name_beyond_ascii() {
        let (root, prefix) = prefix("ea-record-utf16");
        let ids = game_ids("me-le").unwrap();
        write(
            prefix.join("system.reg"),
            "WINE REGISTRY Version 2\n\n[Software\\\\Wow6432Node\\\\BioWare\\\\Mass Effect Legendary Edition] 1792836116\n\
             \"Install Dir\"=\"C:\\\\Jeux vid\\xe9o\\\\Mass Effect Legendary Edition\\\\\"\n",
        );
        write(
            prefix.join("drive_c/Jeux vidéo/Mass Effect Legendary Edition/Game/ME1/Binaries/Win64/MassEffect1.exe"),
            "exe",
        );
        let found = prefix_installs(&prefix, &ids);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].1.ends_with("Jeux vidéo/Mass Effect Legendary Edition"),
            "{found:?}"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn proton_prefixes_are_the_non_steam_games() {
        let root = std::env::temp_dir().join(format!("mf-launcher-proton-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let steam = root.join("Steam");
        write(
            steam.join("steamapps/libraryfolders.vdf"),
            r#""libraryfolders" { "0" { "path" "/home/sandboxed/.local/share/Steam" } }"#,
        );
        write(
            steam.join("steamapps/appmanifest_1328670.acf"),
            r#""AppState" { "installdir" "x" }"#,
        );
        for id in ["0", "1328670", "3228036219", "2900000001", "NonSteamLaunchers"] {
            fs::create_dir_all(steam.join(format!("steamapps/compatdata/{id}/pfx/drive_c"))).unwrap();
        }
        let mut shortcuts = b"\x00shortcuts\x00\x000\x00\x02appid\x00".to_vec();
        shortcuts.extend(3_228_036_219u32.to_le_bytes());
        shortcuts.extend(b"\x01AppName\x00EA app\x00\x08\x08\x08");
        fs::create_dir_all(steam.join("userdata/53418797/config")).unwrap();
        fs::write(steam.join("userdata/53418797/config/shortcuts.vdf"), shortcuts).unwrap();
        let mut found: Vec<(String, PathBuf)> = proton_prefixes(std::slice::from_ref(&steam))
            .into_iter()
            .map(|p| (p.name, p.path))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                (
                    "2900000001".to_string(),
                    steam.join("steamapps/compatdata/2900000001/pfx")
                ),
                ("EA app".to_string(), steam.join("steamapps/compatdata/3228036219/pfx")),
                (
                    "NonSteamLaunchers".to_string(),
                    steam.join("steamapps/compatdata/NonSteamLaunchers/pfx")
                ),
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saves_of_a_game_on_the_sd_card_are_in_steams_own_library() {
        let root = std::env::temp_dir().join(format!("mf-launcher-sd-saves-{}", std::process::id()));
        let game = root.join("sdcard/steamapps/common/Mass Effect Legendary Edition");
        let steam = root.join("home/.local/share/Steam");
        let documents = proton_documents(&game, "1328670", std::slice::from_ref(&steam)).unwrap();
        assert_eq!(
            documents,
            [
                root.join("sdcard/steamapps/compatdata/1328670/pfx/drive_c/users/steamuser/Documents"),
                steam.join("steamapps/compatdata/1328670/pfx/drive_c/users/steamuser/Documents"),
            ]
        );
        assert!(proton_documents(&root.join("Games/MELE"), "1328670", &[steam]).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn windows_paths_follow_the_drive_links_and_ignore_case() {
        let (root, prefix) = prefix("paths");
        fs::create_dir_all(prefix.join("drive_c/Program Files (x86)/Steam")).unwrap();
        let steam = windows_path(&prefix, r"C:\PROGRAM FILES (X86)\steam");
        assert!(steam.is_dir(), "{}", steam.display());
        assert_eq!(windows_path(&prefix, r"D:\x"), prefix.join("dosdevices/d:/x"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_chosen_folder_knows_its_prefix_and_the_saves_in_it() {
        let (root, prefix) = prefix("chosen");
        let game = prefix.join("drive_c/Games/Mass Effect Legendary Edition");
        fs::create_dir_all(&game).unwrap();
        let found = prefix_of(&game).unwrap();
        assert_eq!(found.path, prefix);
        assert_eq!(found.name, "Steam");
        let saves = prefix.join("drive_c/users/crossover/Documents/BioWare/Mass Effect Legendary Edition/Save");
        fs::create_dir_all(&saves).unwrap();
        let install = Install {
            store: Store::Folder,
            path: game,
            prefix: Some(found),
        };
        if std::env::var_os("MF_SAVES_DIR").is_none() {
            assert_eq!(saves_dir("me-le", &install), Some(saves.clone()));
            fs::create_dir_all(saves.join("Profile1")).unwrap();
            assert!(!has_saves("me-le", &install));
            fs::write(saves.join("Profile1/ME1_Save_0001.pcsav"), "save").unwrap();
            assert!(has_saves("me-le", &install));
        }
        fs::remove_dir_all(&root).unwrap();
    }
}
