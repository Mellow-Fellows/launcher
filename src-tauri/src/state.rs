// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::manifest::{GameBuild, Loader, Manifest};
use crate::record::InstallRecord;

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ModState {
    NotSupported,
    NotInstalled,
    Installed {
        version: Option<String>,
        missing: usize,
        changed: usize,
        loader: LoaderState,
        update: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LoaderState {
    Ok,
    Undone,
    Missing,
    Unknown,
    NotNeeded,
}

const KNOWN_PROXIES: &[&str] = &[
    "02dae5e72722d737e6581db6829c7ca1d53f85523132479e573ad11dba2a87a0",
    "2afece096f6de8c1182813552e1564e1e065b07ee3f0544badf55c04704308f0",
    "690c313895d83bf2c8805aebba3ccb49fc106795713be1086753f6a58015197d",
    "8481a7f1048fc2c50a5139e98ce7b4e61fc2bb782ea89cbc9a94bc2ecde4f98f",
    "fc3b6c5ede71767e1e1d260071992a044679c7da57ca7c5a2847385a78a75b73",
    "3bb456dc1d7a36a8cc181ec99346f88b9d13cc06c44993330296c0281ffe604f",
    "c08cee95d3df26973ad51234b900db9e7683f2a88ed19f2ef3fbf311805be657",
    "06a446793693555bb86f4985ac346213e75edc89d98be6cded4406e63378fdf4",
    "e8067f26ebd4a6d8c4142bc40d83c8bf3fa47dc61d410e33e988d370175bff6e",
    "414776d3f0c195c4f455d6db245b8ac5b1420a3561010e9e086c0cb3fc27a8a3",
    "c2153e287bce8ab3915349c3eba2a3192edc632db7785ff48bf969a3d4cf5239",
    "6f2e2a0f0ac845e925c00851d1627413801e9968371c575b9c267ff1adc55b70",
    "d493e88ed8bcf726f819ff94a1c07101dbc4c062811bcfaae81b5e089cf78cb3",
];

const ENHANCED_BINK: &str = "59db3ee4dc7ff3a4cb74bbf4261baf24b40c4109f23883e81061164ed904a04a";

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherMods {
    pub loader: Option<ForeignLoader>,
    pub asi: Vec<String>,
    pub dlc: Vec<String>,
    pub blocked: bool,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ForeignLoader {
    ModManager,
    Other,
}

impl OtherMods {
    pub fn any(&self) -> bool {
        self.loader.is_some() || !self.asi.is_empty() || !self.dlc.is_empty() || self.blocked
    }
}

pub fn other_mods(game: &Path, release: &Manifest, record: Option<&InstallRecord>) -> OtherMods {
    Disk {
        root: game,
        hashes: HashMap::new(),
    }
    .other_mods(release, record)
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recorded {
    pub version: String,
    pub missing: usize,
    pub changed: usize,
    pub loader: Option<LoaderState>,
    pub game_changed: bool,
}

pub fn from_record(install: &Path, record: &InstallRecord) -> Recorded {
    let mut disk = Disk {
        root: install,
        hashes: HashMap::new(),
    };
    let (mut missing, mut changed) = (0, 0);
    for file in &record.files {
        match disk.sha256(&file.path) {
            None => missing += 1,
            Some(hash) if *hash == file.sha256 => {}
            Some(_) => changed += 1,
        }
    }
    let places = record
        .loader
        .as_ref()
        .map(|l| (&l.path, &l.original, Some(&l.sha256), &l.stock))
        .or_else(|| {
            record
                .kept_loader
                .as_ref()
                .map(|l| (&l.path, &l.original, None, &l.stock))
        });
    let loader = places.map(|(path, original, ours, stock)| {
        let current = disk.sha256(path).clone();
        let original = disk.sha256(original).clone();
        let stock = Some(stock.clone()).filter(|s| !s.is_empty());
        let is_stock = |hash: &Option<String>| hash.is_some() && (stock.is_none() || *hash == stock);
        match current {
            None if is_stock(&original) => LoaderState::Missing,
            None => LoaderState::Unknown,
            Some(hash) if Some(&hash) == ours && original.is_some() => LoaderState::Ok,
            Some(hash) if Some(&hash) == ours => LoaderState::Unknown,
            Some(hash) if stock.as_ref() == Some(&hash) && (original.is_none() || original == stock) => {
                LoaderState::Undone
            }
            Some(hash) if stock.is_none() && Some(&hash) == original.as_ref() => LoaderState::Undone,
            Some(hash)
                if stock.as_ref() != Some(&hash)
                    && (is_stock(&original) || original.as_deref() == Some(ENHANCED_BINK)) =>
            {
                LoaderState::Ok
            }
            Some(_) => LoaderState::Unknown,
        }
    });
    let game_changed = record
        .game
        .iter()
        .any(|f| disk.sha256(&f.path).as_deref() != Some(f.sha256.as_str()));
    Recorded {
        version: record.version.clone(),
        missing,
        changed,
        loader,
        game_changed,
    }
}

pub fn read(install: &Path, releases: &[Manifest], latest: &Manifest) -> ModState {
    let mut disk = Disk {
        root: install,
        hashes: HashMap::new(),
    };
    let Some(build) = latest.builds.iter().find(|b| disk.is_build(b, latest.loader.as_ref())) else {
        return ModState::NotSupported;
    };

    let mut best: Option<(&Manifest, usize, usize, usize)> = None;
    for release in releases {
        let (mut matching, mut missing, mut changed) = (0, 0, 0);
        for file in &release.files {
            match disk.sha256(&file.path) {
                None => missing += 1,
                Some(hash) if *hash == file.sha256 => matching += 1,
                Some(_) => changed += 1,
            }
        }
        let present = matching + changed;
        if present > 0 && best.is_none_or(|(_, m, _, _)| matching > m) {
            best = Some((release, matching, missing, changed));
        }
    }
    let Some((installed, matching, missing, changed)) = best else {
        return ModState::NotInstalled;
    };
    let known = matching > 0;
    let loader = match if known { &installed.loader } else { &latest.loader } {
        Some(loader) => disk.loader(loader, build),
        None => LoaderState::NotNeeded,
    };
    let update = (known && latest.version > installed.version).then(|| latest.version.to_string());
    ModState::Installed {
        version: known.then(|| installed.version.to_string()),
        missing,
        changed,
        loader,
        update,
    }
}

struct Disk<'a> {
    root: &'a Path,
    hashes: HashMap<String, Option<String>>,
}

impl Disk<'_> {
    fn sha256(&mut self, path: &str) -> &Option<String> {
        let root = self.root;
        self.hashes
            .entry(path.to_string())
            .or_insert_with(|| sha256_file(&root.join(path)).ok())
    }

    fn other_mods(&mut self, release: &Manifest, record: Option<&InstallRecord>) -> OtherMods {
        let game = self.root;
        let ours = |path: &Path| {
            let mut files = release.files.iter().map(|f| &f.path);
            let mut recorded = record.into_iter().flat_map(|r| r.files.iter().map(|f| &f.path));
            files.any(|f| game.join(f) == path) || recorded.any(|f| game.join(f) == path)
        };
        let mut others = OtherMods::default();
        if let Some(loader) = &release.loader {
            let current = self.sha256(&loader.path).clone();
            let original = self.sha256(&loader.original).clone();
            let stocks: Vec<&str> = release
                .builds
                .iter()
                .flat_map(|b| &b.files)
                .filter(|f| f.path == loader.path)
                .map(|f| f.sha256.as_str())
                .collect();
            let plain = |hash: &str| {
                hash == loader.sha256
                    || stocks.contains(&hash)
                    || KNOWN_PROXIES.contains(&hash)
                    || record.and_then(|r| r.loader.as_ref()).is_some_and(|l| l.sha256 == hash)
            };
            others.loader = if original.as_deref() == Some(ENHANCED_BINK) {
                Some(ForeignLoader::ModManager)
            } else if current.as_deref().is_some_and(|c| !plain(c))
                || original.as_deref().is_some_and(|o| !stocks.contains(&o))
            {
                Some(ForeignLoader::Other)
            } else {
                None
            };
            let build = release.builds.iter().find(|b| self.is_build(b, Some(loader)));
            others.blocked = build.is_some_and(|b| self.loader(loader, b) == LoaderState::Unknown);
            if let Some(dir) = game.join(&loader.path).parent().map(|p| p.join("ASI")) {
                for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                    let path = entry.path();
                    let asi = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("asi"));
                    if asi && !ours(&path) {
                        others.asi.push(entry.file_name().to_string_lossy().into_owned());
                    }
                }
            }
        }
        let dlc = game.join("Game").join(&release.game.part).join("BioGame").join("DLC");
        for entry in fs::read_dir(dlc).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let upper = name.to_ascii_uppercase();
            let modded =
                upper.starts_with("DLC_MOD_") || upper.starts_with("DLC_") && path.join("_metacmm.txt").is_file();
            if modded && path.is_dir() {
                others.dlc.push(name);
            }
        }
        others.asi.sort();
        others.dlc.sort();
        others
    }

    fn is_build(&mut self, build: &GameBuild, loader: Option<&Loader>) -> bool {
        build
            .files
            .iter()
            .filter(|f| loader.is_none_or(|l| f.path != l.path))
            .all(|f| self.sha256(&f.path).as_deref() == Some(f.sha256.as_str()))
    }

    fn loader(&mut self, loader: &Loader, build: &GameBuild) -> LoaderState {
        let stock = build
            .files
            .iter()
            .find(|f| f.path == loader.path)
            .map(|f| f.sha256.as_str());
        let current = self.sha256(&loader.path).clone();
        let original = self.sha256(&loader.original).clone();
        if current.as_deref() == Some(loader.sha256.as_str()) {
            return if original.is_some() {
                LoaderState::Ok
            } else {
                LoaderState::Unknown
            };
        }
        if current.is_some() && current.as_deref() == stock {
            return if original.is_none() || original.as_deref() == stock {
                LoaderState::Undone
            } else {
                LoaderState::Unknown
            };
        }
        if current.is_none() && stock.is_some() && original.as_deref() == stock {
            return LoaderState::Missing;
        }
        if current.is_some() && stock.is_some() && original.as_deref() == stock {
            return LoaderState::Ok;
        }
        let known = current.as_deref().is_some_and(|c| KNOWN_PROXIES.contains(&c));
        if known && original.as_deref() == Some(ENHANCED_BINK) {
            return LoaderState::Ok;
        }
        LoaderState::Unknown
    }
}

