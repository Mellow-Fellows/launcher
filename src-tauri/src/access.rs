// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::fs;
use std::path::{Path, PathBuf};

use crate::manifest::{Part, part_folder};
use crate::record::InstallRecord;

pub fn release_paths<'m>(parts: &[&'m Part]) -> Vec<&'m str> {
    parts
        .iter()
        .flat_map(|part| {
            let files = part.files.iter().map(|f| &f.path);
            files.chain(part.loader.iter().flat_map(|l| [&l.path, &l.original]))
        })
        .map(String::as_str)
        .collect()
}

pub fn record_paths(record: &InstallRecord) -> Vec<&str> {
    let files = record.files.iter().map(|f| &f.path);
    let loaders = record.loaders.iter().flat_map(|l| [&l.path, &l.original]);
    files.chain(loaders).chain(&record.dirs).map(String::as_str).collect()
}

pub fn target_dirs(game: &Path, paths: &[&str]) -> Vec<PathBuf> {
    let mut parts: Vec<(&str, Vec<&str>)> = Vec::new();
    for path in paths {
        let folder = part_folder(path);
        match parts.iter_mut().find(|(f, _)| *f == folder) {
            Some((_, paths)) => paths.push(path),
            None => parts.push((folder, vec![path])),
        }
    }
    parts
        .iter()
        .filter(|(folder, _)| game.join(folder).is_dir())
        .map(|(_, paths)| target_dir(game, paths))
        .collect()
}

fn target_dir(game: &Path, paths: &[&str]) -> PathBuf {
    let parents: Vec<Vec<&str>> = paths
        .iter()
        .map(|p| {
            let mut parts: Vec<&str> = p.split('/').collect();
            parts.pop();
            parts
        })
        .collect();
    let mut common = parents.first().cloned().unwrap_or_default();
    for parts in &parents[1.min(parents.len())..] {
        let same = common.iter().zip(parts).take_while(|(a, b)| a == b).count();
        common.truncate(same);
    }
    let mut dir = game.join(common.join("/"));
    while !dir.is_dir() && dir != game {
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => break,
        }
    }
    dir
}

pub fn writable(dir: &Path) -> bool {
    let probe = dir.join(".mf-write-test");
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(e) => e.kind() != std::io::ErrorKind::PermissionDenied,
    }
}

#[cfg(windows)]
pub fn grant(dir: &Path) -> Result<(), String> {
    let sid = current_user_sid()?;
    let params = format!("\"{}\" /grant \"*{sid}:(OI)(CI)M\"", dir.display());
    match run_elevated("icacls.exe", &params)? {
        0 => Ok(()),
        code => Err(format!("Windows' permission tool (icacls) stopped with code {code}")),
    }
}

#[cfg(not(windows))]
pub fn grant(dir: &Path) -> Result<(), String> {
    Err(format!(
        "The launcher can't write to {}: make that folder writable for your user.",
        dir.display()
    ))
}

#[cfg(windows)]
fn current_user_sid() -> Result<String, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let failed = || "couldn't tell which Windows user this is".to_string();
    let mut token: HANDLE = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(failed());
    }
    let mut buffer = [0u64; 32];
    let mut length = 0u32;
    let ok = unsafe {
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
        );
        CloseHandle(token);
        ok
    };
    if ok == 0 {
        return Err(failed());
    }
    let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut text: *mut u16 = std::ptr::null_mut();
    let sid = unsafe {
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(failed());
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        sid
    };
    Some(sid)
        .filter(|sid| sid.starts_with("S-1-") && sid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .ok_or_else(failed)
}

