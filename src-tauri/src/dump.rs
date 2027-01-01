// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const MAX_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
const MAX_DUMPS: usize = 3;

const MAX_ITEMS: u32 = 4096;
const MAX_STACK: usize = 1024 * 1024;
const MAX_STACKS: usize = 32 * 1024 * 1024;
const MAX_RANGES: u64 = 1024 * 1024;
const MAX_OUTPUT: usize = 64 * 1024 * 1024;

const SIGNATURE: u32 = u32::from_le_bytes(*b"MDMP");
const HEADER: usize = 32;
const DIRECTORY_ENTRY: usize = 12;
const THREADS: u32 = 3;
const MODULES: u32 = 4;
const MEMORY: u32 = 5;
const EXCEPTION: u32 = 6;
const SYSTEM: u32 = 7;
const MEMORY64: u32 = 9;
const THREAD_SIZE: usize = 48;
const MODULE_SIZE: usize = 108;
const EXCEPTION_SIZE: usize = 168;
const SYSTEM_SIZE: usize = 56;
const CONTEXT_SIZE: usize = 1232;
const CONTEXT_RSP: usize = 0x98;
const AMD64: u16 = 9;

pub struct CrashDump {
    pub name: String,
    pub data: Vec<u8>,
}

fn folder() -> Option<PathBuf> {
    if cfg!(debug_assertions)
        && let Some(dir) = std::env::var_os("MF_DUMPS_DIR")
    {
        return Some(PathBuf::from(dir));
    }
    if cfg!(windows) {
        dirs::data_local_dir().map(|d| d.join("CrashDumps"))
    } else {
        None
    }
}

pub fn recent(exes: &[&str]) -> Vec<CrashDump> {
    folder().map_or_else(Vec::new, |dir| recent_in(&dir, exes, SystemTime::now()))
}

fn recent_in(dir: &Path, exes: &[&str], now: SystemTime) -> Vec<CrashDump> {
    let mut found: Vec<(SystemTime, String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(modified) = meta.modified() else { continue };
        let recent = now.duration_since(modified).is_ok_and(|age| age <= MAX_AGE) || modified > now;
        if meta.is_file() && recent && exes.iter().any(|exe| is_dump_of(&name, exe)) {
            found.push((modified, name, entry.path()));
        }
    }
    found.sort_by(|a, b| b.cmp(a));
    let small = |(_, name, path): (SystemTime, String, PathBuf)| match File::open(&path)
        .map_err(|e| e.to_string())
        .and_then(|mut f| reduce(&mut f))
    {
        Ok(data) => Some(CrashDump { name, data }),
        Err(e) => {
            log!("crash dump {name} left out: {e}");
            None
        }
    };
    found.into_iter().filter_map(small).take(MAX_DUMPS).collect()
}

fn is_dump_of(name: &str, exe: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.strip_prefix(&exe.to_ascii_lowercase())
        .and_then(|rest| rest.strip_suffix(".dmp"))
        .is_some_and(|rest| {
            rest.contains('.') && rest.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '(' | ')'))
        })
}

