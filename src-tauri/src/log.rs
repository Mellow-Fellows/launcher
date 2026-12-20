// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_SIZE: u64 = 1024 * 1024;

static FILE: Mutex<Option<File>> = Mutex::new(None);

macro_rules! log {
    ($($arg:tt)+) => {
        $crate::log::write(format_args!($($arg)+))
    };
}

pub fn files(dir: &Path) -> [PathBuf; 2] {
    [dir.join("launcher.log"), dir.join("launcher.old.log")]
}

pub fn init(dir: &Path) {
    let [path, old] = files(dir);
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_SIZE) {
        let _ = fs::rename(&path, &old);
    }
    let file = fs::create_dir_all(dir).and_then(|_| OpenOptions::new().create(true).append(true).open(&path));
    match file {
        Ok(file) => *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(file),
        Err(e) => eprintln!("{}: {e}", path.display()),
    }
}

pub fn write(args: std::fmt::Arguments) {
    let line = format!("{} {}\n", now(), scrub(&args.to_string()));
    if cfg!(debug_assertions) {
        eprint!("{line}");
    }
    if let Some(file) = FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn scrub(text: &str) -> String {
    static HOME: OnceLock<Option<String>> = OnceLock::new();
    let home = HOME.get_or_init(|| {
        let home = dirs::home_dir().filter(|h| h.parent().is_some())?;
        Some(home.display().to_string().trim_end_matches(['/', '\\']).to_string())
    });
    match home {
        Some(home) => replace_home(text, home),
        None => text.to_string(),
    }
}

fn replace_home(text: &str, home: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(home) {
        let after = &rest[at + home.len()..];
        out.push_str(&rest[..at]);
        let whole = after
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || "-_.".contains(c)));
        out.push_str(if whole { "~" } else { home });
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let words = cause.to_string();
        if !text.contains(&words) {
            text = format!("{text}: {words}");
        }
        source = cause.source();
    }
    text
}

pub fn stamp(secs: u64) -> String {
    let (y, m, d, h, min, _) = utc(secs);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{min:02} UTC")
}

fn now() -> String {
    let (y, m, d, h, min, s) = utc(unix_now());
    format!("{y:04}-{m:02}-{d:02} {h:02}:{min:02}:{s:02} UTC")
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn utc(secs: u64) -> (i64, u32, u32, u64, u64, u64) {
    let (days, rest) = ((secs / 86400) as i64, secs % 86400);
    let (y, m, d) = civil_from_days(days);
    (y, m, d, rest / 3600, rest % 3600 / 60, rest % 60)
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20389), (2025, 10, 28));
        assert_eq!(civil_from_days(11016), (2000, 2, 29));
        assert_eq!(utc(20389 * 86400 + 3661), (2025, 10, 28, 1, 1, 1));
    }

    #[test]
    fn the_home_folder_becomes_a_tilde() {
        let home = "/home/bob";
        assert_eq!(replace_home("/home/bob/Games/ME: denied", home), "~/Games/ME: denied");
        assert_eq!(replace_home("in /home/bob", home), "in ~");
        assert_eq!(
            replace_home("/home/bobby/x and /home/bob.x", home),
            "/home/bobby/x and /home/bob.x"
        );
        assert_eq!(replace_home("/opt/games", home), "/opt/games");
        let windows = r"C:\Users\bob";
        assert_eq!(
            replace_home(r"C:\Users\bob\AppData\Local\x", windows),
            r"~\AppData\Local\x"
        );
    }

    #[test]
    fn causes_are_listed_once() {
        let inner = std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out");
        let outer = std::io::Error::other(Wrapped(inner));
        assert_eq!(causes(&outer), "wrapped: timed out");
    }

    #[derive(Debug)]
    struct Wrapped(std::io::Error);

    impl std::fmt::Display for Wrapped {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("wrapped")
        }
    }

    impl std::error::Error for Wrapped {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }
}
