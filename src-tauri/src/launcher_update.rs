// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
#[cfg(target_os = "linux")]
use std::path::PathBuf;

use base64::Engine;
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;

use crate::github::GitHub;
use crate::launcher::{Launcher, VERSION};
use crate::source::CheckError;

const PUBLIC_REPO: &str = "Mellow-Fellows/launcher";
const PUBLIC_KEY: &str = include_str!("../updater-key.pub");
const PLATFORM: &str = if cfg!(windows) {
    "windows-x86_64"
} else {
    "linux-x86_64"
};

#[derive(Clone, Debug)]
pub struct Update {
    pub version: Version,
    url: String,
    signature: String,
}

#[derive(Deserialize)]
struct Latest {
    version: String,
    platforms: std::collections::HashMap<String, Platform>,
}

#[derive(Deserialize)]
struct Platform {
    url: String,
    signature: String,
}

pub fn internal_repo() -> Option<&'static str> {
    if option_env!("MF_TRACK") == Some("internal") {
        option_env!("MF_INTERNAL_REPO")
    } else {
        None
    }
}

pub fn track() -> &'static str {
    if internal_repo().is_some() {
        "internal"
    } else {
        "public"
    }
}

fn key() -> &'static str {
    match internal_repo() {
        Some(_) => option_env!("MF_INTERNAL_PUBKEY").unwrap_or_default(),
        None => PUBLIC_KEY.trim(),
    }
}

fn source() -> Result<(GitHub, String), CheckError> {
    let Some(repo) = internal_repo() else {
        let url = format!("https://github.com/{PUBLIC_REPO}/releases/latest/download/latest.json");
        return Ok((GitHub::new(PUBLIC_REPO, None), url));
    };
    let token = crate::settings::token()?.ok_or_else(|| {
        "an internal launcher's updates need the GitHub token (Settings › Private builds)".to_string()
    })?;
    let github = GitHub::new(repo, Some(token));
    let url = github
        .launcher_manifest()?
        .ok_or_else(|| format!("{repo} has no internal launcher release yet"))?;
    Ok((github, url))
}

fn newer(json: &[u8], current: &str) -> Result<Option<Update>, String> {
    let mut latest: Latest = serde_json::from_slice(json).map_err(|e| format!("latest.json couldn't be read: {e}"))?;
    let parse = |v: &str| Version::parse(v.trim_start_matches('v')).map_err(|e| format!("version {v}: {e}"));
    let version = parse(&latest.version)?;
    if version <= parse(current)? {
        return Ok(None);
    }
    let Platform { url, signature } = latest
        .platforms
        .remove(PLATFORM)
        .ok_or_else(|| format!("v{version} has no file for {PLATFORM}"))?;
    if !url.starts_with("https://") {
        return Err(format!("{url}: not a place we download from"));
    }
    Ok(Some(Update {
        version,
        url,
        signature,
    }))
}

fn verify(data: &[u8], signature: &str, key: &str, version: &Version) -> Result<(), String> {
    let text = |encoded: &str| {
        let bytes = base64::engine::general_purpose::STANDARD.decode(encoded.trim()).ok()?;
        String::from_utf8(bytes).ok()
    };
    let bad = |what: &str| format!("the download isn't a launcher we signed ({what}), so it wasn't installed");
    let key = text(key)
        .and_then(|k| PublicKey::decode(&k).ok())
        .ok_or_else(|| bad("no key"))?;
    let signature = text(signature)
        .and_then(|s| Signature::decode(&s).ok())
        .ok_or_else(|| bad("no signature"))?;
    key.verify(data, &signature, false).map_err(|e| bad(&e.to_string()))?;
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .and_then(|v| Version::parse(v.trim_start_matches('v')).ok());
    match signed {
        Some(signed) if signed == *version => Ok(()),
        Some(signed) => Err(bad(&format!("signed as v{signed}, not v{version}"))),
        None => Err(bad("signed without a version")),
    }
}

pub fn check() -> Result<Option<Update>, CheckError> {
    if crate::library::offline_for_testing() {
        log!("launcher update: no check: MF_OFFLINE");
        return Err(CheckError {
            offline: true,
            reason: "MF_OFFLINE".into(),
        });
    }
    #[cfg(debug_assertions)]
    if let Some(version) = std::env::var("MF_LAUNCHER_UPDATE")
        .ok()
        .and_then(|v| Version::parse(&v).ok())
    {
        return Ok(Some(Update {
            version,
            url: String::new(),
            signature: String::new(),
        }));
    }
    let found = source().and_then(|(github, url)| {
        let json = github.download(&url, "latest.json")?;
        Ok(newer(&json, VERSION)?)
    });
    match &found {
        Ok(Some(update)) => log!("launcher update: v{} is out", update.version),
        Ok(None) => log!("launcher update: none"),
        Err(e) => log!("launcher update: no check: {}", e.reason),
    }
    found
}

pub fn install(app: &Launcher, update: &Update) -> Result<(), String> {
    const BUSY: &str = "Wait until the mod's install is done, then restart.";
    if app.busy.hold().is_none() {
        return Err(BUSY.into());
    }
    let result = (|| {
        #[cfg(not(windows))]
        appimage().ok_or(ONLY_APPIMAGE)?;
        log!("launcher update: downloading v{}", update.version);
        let (github, _) = source().map_err(|e| e.reason)?;
        let bytes = github.download(&update.url, "the new launcher").map_err(|e| e.reason)?;
        verify(&bytes, &update.signature, key(), &update.version)?;
        let held = app.busy.hold().ok_or(BUSY)?;
        log!("launcher update: installing v{}", update.version);
        put(&bytes, &update.version)?;
        std::mem::forget(held);
        Ok(())
    })();
    if let Err(e) = &result {
        log!("launcher update: failed: {e}");
    }
    result
}