pub fn reduce(file: &mut (impl Read + Seek)) -> Result<Vec<u8>, String> {
    let header = read(file, 0, HEADER)?;
    if u32_at(&header, 0) != SIGNATURE {
        return Err("not a minidump".into());
    }
    let count = items(u32_at(&header, 8))?;
    let directory = read(file, u32_at(&header, 12).into(), count * DIRECTORY_ENTRY)?;
    let stream = |kind: u32| {
        directory
            .as_chunks::<DIRECTORY_ENTRY>()
            .0
            .iter()
            .find(|e| u32_at(&e[..], 0) == kind)
            .map(|e| u64::from(u32_at(e, 8)))
    };

    let mut system = read(file, stream(SYSTEM).ok_or("no system information")?, SYSTEM_SIZE)?;
    if u16::from_le_bytes([system[0], system[1]]) != AMD64 {
        return Err("not a 64-bit game's".into());
    }

    let streams = [SYSTEM, MODULES, THREADS, MEMORY, EXCEPTION];
    let mut out = vec![0; HEADER + streams.len() * DIRECTORY_ENTRY];
    let mut places = Vec::new();

    let service_pack = text(file, u32_at(&system, 24))?;
    put(&mut system, 24, append(&mut out, &service_pack)?);
    places.push((append(&mut out, &system)?, system.len()));

    let at = stream(MODULES).ok_or("no modules")?;
    let count = items(u32_at(&read(file, at, 4)?, 0))?;
    let mut modules = read(file, at + 4, count * MODULE_SIZE)?;
    for module in modules.as_chunks_mut::<MODULE_SIZE>().0 {
        let name = text(file, u32_at(module, 20))?;
        put(module, 20, append(&mut out, &name)?);
        let size = u32_at(module, 76) as usize;
        let mut symbols = if (24..=4096).contains(&size) {
            read(file, u32_at(module, 80).into(), size)?
        } else {
            Vec::new()
        };
        if symbols.starts_with(b"RSDS") {
            scrub(&mut symbols[24..]);
        } else {
            symbols.clear();
        }
        put(module, 76, symbols.len() as u32);
        put(module, 80, append(&mut out, &symbols)?);
        module[84..].fill(0);
    }
    places.push(append_list(&mut out, &modules, count)?);

    let at = stream(THREADS).ok_or("no threads")?;
    let count = items(u32_at(&read(file, at, 4)?, 0))?;
    let mut threads = read(file, at + 4, count * THREAD_SIZE)?;
    let ranges = match stream(MEMORY64) {
        Some(at) => memory64(file, at)?,
        None => Vec::new(),
    };
    let listed = match stream(MEMORY) {
        Some(at) => memory32(file, at)?,
        None => Vec::new(),
    };
    let mut memory = Vec::new();
    let mut total = 0;
    for thread in threads.as_chunks_mut::<THREAD_SIZE>().0 {
        let context = context(file, thread, 40)?;
        let start = u64_at(thread, 24);
        let mut size = u64::from(u32_at(thread, 32));
        let mut at = u64::from(u32_at(thread, 36));
        if at == 0 {
            let range = ranges
                .iter()
                .find(|(from, len, _)| start >= *from && start - from < *len);
            (at, size) = range.map_or((0, 0), |(from, len, place)| {
                let rest = len - (start - from);
                (place + (start - from), if size == 0 { rest } else { size.min(rest) })
            });
        }
        let sp = u64_at(&context, CONTEXT_RSP);
        let is_stack =
            sp >= start && sp - start <= size && listed.iter().all(|(from, place)| *from != start || *place == at);
        let size = if is_stack {
            size.min(MAX_STACK as u64) as usize
        } else {
            0
        };
        let mut stack = read(file, at, size.min(MAX_STACKS - total))?;
        total += stack.len();
        scrub(&mut stack);
        put(thread, 32, stack.len() as u32);
        put(thread, 36, append(&mut out, &stack)?);
        if !stack.is_empty() {
            memory.extend_from_slice(&thread[24..40]);
        }
        put(thread, 40, context.len() as u32);
        put(thread, 44, append(&mut out, &context)?);
    }
    if memory.is_empty() {
        return Err("no thread's stack in it".into());
    }
    places.push(append_list(&mut out, &threads, count)?);
    let count = memory.len() / 16;
    places.push(append_list(&mut out, &memory, count)?);

    let mut exception = read(file, stream(EXCEPTION).ok_or("no exception")?, EXCEPTION_SIZE)?;
    let context = context(file, &exception, 160)?;
    put(&mut exception, 160, context.len() as u32);
    put(&mut exception, 164, append(&mut out, &context)?);
    places.push((append(&mut out, &exception)?, exception.len()));

    out[..8].copy_from_slice(&header[..8]);
    put(&mut out, 8, streams.len() as u32);
    put(&mut out, 12, HEADER as u32);
    out[20..24].copy_from_slice(&header[20..24]);
    for (i, (kind, (at, size))) in streams.into_iter().zip(places).enumerate() {
        let entry = HEADER + i * DIRECTORY_ENTRY;
        put(&mut out, entry, kind);
        put(&mut out, entry + 4, size as u32);
        put(&mut out, entry + 8, at);
    }
    Ok(out)
}