pub fn supported_build<'m>(game: &Path, release: &'m Manifest) -> Option<&'m GameBuild> {
    let mut disk = Disk {
        root: game,
        hashes: HashMap::new(),
    };
    release
        .builds
        .iter()
        .find(|b| disk.is_build(b, release.loader.as_ref()))
}

pub fn loader_state(game: &Path, loader: &Loader, build: &GameBuild) -> LoaderState {
    Disk {
        root: game,
        hashes: HashMap::new(),
    }
    .loader(loader, build)
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Channel, Game, KnownFile, ModFile};

    const EXE: &str = "Game/Win64/Game.exe";
    const BINK: &str = "Game/Win64/bink2w64.dll";
    const BINK_ORIGINAL: &str = "Game/Win64/bink2w64_original.dll";
    const MOD: &str = "Game/Win64/ASI/Mod.asi";

    fn hash(data: &str) -> String {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(data.as_bytes()))
    }

    fn release(version: &str) -> Manifest {
        Manifest {
            schema: 1,
            mod_id: "x".into(),
            version: version.parse().unwrap(),
            channel: Channel::Stable,
            released: "2026-10-28".into(),
            commit: "0".repeat(40),
            source: String::new(),
            game: Game {
                id: "me-le".into(),
                part: "ME1".into(),
            },
            builds: vec![GameBuild {
                version: "1".into(),
                files: vec![
                    KnownFile {
                        path: EXE.into(),
                        sha256: hash("exe"),
                    },
                    KnownFile {
                        path: BINK.into(),
                        sha256: hash("stock bink"),
                    },
                ],
            }],
            loader: Some(Loader {
                name: "proxy".into(),
                version: "1".into(),
                path: BINK.into(),
                original: BINK_ORIGINAL.into(),
                sha256: hash("our proxy"),
                url: String::new(),
            }),
            files: vec![ModFile {
                path: MOD.into(),
                sha256: hash(&format!("mod {version}")),
                size: 1,
                url: String::new(),
            }],
            notes: String::new(),
            logs: Vec::new(),
        }
    }

    fn state_of(name: &str, files: &[(&str, &str)]) -> ModState {
        let root = std::env::temp_dir().join(format!("mf-launcher-state-{name}-{}", std::process::id()));
        for (path, data) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        let releases = [release("1.3.0"), release("1.2.0")];
        let state = read(&root, &releases, &releases[0]);
        fs::remove_dir_all(&root).unwrap();
        state
    }

    fn installed(
        version: Option<&str>,
        missing: usize,
        changed: usize,
        loader: LoaderState,
        update: Option<&str>,
    ) -> ModState {
        ModState::Installed {
            version: version.map(Into::into),
            missing,
            changed,
            loader,
            update: update.map(Into::into),
        }
    }

    #[test]
    fn a_patched_game_is_not_supported() {
        assert_eq!(
            state_of("patched", &[(EXE, "patched exe"), (BINK, "stock bink")]),
            ModState::NotSupported
        );
    }

    #[test]
    fn a_clean_game_has_nothing_installed() {
        assert_eq!(
            state_of("clean", &[(EXE, "exe"), (BINK, "stock bink")]),
            ModState::NotInstalled
        );
    }

    #[test]
    fn installed_releases_are_recognized_by_their_files() {
        let game = [(EXE, "exe"), (BINK, "our proxy"), (BINK_ORIGINAL, "stock bink")];
        assert_eq!(
            state_of("latest", &[game[0], game[1], game[2], (MOD, "mod 1.3.0")]),
            installed(Some("1.3.0"), 0, 0, LoaderState::Ok, None)
        );
        assert_eq!(
            state_of("older", &[game[0], game[1], game[2], (MOD, "mod 1.2.0")]),
            installed(Some("1.2.0"), 0, 0, LoaderState::Ok, Some("1.3.0"))
        );
    }

    #[test]
    fn a_file_check_undoes_the_loader() {
        let game = [
            (EXE, "exe"),
            (BINK, "stock bink"),
            (BINK_ORIGINAL, "stock bink"),
            (MOD, "mod 1.3.0"),
        ];
        assert_eq!(
            state_of("undone", &game),
            installed(Some("1.3.0"), 0, 0, LoaderState::Undone, None)
        );
    }

    #[test]
    fn another_loader_is_fine_with_the_stock_file_renamed() {
        let game = [
            (EXE, "exe"),
            (BINK, "their proxy"),
            (BINK_ORIGINAL, "stock bink"),
            (MOD, "mod 1.3.0"),
        ];
        assert_eq!(
            state_of("other", &game),
            installed(Some("1.3.0"), 0, 0, LoaderState::Ok, None)
        );
        let unknown = [(EXE, "exe"), (BINK, "their proxy"), (MOD, "mod 1.3.0")];
        assert_eq!(
            state_of("unknown", &unknown),
            installed(Some("1.3.0"), 0, 0, LoaderState::Unknown, None)
        );
    }

    fn recorded_state(name: &str, files: &[(&str, &str)]) -> Recorded {
        use crate::record::RecordedLoader;
        let root = std::env::temp_dir().join(format!("mf-launcher-recorded-{name}-{}", std::process::id()));
        for (path, data) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        let record = InstallRecord {
            version: "1.2.0".into(),
            files: vec![KnownFile {
                path: MOD.into(),
                sha256: hash("mod 1.2.0"),
            }],
            loader: Some(RecordedLoader {
                path: BINK.into(),
                original: BINK_ORIGINAL.into(),
                sha256: hash("our proxy"),
                stock: String::new(),
            }),
            dirs: Vec::new(),
            logs: Vec::new(),
            game: Vec::new(),
            kept_loader: None,
        };
        let state = from_record(&root, &record);
        let _ = fs::remove_dir_all(&root);
        state
    }

    #[test]
    fn the_record_alone_tells_missing_and_changed_files() {
        let fine = [(BINK, "our proxy"), (BINK_ORIGINAL, "stock bink"), (MOD, "mod 1.2.0")];
        let state = recorded_state("fine", &fine);
        assert_eq!(
            (state.missing, state.changed, state.loader),
            (0, 0, Some(LoaderState::Ok))
        );
        assert!(!state.game_changed);
        let changed = [(BINK, "our proxy"), (BINK_ORIGINAL, "stock bink"), (MOD, "edited")];
        assert_eq!(recorded_state("changed", &changed).changed, 1);
        assert_eq!(recorded_state("missing", &fine[..2]).missing, 1);
    }

    #[test]
    fn the_record_alone_tells_a_game_update_and_a_kept_loader_undone() {
        let root = std::env::temp_dir().join(format!("mf-launcher-recorded-more-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let files = [
            (EXE, "patched exe"),
            (BINK, "stock bink"),
            (BINK_ORIGINAL, "stock bink"),
            (MOD, "mod 1.2.0"),
        ];
        for (path, data) in files {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), data).unwrap();
        }
        let record = InstallRecord {
            version: "1.2.0".into(),
            files: vec![KnownFile {
                path: MOD.into(),
                sha256: hash("mod 1.2.0"),
            }],
            loader: None,
            dirs: Vec::new(),
            logs: Vec::new(),
            game: vec![KnownFile {
                path: EXE.into(),
                sha256: hash("exe"),
            }],
            kept_loader: Some(crate::record::KeptLoader {
                path: BINK.into(),
                original: BINK_ORIGINAL.into(),
                stock: String::new(),
            }),
        };
        let state = from_record(&root, &record);
        assert!(state.game_changed);
        assert_eq!(
            state.loader,
            Some(LoaderState::Undone),
            "a file check undid the loader that was there"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_record_alone_tells_an_undone_loader() {
        let undone = [(BINK, "stock bink"), (BINK_ORIGINAL, "stock bink"), (MOD, "mod 1.2.0")];
        assert_eq!(recorded_state("undone", &undone).loader, Some(LoaderState::Undone));
        let gone = [(BINK_ORIGINAL, "stock bink"), (MOD, "mod 1.2.0")];
        assert_eq!(recorded_state("gone", &gone).loader, Some(LoaderState::Missing));
        let no_original = [(BINK, "our proxy"), (MOD, "mod 1.2.0")];
        assert_eq!(
            recorded_state("no-original", &no_original).loader,
            Some(LoaderState::Unknown)
        );
    }

    #[test]
    fn a_missing_loader_with_the_games_own_file_is_repairable() {
        let game = [(EXE, "exe"), (BINK_ORIGINAL, "stock bink"), (MOD, "mod 1.3.0")];
        assert_eq!(
            state_of("missing", &game),
            installed(Some("1.3.0"), 0, 0, LoaderState::Missing, None)
        );
        let neither = [(EXE, "exe"), (MOD, "mod 1.3.0")];
        assert_eq!(
            state_of("neither", &neither),
            installed(Some("1.3.0"), 0, 0, LoaderState::Unknown, None)
        );
    }

    #[test]
    fn our_loader_without_the_games_own_file_isnt_ok() {
        let game = [(EXE, "exe"), (BINK, "our proxy"), (MOD, "mod 1.3.0")];
        assert_eq!(
            state_of("no-original", &game),
            installed(Some("1.3.0"), 0, 0, LoaderState::Unknown, None)
        );
    }

    #[test]
    fn mod_managers_setup_is_a_loader_we_know_and_another_mod() {
        let root = std::env::temp_dir().join(format!("mf-launcher-state-mm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Game/Win64/ASI")).unwrap();
        fs::write(root.join(EXE), "exe").unwrap();
        fs::write(root.join("Game/Win64/ASI/Other.asi"), "another mod").unwrap();
        fs::create_dir_all(root.join("Game/ME1/BioGame/DLC/DLC_MOD_Something")).unwrap();
        fs::create_dir_all(root.join("Game/ME1/BioGame/DLC/DLC_UNC")).unwrap();
        let release = release("1.3.0");
        let mut disk = Disk {
            root: &root,
            hashes: HashMap::new(),
        };
        disk.hashes.insert(BINK.into(), Some(KNOWN_PROXIES[9].into()));
        disk.hashes.insert(BINK_ORIGINAL.into(), Some(ENHANCED_BINK.into()));
        assert_eq!(
            disk.loader(release.loader.as_ref().unwrap(), &release.builds[0]),
            LoaderState::Ok,
            "a loader we know: reused as it is"
        );
        let others = disk.other_mods(&release, None);
        assert_eq!(others.loader, Some(ForeignLoader::ModManager));
        assert_eq!(others.asi, ["Other.asi"]);
        assert_eq!(others.dlc, ["DLC_MOD_Something"]);
        assert!(!others.blocked);
        disk.hashes.insert(BINK.into(), Some(hash("someone's proxy")));
        let state = disk.loader(release.loader.as_ref().unwrap(), &release.builds[0]);
        assert_eq!(state, LoaderState::Unknown);
        assert!(disk.other_mods(&release, None).blocked);
        disk.hashes.insert(BINK.into(), Some(hash("stock bink")));
        let state = disk.loader(release.loader.as_ref().unwrap(), &release.builds[0]);
        assert_eq!(
            state,
            LoaderState::Unknown,
            "Repair can't put ours in: the game's file would be lost"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_clean_game_has_no_other_mods() {
        let root = std::env::temp_dir().join(format!("mf-launcher-state-no-others-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (path, data) in [
            (EXE, "exe"),
            (BINK, "our proxy"),
            (BINK_ORIGINAL, "stock bink"),
            (MOD, "mod 1.3.0"),
        ] {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), data).unwrap();
        }
        fs::create_dir_all(root.join("Game/ME1/BioGame/DLC/DLC_UNC")).unwrap();
        fs::create_dir_all(root.join("Game/ME1/BioGame/DLC/xDLC_MOD_Off")).unwrap();
        assert!(!other_mods(&root, &release("1.3.0"), None).any());
        let mut two_builds = release("1.3.0");
        let mut other = two_builds.builds[0].clone();
        other.files[1].sha256 = hash("another build's bink");
        two_builds.builds.insert(0, other);
        assert!(!other_mods(&root, &two_builds, None).any());
        let mut newer_pin = release("1.3.0");
        newer_pin.loader.as_mut().unwrap().sha256 = KNOWN_PROXIES[11].into();
        let mut disk = Disk {
            root: &root,
            hashes: HashMap::new(),
        };
        disk.hashes.insert(BINK.into(), Some(KNOWN_PROXIES[12].into()));
        assert!(!disk.other_mods(&newer_pin, None).any());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn changed_mod_files_need_repair() {
        let game = [
            (EXE, "exe"),
            (BINK, "our proxy"),
            (BINK_ORIGINAL, "stock bink"),
            (MOD, "something else"),
        ];
        assert_eq!(state_of("changed", &game), installed(None, 0, 1, LoaderState::Ok, None));
    }
}
