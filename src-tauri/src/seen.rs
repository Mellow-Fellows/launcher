// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

const SETTLED: Duration = Duration::from_secs(2);

static HASHES: Seen<String> = Seen::new();
static VERSIONS: Seen<Option<String>> = Seen::new();
static BIOWARE: Seen<Vec<(String, String)>> = Seen::new();
static FRESH: AtomicUsize = AtomicUsize::new(0);

#[derive(PartialEq)]
struct Stamp {
    size: u64,
    modified: SystemTime,
    changed: Option<(i64, i64)>,
}

impl Stamp {
    fn of(path: &Path) -> Option<Stamp> {
        let meta = fs::metadata(path).ok()?;
        #[cfg(unix)]
        let changed = {
            use std::os::unix::fs::MetadataExt;
            Some((meta.ctime(), meta.ctime_nsec()))
        };
        #[cfg(not(unix))]
        let changed = {
            let created = meta.created().ok();
            let since = created.and_then(|c| c.duration_since(SystemTime::UNIX_EPOCH).ok());
            since.map(|s| (s.as_secs() as i64, i64::from(s.subsec_nanos())))
        };
        Some(Stamp {
            size: meta.len(),
            modified: meta.modified().ok()?,
            changed,
        })
    }

    fn settled(&self) -> bool {
        self.modified.elapsed().is_ok_and(|age| age > SETTLED)
    }
}

struct Seen<T>(Mutex<Option<HashMap<PathBuf, (Stamp, T)>>>);

impl<T: Clone> Seen<T> {
    const fn new() -> Seen<T> {
        Seen(Mutex::new(None))
    }

    fn files<R>(&self, with: impl FnOnce(&mut HashMap<PathBuf, (Stamp, T)>) -> R) -> R {
        let mut files = self.0.lock().unwrap_or_else(|e| e.into_inner());
        with(files.get_or_insert_default())
    }

    fn get(&self, path: &Path, read: impl FnOnce(&Path) -> Option<T>) -> Option<T> {
        if FRESH.load(Ordering::SeqCst) > 0 {
            return read(path);
        }
        let before = Stamp::of(path)?;
        let known = self.files(|f| f.get(path).filter(|(s, _)| *s == before).map(|(_, v)| v.clone()));
        if known.is_some() {
            return known;
        }
        let value = read(path)?;
        if before.settled() && Stamp::of(path).is_some_and(|after| after == before) {
            self.files(|f| f.insert(path.to_path_buf(), (before, value.clone())));
        }
        Some(value)
    }
}

pub fn sha256(path: &Path) -> Option<String> {
    HASHES.get(path, |p| crate::state::sha256_file(p).ok())
}

pub fn version(path: &Path, read: impl FnOnce(&[u8]) -> Option<String>) -> Option<String> {
    VERSIONS.get(path, |p| Some(read(&fs::read(p).ok()?))).flatten()
}

pub fn bioware_dirs(
    path: &Path,
    read: impl FnOnce(&Path) -> Option<Vec<(String, String)>>,
) -> Option<Vec<(String, String)>> {
    BIOWARE.get(path, read)
}

pub fn forget() {
    HASHES.files(HashMap::clear);
    VERSIONS.files(HashMap::clear);
    BIOWARE.files(HashMap::clear);
}

pub struct Fresh(());

impl Fresh {
    pub fn new() -> Fresh {
        FRESH.fetch_add(1, Ordering::SeqCst);
        Fresh(())
    }
}

impl Drop for Fresh {
    fn drop(&mut self) {
        forget();
        FRESH.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_stamp_differs_by_size_time_and_change() {
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let stamp = |size, modified, changed| Stamp {
            size,
            modified: at(modified),
            changed: Some((changed, 0)),
        };
        assert!(stamp(1, 2, 3) == stamp(1, 2, 3));
        for other in [stamp(9, 2, 3), stamp(1, 9, 3), stamp(1, 2, 9)] {
            assert!(stamp(1, 2, 3) != other);
        }
        assert!(stamp(1, 2, 3).settled());
        let ahead = Stamp {
            modified: SystemTime::now() + Duration::from_secs(3600),
            ..stamp(1, 2, 3)
        };
        assert!(!ahead.settled(), "a time ahead of the clock");
    }

    #[test]
    fn a_file_is_read_again_only_when_it_changed() {
        let dir = std::env::temp_dir().join(format!("mf-launcher-seen-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.exe");
        let hour = Duration::from_secs(3600);
        let write = |text: &str, modified: SystemTime| {
            fs::write(&path, text).unwrap();
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(modified).unwrap();
        };
        let seen: Seen<String> = Seen::new();
        let reads = Cell::new(0);
        let get = || {
            seen.get(&path, |p| {
                reads.set(reads.get() + 1);
                fs::read_to_string(p).ok()
            })
        };
        assert_eq!((get(), reads.get()), (None, 0), "not there");

        let old = SystemTime::now() - hour;
        write("one", old);
        assert_eq!((get().as_deref(), reads.get()), (Some("one"), 1));
        assert_eq!((get().as_deref(), reads.get()), (Some("one"), 1), "remembered");
        write("two", old + Duration::from_secs(1));
        assert_eq!((get().as_deref(), reads.get()), (Some("two"), 2), "another time");
        write("three", old + Duration::from_secs(1));
        assert_eq!((get().as_deref(), reads.get()), (Some("three"), 3), "another size");

        write("four", SystemTime::now());
        assert_eq!((get().as_deref(), reads.get()), (Some("four"), 4));
        assert_eq!((get().as_deref(), reads.get()), (Some("four"), 5));

        write("five", old);
        assert_eq!((get().as_deref(), reads.get()), (Some("five"), 6));
        let fresh = Fresh::new();
        assert_eq!((get().as_deref(), reads.get()), (Some("five"), 7));
        drop(fresh);

        fs::remove_file(&path).unwrap();
        assert_eq!((get(), reads.get()), (None, 7), "gone");

        write("six", old);
        assert!(sha256(&path).is_some());
        assert!(HASHES.files(|f| f.contains_key(&path)));
        drop(Fresh::new());
        assert!(!HASHES.files(|f| f.contains_key(&path)));
        fs::remove_dir_all(&dir).unwrap();
    }
}