fn memory64(file: &mut (impl Read + Seek), at: u64) -> Result<Vec<(u64, u64, u64)>, String> {
    let head = read(file, at, 16)?;
    let (count, mut place) = (u64_at(&head, 0), u64_at(&head, 8));
    if count > MAX_RANGES {
        return Err("too many memory ranges".into());
    }
    let list = read(file, at + 16, count as usize * 16)?;
    let mut ranges = Vec::new();
    for range in list.as_chunks::<16>().0 {
        let size = u64_at(range, 8);
        ranges.push((u64_at(range, 0), size, place));
        place = place.checked_add(size).ok_or("a memory range past the end")?;
    }
    Ok(ranges)
}

fn memory32(file: &mut (impl Read + Seek), at: u64) -> Result<Vec<(u64, u64)>, String> {
    let count = u32_at(&read(file, at, 4)?, 0);
    if u64::from(count) > MAX_RANGES {
        return Err("too many memory ranges".into());
    }
    let list = read(file, at + 4, count as usize * 16)?;
    let range = |r: &[u8; 16]| (u64_at(r, 0), u64::from(u32_at(r, 12)));
    Ok(list.as_chunks::<16>().0.iter().map(range).collect())
}

fn context(file: &mut (impl Read + Seek), item: &[u8], field: usize) -> Result<Vec<u8>, String> {
    if (u32_at(item, field) as usize) < CONTEXT_SIZE {
        return Err("a thread without its registers".into());
    }
    read(file, u32_at(item, field + 4).into(), CONTEXT_SIZE)
}

fn text(file: &mut (impl Read + Seek), at: u32) -> Result<Vec<u8>, String> {
    let size = u32_at(&read(file, at.into(), 4)?, 0);
    if size > 64 * 1024 || !size.is_multiple_of(2) {
        return Err("a name is too long".into());
    }
    let mut chars = read(file, u64::from(at) + 4, size as usize)?;
    scrub(&mut chars);
    let mut out = size.to_le_bytes().to_vec();
    out.extend(chars);
    out.extend([0, 0]);
    Ok(out)
}

fn scrub(data: &mut [u8]) {
    for (width, first) in [(1, 0), (2, 0), (2, 1)] {
        let units = data.get(first..).unwrap_or(&[]).chunks_exact(width);
        let text: Vec<u8> = units
            .map(|u| match u {
                [c, 0] | [c] if (0x20..0x7f).contains(c) => *c,
                [0..0x20, 0] | [0..0x20] => 0,
                _ => 0xff,
            })
            .collect();
        for i in personal(&text) {
            let at = first + i * width;
            data[at] = b'x';
            if width == 2 {
                data[at + 1] = 0;
            }
        }
    }
}

fn personal(text: &[u8]) -> Vec<usize> {
    const SECRETS: &[&str] = &[
        "TOKEN",
        "AUTH",
        "SECRET",
        "SESSION",
        "PASSW",
        "LICENSE",
        "LAUNCHCODE",
        "USERNAME",
        "COMPUTERNAME",
    ];
    const LONGEST_NAME: usize = 64;
    let slash = |c: &u8| matches!(c, b'\\' | b'/');
    let run = |from: usize, is: &dyn Fn(&u8) -> bool| text[from..].iter().take_while(|c| is(c)).count();
    let word = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
    let mut found = Vec::new();
    for i in 0..text.len() {
        let starts = i == 0 || !word(&text[i - 1]);
        match text[i] {
            b'\\' | b'/' if text[i + 1..].get(..5).is_some_and(|w| w.eq_ignore_ascii_case(b"users")) => {
                let slashes = run(i + 6, &slash);
                if slashes > 0 {
                    let from = i + 6 + slashes;
                    let len = run(from, &|c| !matches!(c, 0 | b'\\' | b'/' | b'"' | b';'));
                    found.extend(from..from + len.min(LONGEST_NAME));
                }
            }
            b'e' if text[i..].starts_with(b"eyJ") => {
                let len = run(i, &|c| word(c) || matches!(c, b'-' | b'.' | b'=' | b'+' | b'/'));
                if len >= 16 {
                    found.extend(i..i + len);
                }
            }
            b'=' => {
                let name = text[..i]
                    .iter()
                    .rev()
                    .take(LONGEST_NAME)
                    .take_while(|c| word(c))
                    .count();
                let name = String::from_utf8_lossy(&text[i - name..i]).to_ascii_uppercase();
                if SECRETS.iter().any(|s| name.contains(s)) {
                    found.extend(
                        i + 1..i + 1 + run(i + 1, &|c| *c > b' ' && *c != 0xff && !matches!(c, b';' | b'&' | b'"')),
                    );
                }
            }
            c if c.is_ascii_digit() && starts && (i == 0 || text[i - 1] != b'.') => {
                let len = run(i, &|c| c.is_ascii_digit() || *c == b'.');
                let address = String::from_utf8_lossy(&text[i..i + len]);
                if address.trim_end_matches('.').parse::<std::net::Ipv4Addr>().is_ok() {
                    found.extend((i..i + len).filter(|&k| text[k].is_ascii_digit()));
                }
            }
            _ => {}
        }
    }
    found
}

