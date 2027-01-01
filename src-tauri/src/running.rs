// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::path::Path;

pub fn running(install: &Path, relatives: &[&str]) -> Vec<bool> {
    imp::running(install, relatives)
}

#[cfg(target_os = "linux")]
mod imp {
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    pub fn running(install: &Path, relatives: &[&str]) -> Vec<bool> {
        use std::os::unix::fs::MetadataExt;
        let mut found = vec![false; relatives.len()];
        let Ok(install) = fs::canonicalize(install) else {
            return found;
        };
        struct Wanted {
            path: Vec<u8>,
            tail: Vec<u8>,
            inode: Option<String>,
        }
        let wanted: Vec<Wanted> = relatives
            .iter()
            .map(|relative| {
                let exe = install.join(relative);
                Wanted {
                    path: exe.as_os_str().as_bytes().to_vec(),
                    tail: format!("/{relative}").into_bytes(),
                    inode: fs::metadata(&exe).map(|m| m.ino().to_string()).ok(),
                }
            })
            .collect();
        let is = |line: &[u8], exe: &Wanted| {
            line.ends_with(&exe.path)
                || line.ends_with(&exe.tail)
                    && String::from_utf8_lossy(line).split_whitespace().nth(4) == exe.inode.as_deref()
        };
        for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
            if !entry.file_name().as_bytes().iter().all(u8::is_ascii_digit) {
                continue;
            }
            let Ok(exe) = fs::read_link(entry.path().join("exe")) else {
                continue;
            };
            if !exe
                .file_name()
                .is_some_and(|n| n.as_bytes().windows(4).any(|w| w == b"wine"))
            {
                continue;
            }
            let Ok(maps) = fs::read(entry.path().join("maps")) else {
                continue;
            };
            for line in maps.split(|&b| b == b'\n') {
                for (exe, found) in wanted.iter().zip(&mut found) {
                    *found = *found || is(line, exe);
                }
            }
            if found.iter().all(|f| *f) {
                break;
            }
        }
        found
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    pub fn running(install: &Path, relatives: &[&str]) -> Vec<bool> {
        relatives.iter().map(|relative| runs(install, relative)).collect()
    }

    fn runs(install: &Path, relative: &str) -> bool {
        let resolved = |path: &Path| {
            std::fs::canonicalize(path)
                .unwrap_or_else(|_| path.to_path_buf())
                .to_string_lossy()
                .to_lowercase()
        };
        let wanted = resolved(&install.join(relative.replace('/', "\\")));
        let Some(name) = relative.rsplit('/').next() else {
            return false;
        };
        let text = |wide: &[u16]| OsString::from_wide(wide).to_string_lossy().to_lowercase();
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut found = false;
            let mut more = Process32FirstW(snapshot, &mut entry) != 0;
            while more && !found {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                if text(&entry.szExeFile[..len]) == name.to_lowercase() {
                    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                    if process.is_null() {
                        found = true;
                    } else {
                        let mut path = vec![0u16; 32768];
                        let mut size = path.len() as u32;
                        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size) != 0;
                        let image = std::path::PathBuf::from(OsString::from_wide(&path[..size as usize]));
                        found = !ok || resolved(&image) == wanted;
                        CloseHandle(process);
                    }
                }
                more = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
            found
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use std::path::Path;

    pub fn running(_install: &Path, relatives: &[&str]) -> Vec<bool> {
        vec![false; relatives.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(install: &Path, relative: &str) -> bool {
        super::running(install, &[relative])[0]
    }

    #[test]
    fn a_game_that_doesnt_run_isnt_running() {
        let install = std::env::temp_dir().join("mf-launcher-no-game");
        assert!(!running(&install, "Game/ME1/Binaries/Win64/MassEffect1.exe"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_wine_process_mapping_the_games_exe_is_running() {
        use std::process::{Command, Stdio};
        let Some(python) = std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|dir| dir.join("python3"))
                .find(|p| p.is_file())
        }) else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("mf-launcher-running-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let relative = "Game/ME1/Binaries/Win64/MassEffect1.exe";
        std::fs::create_dir_all(dir.join(relative).parent().unwrap()).unwrap();
        std::fs::write(dir.join(relative), vec![0u8; 4096]).unwrap();
        let wine = dir.join("wine64-preloader");
        std::fs::copy(std::fs::canonicalize(python).unwrap(), &wine).unwrap();
        let script = "import mmap, sys; f = open(sys.argv[1], 'rb'); m = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ); \
                      print('mapped', flush=True); sys.stdin.read()";
        let mut child = Command::new(&wine)
            .args(["-c", script, &dir.join(relative).display().to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
        let found = running(&dir, relative);
        let elsewhere = running(&dir, "Game/ME2/Binaries/Win64/MassEffect2.exe");
        let each = super::running(&dir, &["Game/ME2/Binaries/Win64/MassEffect2.exe", relative]);
        let mounted = std::env::temp_dir().join(format!("mf-launcher-running-mounted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&mounted);
        std::fs::create_dir_all(mounted.join(relative).parent().unwrap()).unwrap();
        std::fs::hard_link(dir.join(relative), mounted.join(relative)).unwrap();
        let through_mount = running(&mounted, relative);
        std::fs::remove_dir_all(&mounted).unwrap();
        let other_install = std::env::temp_dir().join(format!("mf-launcher-running-other-{}", std::process::id()));
        std::fs::create_dir_all(other_install.join(relative).parent().unwrap()).unwrap();
        let other = running(&other_install, relative);
        std::fs::remove_dir_all(&other_install).unwrap();
        drop(child.stdin.take());
        child.wait().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(line.trim(), "mapped");
        assert!(found, "the game's exe, mapped by a Wine process");
        assert!(through_mount, "the same exe seen under another path");
        assert_eq!(each, [false, true], "each by itself, asked together");
        assert!(!elsewhere, "another game's exe isn't running");
        assert!(!other, "the same game in another install isn't running");
    }

    #[test]
    #[ignore]
    fn running_here() {
        let install = std::env::var_os("MF_GAME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        println!(
            "running: {}",
            running(&install, "Game/ME1/Binaries/Win64/MassEffect1.exe")
        );
    }
}