#[cfg(windows)]
fn put(bytes: &[u8], version: &Version) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOW};
    let failed = |e: std::io::Error| format!("the installer couldn't be started: {e}");
    let dir = std::env::temp_dir().join(format!("mellow-fellows-launcher-{version}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(failed)?;
    let setup = dir.join(format!("mellow-fellows-launcher_{version}_x64-setup.exe"));
    std::fs::write(&setup, bytes).map_err(failed)?;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file, args) = (
        wide("open".as_ref()),
        wide(setup.as_os_str()),
        wide("/P /UPDATE /R /ARGS".as_ref()),
    );
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOW,
        )
    };
    if result as isize <= 32 {
        return Err(failed(std::io::Error::last_os_error()));
    }
    Ok(())
}

#[cfg(not(windows))]
const ONLY_APPIMAGE: &str = "only the AppImage can update itself";

#[cfg(not(windows))]
fn put(bytes: &[u8], _: &Version) -> Result<(), String> {
    replace(&appimage().ok_or(ONLY_APPIMAGE)?, bytes)
}

#[cfg(not(windows))]
fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
}

#[cfg(not(windows))]
fn replace(appimage: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    if !bytes.starts_with(b"\x7fELF") {
        return Err("the download isn't an AppImage".into());
    }
    let path = appimage.canonicalize().map_err(|e| e.to_string())?;
    let failed = |e: std::io::Error| format!("{} couldn't be replaced: {e}", path.display());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let new = path.with_file_name(name);
    let written = std::fs::metadata(&path).and_then(|meta| {
        let mut file = std::fs::File::create(&new)?;
        file.write_all(bytes)?;
        file.set_permissions(meta.permissions())?;
        file.sync_all()?;
        std::fs::rename(&new, &path)
    });
    written.map_err(|e| {
        let _ = std::fs::remove_file(&new);
        failed(e)
    })
}

pub fn restart() -> ! {
    crate::single::release();
    #[cfg(not(windows))]
    if let Some(path) = appimage().or_else(|| std::env::current_exe().ok())
        && let Err(e) = std::process::Command::new(path).spawn()
    {
        log!("launcher update: the new one didn't start: {e}");
    }
    std::process::exit(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = include_str!("../testdata/update.pub");
    const SIGNATURE: &str = include_str!("../testdata/update.sig");
    const DATA: &[u8] = b"a launcher\n";

    fn v(version: &str) -> Version {
        Version::parse(version).unwrap()
    }

    #[test]
    fn only_what_we_signed_as_this_version() {
        verify(DATA, SIGNATURE, KEY, &v("2.0.0")).unwrap();
        let wrong = verify(DATA, SIGNATURE, KEY, &v("2.0.1")).unwrap_err();
        assert!(wrong.contains("signed as v2.0.0, not v2.0.1"), "{wrong}");
        assert!(verify(b"another one", SIGNATURE, KEY, &v("2.0.0")).is_err());
        assert!(verify(DATA, SIGNATURE, PUBLIC_KEY, &v("2.0.0")).is_err());
        assert!(verify(DATA, "", KEY, &v("2.0.0")).is_err());
        assert!(verify(DATA, SIGNATURE, "", &v("2.0.0")).is_err());
        let base = base64::engine::general_purpose::STANDARD;
        let text = String::from_utf8(base.decode(SIGNATURE.trim()).unwrap()).unwrap();
        assert!(text.contains("version:2.0.0"));
        let forged = base.encode(text.replace("version:2.0.0", "version:3.0.0"));
        assert!(verify(DATA, &forged, KEY, &v("3.0.0")).is_err());
    }

    #[test]
    fn the_public_key_is_one() {
        let text = base64::engine::general_purpose::STANDARD
            .decode(PUBLIC_KEY.trim())
            .unwrap();
        PublicKey::decode(&String::from_utf8(text).unwrap()).unwrap();
    }

    #[test]
    fn only_a_newer_one() {
        let json = |version: &str, url: &str| {
            format!(r#"{{"version":"{version}","platforms":{{"{PLATFORM}":{{"url":"{url}","signature":"s"}}}}}}"#)
                .into_bytes()
        };
        let url = "https://github.com/x";
        assert_eq!(
            newer(&json("1.0.3", url), "1.0.2").unwrap().unwrap().version,
            v("1.0.3")
        );
        assert!(newer(&json("1.0.3", url), "1.0.3").unwrap().is_none());
        assert!(newer(&json("1.0.2", url), "1.0.3").unwrap().is_none());
        assert!(newer(&json("1.0.3-dev.2", url), "1.0.3").unwrap().is_none());
        assert!(newer(&json("1.0.3-dev.2", url), "1.0.3-dev.1").unwrap().is_some());
        assert!(newer(&json("1.0.4", "http://github.com/x"), "1.0.3").is_err());
        assert!(newer(br#"{"version":"1.0.4","platforms":{}}"#, "1.0.3").is_err());
        assert!(newer(b"<html>", "1.0.3").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_new_appimage_takes_the_old_ones_place() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mf-launcher-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (old, link) = (dir.join("Launcher.AppImage"), dir.join("link"));
        std::fs::write(&old, b"\x7fELF old").unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&old, &link).unwrap();
        assert!(replace(&old, b"<html>").is_err());
        replace(&link, b"\x7fELF new").unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), b"\x7fELF new");
        assert_eq!(std::fs::metadata(&old).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