fn read(file: &mut (impl Read + Seek), at: u64, size: usize) -> Result<Vec<u8>, String> {
    let mut data = vec![0; size];
    file.seek(SeekFrom::Start(at))
        .and_then(|_| file.read_exact(&mut data))
        .map_err(|e| format!("cut short or damaged: {e}"))?;
    Ok(data)
}

fn items(count: u32) -> Result<usize, String> {
    if count > MAX_ITEMS {
        return Err("too many entries".into());
    }
    Ok(count as usize)
}

fn append(out: &mut Vec<u8>, data: &[u8]) -> Result<u32, String> {
    if out.len() + data.len() > MAX_OUTPUT {
        return Err("too large".into());
    }
    out.resize(out.len().next_multiple_of(16), 0);
    let at = u32::try_from(out.len()).map_err(|_| "too large")?;
    out.extend_from_slice(data);
    Ok(at)
}

fn append_list(out: &mut Vec<u8>, entries: &[u8], count: usize) -> Result<(u32, usize), String> {
    let mut list = (count as u32).to_le_bytes().to_vec();
    list.extend_from_slice(entries);
    Ok((append(out, &list)?, list.len()))
}

fn put(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().expect("four bytes"))
}

fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().expect("eight bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const STACK: u64 = 0x7000;
    const SECRET: &[u8] = b"EAAuthCode=very-secret";

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn dump(full: bool, architecture: u16) -> Vec<u8> {
        let mut out = vec![0; HEADER + 7 * DIRECTORY_ENTRY];
        let string = |s: &str| [&(s.len() as u32 * 2).to_le_bytes()[..], &utf16(s), &[0, 0]].concat();
        let mut stack = b"return addresses \\Users\\Someone\\x ".to_vec();
        stack.extend(utf16("C:\\users\\S\u{f6}meone\\y"));
        stack.extend(b"\0\0\0C:\\\\Users\\\\Someone\\\\z\0");
        stack.extend(utf16(
            "C:\\\\Users\\\\Someone\\\\z\0EAAuthCode=hidden1 80.90.100.110:7777\0",
        ));
        stack.extend(b"x eyJhbGciOiJIUzI1NiJ9.hidden2 EALicenseToken=hidden3;v=2.0.0.48602 80.90.100.110\0");
        let mut memory = SECRET.to_vec();
        memory.extend(&stack);

        let mut system = vec![0; SYSTEM_SIZE];
        system[..2].copy_from_slice(&architecture.to_le_bytes());
        let empty = append(&mut out, &string("")).unwrap();
        put(&mut system, 24, empty);
        let system = (append(&mut out, &system).unwrap(), SYSTEM_SIZE);

        let mut module = vec![0; MODULE_SIZE];
        module[..8].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
        let name = append(&mut out, &string("C:\\Users\\Someone\\MassEffect2.exe")).unwrap();
        put(&mut module, 20, name);
        let symbols = b"RSDS0123456789abcdef0001C:\\Users\\Someone\\a.pdb\0";
        put(&mut module, 76, symbols.len() as u32);
        let symbols = append(&mut out, symbols).unwrap();
        put(&mut module, 80, symbols);
        let modules = append_list(&mut out, &module, 1).unwrap();

        let mut registers = vec![0; CONTEXT_SIZE + 100];
        registers[..9].copy_from_slice(b"registers");
        registers[CONTEXT_RSP..CONTEXT_RSP + 8].copy_from_slice(&(STACK + 8).to_le_bytes());
        registers[CONTEXT_SIZE..].fill(b'v');
        let context = append(&mut out, &registers).unwrap();
        let place = append(&mut out, &memory).unwrap();
        let mut thread = vec![0; THREAD_SIZE];
        thread[24..32].copy_from_slice(&STACK.to_le_bytes());
        put(&mut thread, 32, stack.len() as u32);
        put(&mut thread, 36, if full { 0 } else { place + SECRET.len() as u32 });
        put(&mut thread, 40, registers.len() as u32);
        put(&mut thread, 44, context);
        let threads = append_list(&mut out, &thread, 1).unwrap();

        let from = STACK - SECRET.len() as u64;
        let ranges = if full {
            let list = [1, place.into(), from, memory.len() as u64]
                .map(u64::to_le_bytes)
                .concat();
            (MEMORY64, (append(&mut out, &list).unwrap(), list.len()))
        } else {
            let mut range = from.to_le_bytes().to_vec();
            range.extend((memory.len() as u32).to_le_bytes());
            range.extend(place.to_le_bytes());
            (MEMORY, append_list(&mut out, &range, 1).unwrap())
        };
        let mut exception = vec![0; EXCEPTION_SIZE];
        put(&mut exception, 8, 0xC000_0005);
        put(&mut exception, 160, registers.len() as u32);
        put(&mut exception, 164, context);
        let exception = (append(&mut out, &exception).unwrap(), EXCEPTION_SIZE);
        let comment = (append(&mut out, SECRET).unwrap(), SECRET.len());

        let streams = [
            (0, (0, 0)),
            (SYSTEM, system),
            (MODULES, modules),
            (THREADS, threads),
            ranges,
            (EXCEPTION, exception),
            (10, comment),
        ];
        put(&mut out, 0, SIGNATURE);
        put(&mut out, 4, 0xA793);
        put(&mut out, 8, streams.len() as u32);
        put(&mut out, 12, HEADER as u32);
        put(&mut out, 20, 1234);
        for (i, (kind, (at, size))) in streams.into_iter().enumerate() {
            let entry = HEADER + i * DIRECTORY_ENTRY;
            put(&mut out, entry, kind);
            put(&mut out, entry + 4, size as u32);
            put(&mut out, entry + 8, at);
        }
        out
    }

    fn has(data: &[u8], what: &[u8]) -> bool {
        data.windows(what.len()).any(|w| w == what)
    }

    #[test]
    fn a_reduced_dump_has_the_crash_and_no_other_memory() {
        for full in [false, true] {
            let raw = dump(full, AMD64);
            assert!(has(&raw, SECRET));
            let small = reduce(&mut Cursor::new(&raw)).unwrap();
            assert!(!has(&small, b"secret"), "full: {full}");
            for kept in [
                &b"return addresses"[..],
                b"registers",
                b"RSDS0123456789abcdef",
                &utf16("MassEffect2.exe"),
            ] {
                assert!(has(&small, kept), "full: {full}, {kept:?}");
            }
            for name in [&b"Someone"[..], &utf16("Someone"), &utf16("S\u{f6}meone")] {
                assert!(!has(&small, name), "full: {full}, a user's name");
            }
            assert!(has(&small, b"\\Users\\xxxxxxx\\x") && has(&small, b"\\\\Users\\\\xxxxxxx\\\\z"));
            assert!(
                !has(&small, b"hidden") && !has(&small, &utf16("hidden")),
                "full: {full}, a token"
            );
            assert!(
                !has(&small, b"80.90") && !has(&small, &utf16("80.90")),
                "full: {full}, an address"
            );
            assert!(has(&small, b"v=2.0.0.48602"), "a version is no address");
            assert!(!has(&small, b"vvvv"), "full: {full}, the extended registers");
            let at = |i: usize| u32_at(&small, HEADER + i * DIRECTORY_ENTRY + 8) as usize;
            let (thread, listed) = (&small[at(2) + 4..], &small[at(3)..]);
            assert_eq!((u32_at(listed, 0), &listed[4..20]), (1, &thread[24..40]));
            assert_eq!(u64_at(thread, 24), STACK);
            let stack = u32_at(thread, 36) as usize;
            assert!(small[stack..].starts_with(b"return addresses"), "full: {full}");
            assert_eq!(reduce(&mut Cursor::new(&small)).unwrap(), small);
        }
    }

    #[test]
    fn memory_that_isnt_a_threads_stack_is_left_out() {
        let place = |raw: &[u8], kind: u32| {
            let entry = (0..7)
                .map(|i| HEADER + i * DIRECTORY_ENTRY)
                .find(|e| u32_at(raw, *e) == kind)
                .unwrap();
            u32_at(raw, entry + 8) as usize
        };
        let mut raw = dump(false, AMD64);
        let thread = place(&raw, THREADS) + 4;
        raw[thread + 24..thread + 32].copy_from_slice(&0x9000u64.to_le_bytes());
        assert!(reduce(&mut Cursor::new(&raw)).is_err());
        let mut raw = dump(false, AMD64);
        let (thread, listed) = (place(&raw, THREADS) + 4, place(&raw, MEMORY) + 4);
        raw[listed..listed + 8].copy_from_slice(&STACK.to_le_bytes());
        assert_ne!(u32_at(&raw, thread + 36), u32_at(&raw, listed + 12));
        assert!(reduce(&mut Cursor::new(&raw)).is_err());
        let mut raw = dump(true, AMD64);
        let thread = place(&raw, THREADS) + 4;
        for size in [0, 0xffff] {
            put(&mut raw, thread + 32, size);
            assert!(
                has(&reduce(&mut Cursor::new(&raw)).unwrap(), b"return addresses"),
                "{size}"
            );
        }
    }

    #[test]
    fn a_damaged_or_foreign_dump_is_refused() {
        let raw = dump(false, AMD64);
        for len in 0..raw.len() {
            let _ = reduce(&mut Cursor::new(&raw[..len]));
        }
        for at in 0..raw.len() {
            let mut broken = raw.clone();
            broken[at] = 0xff;
            let _ = reduce(&mut Cursor::new(&broken));
        }
        assert!(reduce(&mut Cursor::new(b"text, not a dump, but long enough for a header")).is_err());
        assert!(
            reduce(&mut Cursor::new(dump(false, 0))).is_err(),
            "the original trilogy's, 32-bit"
        );
    }

    #[test]
    fn only_the_games_recent_dumps_are_offered() {
        let dir = std::env::temp_dir().join(format!("mf-launcher-dumps-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        for (name, days) in [
            ("MassEffect2.exe.1.dmp", 5),
            ("massEffect1.exe(1).22.dmp", 1),
            ("MassEffect2.exe.3.dmp", 15),
            ("MassEffect2.exe.4.txt", 1),
            ("MassEffect3.exe.7.dmp", 3),
            ("notepad.exe.5.dmp", 1),
            ("MassEffect2.exe.dmp", 1),
        ] {
            fs::write(dir.join(name), dump(false, AMD64)).unwrap();
            let time = now - Duration::from_secs(days * 24 * 60 * 60);
            File::options()
                .write(true)
                .open(dir.join(name))
                .unwrap()
                .set_modified(time)
                .unwrap();
        }
        fs::write(dir.join("MassEffect1.exe.6.dmp"), "damaged").unwrap();
        let names = |found: Vec<CrashDump>| found.into_iter().map(|d| d.name).collect::<Vec<_>>();
        let exes = crate::games::exe_names("me-le");
        assert_eq!(exes, ["MassEffect1.exe", "MassEffect2.exe", "MassEffect3.exe"]);
        assert_eq!(
            names(recent_in(&dir, &exes, now)),
            [
                "massEffect1.exe(1).22.dmp",
                "MassEffect3.exe.7.dmp",
                "MassEffect2.exe.1.dmp"
            ]
        );
        for i in 10..15 {
            fs::write(dir.join(format!("MassEffect1.exe.{i}.dmp")), dump(false, AMD64)).unwrap();
        }
        assert_eq!(recent_in(&dir, &exes, now).len(), MAX_DUMPS);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "needs a real dump"]
    fn dump_here() {
        let small = reduce(&mut File::open(std::env::var("MF_DUMP").unwrap()).unwrap()).unwrap();
        println!("{} bytes", small.len());
        fs::write(std::env::var("MF_DUMP_OUT").unwrap(), small).unwrap();
    }
}