#[cfg(windows)]
fn run_elevated(program: &str, params: &str) -> Result<u32, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file, params) = (wide("runas"), wide(program), wide(params));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = SW_HIDE;
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        let error = unsafe { GetLastError() };
        return Err(if error == ERROR_CANCELLED {
            "cancelled".into()
        } else {
            format!("Windows didn't start its permission tool (error {error})")
        });
    }
    let mut code = 0u32;
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Channel, GameBuild, KnownFile, Loader, Manifest, ModFile};

    fn release(files: &[&str]) -> Manifest {
        Manifest {
            mod_id: "x".into(),
            version: "1.0.0".parse().unwrap(),
            channel: Channel::Stable,
            released: String::new(),
            commit: String::new(),
            source: String::new(),
            game_id: "me-le".into(),
            parts: vec![Part {
                part: "ME1".into(),
                builds: vec![GameBuild {
                    version: "1".into(),
                    files: vec![KnownFile {
                        path: "a".into(),
                        sha256: String::new(),
                    }],
                }],
                loader: Some(Loader {
                    name: String::new(),
                    version: String::new(),
                    path: "Game/ME1/Binaries/Win64/bink2w64.dll".into(),
                    original: "Game/ME1/Binaries/Win64/bink2w64_original.dll".into(),
                    sha256: String::new(),
                    url: String::new(),
                }),
                files: files
                    .iter()
                    .map(|p| ModFile {
                        path: p.to_string(),
                        sha256: String::new(),
                        size: 0,
                        url: String::new(),
                    })
                    .collect(),
                logs: Vec::new(),
            }],
            notes: String::new(),
        }
    }

    #[test]
    fn the_folder_holding_everything_the_release_writes() {
        let game = std::env::temp_dir().join(format!("mf-launcher-access-{}", std::process::id()));
        fs::create_dir_all(game.join("Game/ME1/Binaries/Win64")).unwrap();
        let r = release(&[
            "Game/ME1/Binaries/Win64/ASI/MECoopLoader.asi",
            "Game/ME1/Binaries/Win64/MECoop/modules/MECoopMod.dll",
        ]);
        assert_eq!(
            target_dir(&game, &release_paths(&[&r.parts[0]])),
            game.join("Game/ME1/Binaries/Win64")
        );
        let deeper = release(&[
            "Game/ME1/Binaries/Win64/ASI/New/x.asi",
            "Game/ME1/Binaries/Win64/ASI/New/y.asi",
        ]);
        let mut only_files = deeper.clone();
        only_files.parts[0].loader = None;
        assert_eq!(
            target_dir(&game, &release_paths(&[&only_files.parts[0]])),
            game.join("Game/ME1/Binaries/Win64")
        );
        assert!(writable(&game));
        fs::remove_dir_all(&game).unwrap();
    }

    #[test]
    fn a_record_writes_into_the_same_folder_as_its_release() {
        use crate::record::RecordedLoader;
        let game = std::env::temp_dir().join(format!("mf-launcher-access-record-{}", std::process::id()));
        fs::create_dir_all(game.join("Game/ME1/Binaries/Win64")).unwrap();
        let r = release(&[
            "Game/ME1/Binaries/Win64/ASI/MECoopLoader.asi",
            "Game/ME1/Binaries/Win64/MECoop/modules/MECoopMod.dll",
        ]);
        let loader = r.parts[0].loader.as_ref().unwrap();
        let record = InstallRecord {
            version: "1.0.0".into(),
            files: r.parts[0]
                .files
                .iter()
                .map(|f| KnownFile {
                    path: f.path.clone(),
                    sha256: String::new(),
                })
                .collect(),
            loaders: vec![RecordedLoader {
                path: loader.path.clone(),
                original: loader.original.clone(),
                sha256: String::new(),
                stock: String::new(),
            }],
            dirs: vec![
                "Game/ME1/Binaries/Win64/ASI".into(),
                "Game/ME1/Binaries/Win64/MECoop".into(),
                "Game/ME1/Binaries/Win64/MECoop/modules".into(),
            ],
            logs: Vec::new(),
            game: Vec::new(),
            kept_loaders: Vec::new(),
        };
        assert_eq!(
            target_dir(&game, &record_paths(&record)),
            target_dir(&game, &release_paths(&[&r.parts[0]]))
        );
        let only_dirs = InstallRecord {
            files: Vec::new(),
            loaders: Vec::new(),
            ..record
        };
        assert_eq!(
            target_dir(&game, &record_paths(&only_dirs)),
            game.join("Game/ME1/Binaries/Win64")
        );
        fs::remove_dir_all(&game).unwrap();
    }

    #[test]
    fn each_part_of_the_game_is_a_folder_of_its_own() {
        let game = std::env::temp_dir().join(format!("mf-launcher-access-parts-{}", std::process::id()));
        let win64 = |part: &str| format!("Game/{part}/Binaries/Win64");
        for part in ["ME1", "ME2", "ME3"] {
            fs::create_dir_all(game.join(win64(part))).unwrap();
        }
        let paths: Vec<String> = ["ME1", "ME2", "ME3"]
            .iter()
            .flat_map(|p| ["ASI/M.asi", "bink2w64.dll"].map(|f| format!("{}/{f}", win64(p))))
            .collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        assert_eq!(
            target_dirs(&game, &paths),
            [win64("ME1"), win64("ME2"), win64("ME3")].map(|p| game.join(p))
        );
        fs::remove_dir_all(game.join("Game/ME3")).unwrap();
        assert_eq!(
            target_dirs(&game, &paths),
            [win64("ME1"), win64("ME2")].map(|p| game.join(p))
        );
        fs::remove_dir_all(&game).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_folder_isnt_writable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mf-launcher-readonly-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let root = nix_is_root();
        assert_eq!(writable(&dir), root, "root can write anywhere");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    fn nix_is_root() -> bool {
        std::env::var("USER").is_ok_and(|u| u == "root")
    }
}
