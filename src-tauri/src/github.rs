// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;

use crate::manifest::{Channel, Manifest};
use crate::source::{CheckError, Fetched, Found, Known, Origin, ReleaseSource, Tag, Want, judge, newest_first, tag};

const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 3;
const MAX_PAGES_TOKEN: usize = 10;
const NEWEST: usize = 10;
const MAX_SIZE: u64 = 512 * 1024 * 1024;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
const ALLOWED: &[&str] = &[
    "https://raw.githubusercontent.com/ME3Tweaks/",
    "https://github.com/ME3Tweaks/",
];

type Get<'a> = dyn FnMut(&str, &str) -> Result<Vec<u8>, CheckError> + 'a;

pub struct GitHub {
    repo: String,
    token: Option<String>,
    agent: ureq::Agent,
    assets: Mutex<HashMap<String, HashMap<String, String>>>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    id: u64,
    name: String,
    updated_at: String,
    url: String,
    browser_download_url: String,
}

impl GitHub {
    pub fn new(repo: &str, token: Option<String>) -> GitHub {
        GitHub {
            repo: repo.to_string(),
            token,
            agent: agent(STALL_TIMEOUT),
            assets: Mutex::new(HashMap::new()),
        }
    }

    fn get(&self, url: &str, accept: &str, with_token: bool, file: Option<&str>) -> Result<Vec<u8>, CheckError> {
        let mut request = self
            .agent
            .get(url)
            .header(
                "User-Agent",
                concat!("mellow-fellows-launcher/", env!("CARGO_PKG_VERSION")),
            )
            .header("Accept", accept)
            .header("X-GitHub-Api-Version", "2022-11-28");
        let token = self.token.as_ref().filter(|_| with_token && sends_token(url));
        if let Some(token) = token {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        let failed = |e: ureq::Error| {
            log!("GET {url}: {e}");
            describe(e)
        };
        let mut response = request.call().map_err(failed)?;
        let status = response.status();
        if !status.is_success() {
            let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok());
            let remaining = header("x-ratelimit-remaining");
            log!("GET {url}: {status} (rate limit left: {})", remaining.unwrap_or("?"));
            let reason = refused(
                status.as_u16(),
                remaining,
                header("x-ratelimit-reset"),
                header("retry-after"),
                crate::log::unix_now(),
                &self.repo,
                token.is_some(),
                file,
            );
            return Err(reason.into());
        }
        response
            .body_mut()
            .with_config()
            .limit(MAX_SIZE)
            .read_to_vec()
            .map_err(|e| CheckError {
                offline: false,
                ..failed(e)
            })
    }

    pub fn download(&self, url: &str, what: &str) -> Result<Vec<u8>, CheckError> {
        self.get(url, "application/octet-stream", true, Some(what))
    }

    pub fn launcher_manifest(&self) -> Result<Option<String>, CheckError> {
        let url = format!("https://api.github.com/repos/{}/releases?per_page=30", self.repo);
        let body = self.get(&url, "application/vnd.github+json", true, None)?;
        let releases: Vec<ApiRelease> = serde_json::from_slice(&body).map_err(|e| CheckError {
            offline: false,
            reason: format!("GitHub's release list for {} couldn't be read: {e}", self.repo),
        })?;
        Ok(releases
            .iter()
            .filter(|r| !r.draft)
            .find_map(|r| r.assets.iter().find(|a| a.name == "latest.json"))
            .map(|a| a.url.clone()))
    }

    fn asset_url<'a>(&self, asset: &'a ApiAsset) -> &'a str {
        if self.token.is_some() {
            &asset.url
        } else {
            &asset.browser_download_url
        }
    }

    fn read(&self, want: &Want, known: &Known, get: &mut Get<'_>) -> Result<Fetched, CheckError> {
        let private = self.token.is_some();
        let mut stable = private;
        let mut missing = want.installed.clone();
        let (mut found, mut skipped, mut foreign, mut seen) = (Vec::new(), 0, 0, HashSet::new());
        let (mut rejected, mut assets) = (Vec::new(), HashMap::new());
        let (mut pages, mut downloaded, mut reused, mut others, mut cut_off) = (0, 0, 0, 0, false);
        let max_pages = if private { MAX_PAGES_TOKEN } else { MAX_PAGES };
        for page in 1..=max_pages {
            pages = page;
            let url = format!(
                "https://api.github.com/repos/{}/releases?per_page={PER_PAGE}&page={page}",
                self.repo
            );
            let json = get(&url, "application/vnd.github+json")?;
            let list: Vec<ApiRelease> =
                serde_json::from_slice(&json).map_err(|e| format!("GitHub's answer couldn't be read: {e}"))?;
            let full = list.len() == PER_PAGE;
            let mut last = None;
            for release in list.into_iter().filter(|r| !r.draft) {
                let Some(asset) = release.assets.iter().find(|a| a.name == "manifest.json") else {
                    continue;
                };
                let version = match tag(&release.tag_name, want) {
                    Tag::Ours(version) | Tag::Unknown(version) => version,
                    Tag::Other => {
                        others += 1;
                        continue;
                    }
                };
                last = version.clone().or(last);
                let wanted = version
                    .as_ref()
                    .is_some_and(|v| want.installed.contains(v) && !seen.contains(v));
                let needed = found.len() < NEWEST || (!stable && !release.prerelease) || wanted;
                if !needed {
                    continue;
                }
                let key = format!("{}@{}", asset.id, asset.updated_at);
                let raw = match known.get(&key) {
                    Some(raw) => {
                        reused += 1;
                        raw.clone()
                    }
                    None => {
                        downloaded += 1;
                        let bytes = get(self.asset_url(asset), "application/octet-stream").map_err(|e| match e {
                            CheckError { offline: true, .. } => CheckError::from(
                                "couldn't download from GitHub's file server: a filter or firewall may be in the way"
                                    .to_string(),
                            ),
                            e => e,
                        })?;
                        serde_json::from_slice(&bytes).map_err(|e| {
                            log!("{}: release {}'s manifest isn't JSON: {e}", self.repo, release.tag_name);
                            CheckError::from(
                                "GitHub's files came back as something else: a proxy, filter or antivirus may be in \
                                 the way"
                                    .to_string(),
                            )
                        })?
                    }
                };
                let manifest = match judge(&raw, want, release.prerelease, private, &seen) {
                    Ok(manifest) => manifest,
                    Err(e) => {
                        log!("{}: release {} skipped: {e}", self.repo, release.tag_name);
                        skipped += 1;
                        foreign += usize::from(e.foreign);
                        rejected.push((key, raw));
                        continue;
                    }
                };
                if version.as_ref() != Some(&manifest.version) {
                    log!(
                        "{}: release {} says version {}",
                        self.repo,
                        release.tag_name,
                        manifest.version
                    );
                }
                stable |= manifest.channel == Channel::Stable;
                missing.retain(|w| *w != manifest.version);
                seen.insert(manifest.version.clone());
                let urls = release
                    .assets
                    .iter()
                    .map(|a| (a.name.clone(), self.asset_url(a).to_string()))
                    .collect();
                assets.insert(manifest.version.to_string(), urls);
                found.push(Found {
                    manifest,
                    raw,
                    tag: release.tag_name,
                    prerelease: release.prerelease,
                    key,
                });
            }
            if let Some(last) = &last {
                missing.retain(|w| w < last);
            }
            if !full || (stable && missing.is_empty() && found.len() >= NEWEST) {
                break;
            }
            if page == max_pages {
                cut_off = true;
                if !stable {
                    log!("{}: stopped after {page} pages without a stable release", self.repo);
                }
                for version in &missing {
                    log!("{}: stopped after {page} pages; v{version} not found", self.repo);
                }
            }
        }
        log!(
            "{}: {pages} pages, {downloaded} manifests downloaded, {reused} reused, {skipped} skipped, {others} of \
             other mods",
            self.repo
        );
        newest_first(&mut found);
        *self.assets.lock().unwrap_or_else(|e| e.into_inner()) = assets;
        Ok(Fetched {
            found,
            skipped,
            foreign,
            others,
            cut_off,
            rejected,
        })
    }
}

impl ReleaseSource for GitHub {
    fn origin(&self) -> Origin {
        Origin::GitHub {
            repo: self.repo.clone(),
            private: self.token.is_some(),
        }
    }

    fn releases(&self, want: &Want, known: &Known) -> Result<Fetched, CheckError> {
        self.read(want, known, &mut |url, accept| {
            let file = (!url.contains("/releases?")).then_some("a release's manifest");
            self.get(url, accept, true, file)
        })
    }

    fn fetch(&self, release: &Manifest, url: &str) -> Result<Vec<u8>, String> {
        if url.starts_with("https://") {
            if !ALLOWED.iter().any(|prefix| url.starts_with(prefix)) {
                return Err(format!("{url}: not a place we download from"));
            }
            let name = url.rsplit('/').next().unwrap_or(url);
            return self
                .get(url, "application/octet-stream", false, Some(name))
                .map_err(|e| e.reason);
        }
        let asset = {
            let assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
            assets
                .get(&release.version.to_string())
                .and_then(|a| a.get(url))
                .cloned()
        };
        let asset = asset.ok_or(format!("release {} has no file {url}", release.version))?;
        self.get(&asset, "application/octet-stream", true, Some(url))
            .map_err(|e| e.reason)
    }
}

fn agent(stall: Duration) -> ureq::Agent {
    ureq::Agent::new_with_config(config(stall).build())
}

fn config(stall: Duration) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let proxy = ureq::Proxy::try_from_env().filter(|p| !p.host().contains('='));
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .redirect_auth_headers(ureq::config::RedirectAuthHeaders::SameHost)
        .proxy(proxy)
        .tls_config(tls)
        .timeout_resolve(Some(CONNECT_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_per_read(Some(stall))
        .timeout_per_write(Some(stall))
}

fn sends_token(url: &str) -> bool {
    url.starts_with("https://api.github.com/")
}

fn describe(error: ureq::Error) -> CheckError {
    use ureq::Timeout;
    let (offline, reason) = match error {
        ureq::Error::Io(_)
        | ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => {
            (true, "can't reach GitHub: are you online?".to_string())
        }
        ureq::Error::Timeout(_) => (
            false,
            "GitHub stopped answering: check your connection and try again".to_string(),
        ),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => (
            false,
            "couldn't open a secure connection to GitHub: a Wi-Fi login page, a proxy or an antivirus may be in \
             the way"
                .to_string(),
        ),
        other => (false, format!("GitHub: {other}")),
    };
    CheckError { offline, reason }
}

#[allow(clippy::too_many_arguments)]
fn refused(
    status: u16,
    remaining: Option<&str>,
    reset: Option<&str>,
    retry_after: Option<&str>,
    now: u64,
    repo: &str,
    token: bool,
    file: Option<&str>,
) -> String {
    let number = |s: Option<&str>| s.and_then(|s| s.trim().parse::<u64>().ok());
    if status == 429 || (status == 403 && (remaining == Some("0") || retry_after.is_some())) {
        let wait = number(retry_after).or_else(|| number(reset).map(|reset| reset.saturating_sub(now)));
        return match wait.map(|secs| secs.div_ceil(60).clamp(1, 60)) {
            Some(1) => "GitHub asks us to wait (too many checks from your network): try again in a minute".into(),
            Some(minutes) => format!(
                "GitHub asks us to wait (too many checks from your network): try again in about {minutes} minutes"
            ),
            None => "GitHub asks us to wait (too many checks from your network): try again in a few minutes".into(),
        };
    }
    if let Some(file) = file {
        return match status {
            401 | 403 if token => format!(
                "GitHub refused the download of {file}: the token may have expired or lack access (Settings › \
                 Private builds)"
            ),
            404 | 410 => format!("{file} is no longer where the release says: check for updates and try again"),
            500..=599 => format!("GitHub has a problem right now (it answered {status}): try again later"),
            _ => format!("GitHub refused the download of {file} (it answered {status}): try again later"),
        };
    }
    match status {
        401 => "GitHub didn't accept the token: it may have expired (Settings › Private builds)".into(),
        403 if token => format!(
            "GitHub refused access to {repo}: the token needs read access to its contents, and an organization \
             may have to approve it (Settings › Private builds)"
        ),
        403 => "GitHub refused the request: try again later".into(),
        404 if token => format!("{repo} wasn't found on GitHub, or the token can't read it"),
        404 => format!("{repo} wasn't found on GitHub"),
        500..=599 => format!("GitHub has a problem right now (it answered {status}): try again later"),
        _ => format!("GitHub answered {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn github_here() {
        let repo = std::env::var("MF_GITHUB_REPO").expect("MF_GITHUB_REPO");
        let mod_id = std::env::var("MF_GITHUB_MOD").unwrap_or_else(|_| "me-coop".into());
        let entry = crate::catalog::CATALOG
            .iter()
            .find(|e| e.id == mod_id)
            .expect("MF_GITHUB_MOD: a catalog mod");
        let want = Want::of(entry);
        let source = GitHub::new(&repo, std::env::var("MF_GITHUB_TOKEN").ok().filter(|t| !t.is_empty()));
        let fetched = source.releases(&want, &Known::new()).unwrap();
        println!(
            "{repo}: {} releases with a manifest, {} skipped",
            fetched.found.len(),
            fetched.skipped
        );
        for m in fetched.found.iter().map(|f| &f.manifest) {
            let parts: Vec<&str> = m.parts.iter().map(|p| p.part.as_str()).collect();
            println!("  {} {:?} {}", m.version, m.channel, parts.join(", "));
        }
        if std::env::var_os("MF_GITHUB_FETCH").is_some()
            && let Some(newest) = fetched.found.first().map(|f| &f.manifest)
        {
            use sha2::{Digest, Sha256};
            let files = newest.parts.iter().flat_map(|p| &p.files).map(|f| (&f.url, &f.sha256));
            let loaders = newest.parts.iter().flat_map(|p| &p.loader).map(|l| (&l.url, &l.sha256));
            for (url, sha256) in files.chain(loaders) {
                let data = source.fetch(newest, url).unwrap();
                let hash = format!("{:x}", Sha256::digest(&data));
                assert_eq!(&hash, sha256, "{url}");
                println!("  {} {url}: {} bytes, checks out", newest.version, data.len());
            }
        }
        let known: Known = fetched.found.iter().map(|f| (f.key.clone(), f.raw.clone())).collect();
        let again = source.releases(&want, &known).unwrap();
        assert_eq!(again.found.len(), fetched.found.len());
    }

    fn stalling(answer: &'static [u8]) -> (String, std::thread::JoinHandle<std::net::TcpStream>, ureq::Agent) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let held = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let _ = socket.read(&mut [0; 4096]);
            socket.write_all(answer).unwrap();
            socket
        });
        let agent = ureq::Agent::new_with_config(config(Duration::from_secs(1)).proxy(None).build());
        (url, held, agent)
    }

    #[test]
    fn a_server_that_never_answers_times_out() {
        let (url, held, agent) = stalling(b"");
        let started = std::time::Instant::now();
        let result = agent.get(&url).call();
        assert!(matches!(result, Err(ureq::Error::Timeout(_))), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(held.join());
    }

    #[test]
    fn a_download_that_stalls_times_out() {
        let (url, held, agent) = stalling(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc");
        let started = std::time::Instant::now();
        let mut response = agent.get(&url).call().unwrap();
        let result = response.body_mut().read_to_vec();
        assert!(matches!(result, Err(ureq::Error::Timeout(_))), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(held.join());
    }

    const WANT: Want = Want {
        mod_id: "x",
        game_id: "me-le",
        bare_tags: true,
        installed: Vec::new(),
    };

    fn manifest(version: &str) -> serde_json::Value {
        serde_json::json!({
            "schema": 1, "mod": "x", "version": version, "channel": "stable",
            "released": "2026-10-28", "commit": "0".repeat(40), "source": "https://example.invalid/",
            "game": {"id": "me-le", "part": "ME1"},
            "builds": [{"version": "1", "files": [{"path": "Game/ME1/a.exe", "sha256": "a".repeat(64)}]}],
            "loader": null,
            "files": [{"path": "Game/ME1/m.dll", "sha256": "a".repeat(64), "size": 3, "url": "m.dll"}]
        })
    }

    struct Answers {
        files: HashMap<String, Vec<u8>>,
        api: usize,
        downloads: usize,
        token: Option<String>,
    }

    impl Answers {
        fn new(releases: &[(&str, bool, Vec<u8>)]) -> Answers {
            let mut files = HashMap::new();
            let list: Vec<serde_json::Value> = releases
                .iter()
                .enumerate()
                .map(|(i, (tag, prerelease, bytes))| {
                    let url = format!("https://github.com/a/b/releases/download/{tag}/{i}/manifest.json");
                    files.insert(url.clone(), bytes.clone());
                    files.insert(
                        format!("https://api.github.com/repos/a/b/releases/assets/{i}"),
                        bytes.clone(),
                    );
                    serde_json::json!({
                        "tag_name": tag, "draft": false, "prerelease": prerelease,
                        "assets": [{"id": i, "name": "manifest.json", "updated_at": "2026-10-28T10:00:00Z",
                                    "url": format!("https://api.github.com/repos/a/b/releases/assets/{i}"),
                                    "browser_download_url": url}]
                    })
                })
                .collect();
            for page in 1..=list.len() / PER_PAGE + 1 {
                let part: Vec<_> = list.iter().skip((page - 1) * PER_PAGE).take(PER_PAGE).collect();
                files.insert(
                    format!("https://api.github.com/repos/a/b/releases?per_page={PER_PAGE}&page={page}"),
                    serde_json::to_vec(&part).unwrap(),
                );
            }
            Answers {
                files,
                api: 0,
                downloads: 0,
                token: None,
            }
        }

        fn stable(newest: u64, deleted: &[u64]) -> Answers {
            let releases: Vec<(String, Vec<u8>)> = (1..=newest)
                .rev()
                .filter(|n| !deleted.contains(n))
                .map(|n| (format!("v1.0.{n}"), json(manifest(&format!("1.0.{n}")))))
                .collect();
            let refs: Vec<(&str, bool, Vec<u8>)> =
                releases.iter().map(|(t, b)| (t.as_str(), false, b.clone())).collect();
            Answers::new(&refs)
        }

        fn read(&mut self, known: &Known) -> Result<Fetched, CheckError> {
            self.read_for(&WANT, known)
        }

        fn read_for(&mut self, want: &Want, known: &Known) -> Result<Fetched, CheckError> {
            let files = &self.files;
            let (api, downloads) = (&mut self.api, &mut self.downloads);
            GitHub::new("a/b", self.token.clone()).read(want, known, &mut |url, _| {
                if url.contains("/releases?") {
                    *api += 1;
                } else {
                    *downloads += 1;
                }
                files.get(url).cloned().ok_or(CheckError {
                    offline: true,
                    reason: format!("no answer for {url}"),
                })
            })
        }
    }

    fn json(value: serde_json::Value) -> Vec<u8> {
        serde_json::to_vec(&value).unwrap()
    }

    fn versions(fetched: &Fetched) -> Vec<String> {
        fetched.found.iter().map(|f| f.manifest.version.to_string()).collect()
    }

    #[test]
    fn a_bad_release_is_skipped_the_rest_listed() {
        let mut newer = manifest("1.5.0");
        newer["schema"] = 3.into();
        let mut leaves = manifest("1.4.0");
        leaves["files"][0]["path"] = "../outside.dll".into();
        let mut other_mod = manifest("1.3.1");
        other_mod["mod"] = "y".into();
        let mut other_game = manifest("1.3.0");
        other_game["game"]["id"] = "me2-le".into();
        let mut answers = Answers::new(&[
            ("v1.5.0", false, json(newer)),
            ("v1.4.0", false, json(leaves)),
            ("v1.3.1", false, json(other_mod)),
            ("v1.3.0", false, json(other_game)),
            ("v1.2.0", false, json(manifest("1.2.0"))),
            ("v1.2.0-again", false, json(manifest("1.2.0"))),
            ("v1.1.0", false, json(manifest("1.1.0"))),
        ]);
        let fetched = answers.read(&Known::new()).unwrap();
        assert_eq!(versions(&fetched), ["1.2.0", "1.1.0"]);
        assert_eq!((fetched.skipped, fetched.foreign), (5, 2));
        assert_eq!(fetched.rejected.len(), 5);
    }

    #[test]
    fn a_web_page_in_place_of_a_manifest_fails_the_check() {
        let mut answers = Answers::new(&[
            ("v1.3.0", false, b"<html>blocked by your network</html>".to_vec()),
            ("v1.2.0", false, json(manifest("1.2.0"))),
        ]);
        let error = answers.read(&Known::new()).err().unwrap();
        assert!(error.reason.contains("a proxy, filter or antivirus"), "{error:?}");
        assert!(!error.offline);
    }

    #[test]
    fn an_installed_version_after_a_hotfix_is_still_read() {
        let mut releases: Vec<(String, bool, Vec<u8>)> = (6..=20)
            .rev()
            .map(|n| {
                (
                    format!("v1.3.0-test.{n}"),
                    true,
                    json(manifest(&format!("1.3.0-test.{n}"))),
                )
            })
            .collect();
        releases.push(("v1.2.1".into(), false, json(manifest("1.2.1"))));
        releases.extend((1..=5).rev().map(|n| {
            (
                format!("v1.3.0-test.{n}"),
                true,
                json(manifest(&format!("1.3.0-test.{n}"))),
            )
        }));
        let refs: Vec<(&str, bool, Vec<u8>)> = releases.iter().map(|(t, p, b)| (t.as_str(), *p, b.clone())).collect();
        let mut answers = Answers::new(&refs);
        let want = Want {
            installed: vec!["1.3.0-test.3".parse().unwrap()],
            ..WANT
        };
        let fetched = answers.read_for(&want, &Known::new()).unwrap();
        assert!(versions(&fetched).contains(&"1.3.0-test.3".to_string()));
        assert_eq!(answers.downloads, 12);
    }

    #[test]
    fn a_private_repository_reads_with_the_token_and_looks_for_no_stable_release() {
        let mut answers = Answers::stable(15, &[]);
        answers.token = Some("t".into());
        let fetched = answers.read(&Known::new()).unwrap();
        assert_eq!((answers.api, answers.downloads), (1, 10));
        assert!(fetched.found.iter().all(|f| f.manifest.channel == Channel::Test));
    }

    fn local(token: Option<&str>) -> GitHub {
        GitHub {
            repo: "a/b".into(),
            token: token.map(Into::into),
            agent: ureq::Agent::new_with_config(config(Duration::from_secs(1)).proxy(None).build()),
            assets: Mutex::new(HashMap::new()),
        }
    }

    #[test]
    fn a_refusal_is_never_read_as_data() {
        let (url, held, _) = stalling(b"HTTP/1.1 404 Not Found\r\nContent-Length: 20\r\n\r\n{\"message\":\"Gone\"}  ");
        let error = local(None).get(&url, "application/json", true, None).unwrap_err();
        assert_eq!(error.reason, "a/b wasn't found on GitHub");
        drop(held.join());
        let limit = b"HTTP/1.1 403 Forbidden\r\nx-ratelimit-remaining: 0\r\nContent-Length: 0\r\n\r\n";
        let (url, held, _) = stalling(limit);
        let error = local(None)
            .get(&url, "application/json", true, Some("x.dll"))
            .unwrap_err();
        assert!(error.reason.contains("asks us to wait"), "{error:?}");
        drop(held.join());
    }

    #[test]
    fn a_prerelease_is_a_test_build_whatever_its_manifest_says() {
        let mut answers = Answers::new(&[("v1.3.0-test.1", true, json(manifest("1.3.0-test.1")))]);
        let fetched = answers.read(&Known::new()).unwrap();
        assert_eq!(fetched.found[0].manifest.channel, crate::manifest::Channel::Test);
    }

    #[test]
    fn a_manifest_that_fails_to_download_fails_the_check() {
        let mut answers = Answers::new(&[
            ("v1.3.0", false, json(manifest("1.3.0"))),
            ("v1.2.0", false, Vec::new()),
        ]);
        answers.files.retain(|url, _| !url.contains("/v1.2.0/"));
        assert!(answers.read(&Known::new()).is_err());
    }

    #[test]
    fn known_manifests_are_not_downloaded_again() {
        let mut answers = Answers::new(&[
            ("v1.3.0", false, json(manifest("1.3.0"))),
            ("v1.2.0", false, json(manifest("1.2.0"))),
        ]);
        let first = answers.read(&Known::new()).unwrap();
        assert_eq!(answers.downloads, 2);
        let known: Known = first.found.iter().map(|f| (f.key.clone(), f.raw.clone())).collect();
        let again = answers.read(&known).unwrap();
        assert_eq!(answers.downloads, 2, "nothing downloaded the second time");
        assert_eq!(versions(&again), ["1.3.0", "1.2.0"]);
    }

    #[test]
    fn reads_on_past_test_builds_to_a_stable_release() {
        let mut releases: Vec<(String, bool, Vec<u8>)> = (1..=15)
            .rev()
            .map(|n| {
                (
                    format!("v1.1.0-test.{n}"),
                    true,
                    json(manifest(&format!("1.1.0-test.{n}"))),
                )
            })
            .collect();
        releases.push(("v1.0.0".into(), false, json(manifest("1.0.0"))));
        let refs: Vec<(&str, bool, Vec<u8>)> = releases.iter().map(|(t, p, b)| (t.as_str(), *p, b.clone())).collect();
        let mut answers = Answers::new(&refs);
        let fetched = answers.read(&Known::new()).unwrap();
        assert_eq!((answers.api, answers.downloads), (1, 11));
        assert_eq!(versions(&fetched)[0], "1.1.0-test.15");
        assert!(versions(&fetched).contains(&"1.0.0".to_string()));
    }

    #[test]
    fn pages_only_when_needed_and_stops_after_three() {
        let mut answers = Answers::stable(150, &[]);
        answers.read(&Known::new()).unwrap();
        assert_eq!((answers.api, answers.downloads), (1, 10));
        let releases: Vec<(String, Vec<u8>)> = (1..=350)
            .rev()
            .map(|n| (format!("v1.0.0-test.{n}"), json(manifest(&format!("1.0.0-test.{n}")))))
            .collect();
        let refs: Vec<(&str, bool, Vec<u8>)> = releases.iter().map(|(t, b)| (t.as_str(), true, b.clone())).collect();
        let mut answers = Answers::new(&refs);
        let fetched = answers.read(&Known::new()).unwrap();
        assert_eq!((answers.api, answers.downloads), (3, 10));
        assert_eq!(fetched.found.len(), 10);
    }

    #[test]
    fn reads_on_to_an_installed_version() {
        let mut answers = Answers::stable(150, &[]);
        let want = Want {
            installed: vec!["1.0.30".parse().unwrap()],
            ..WANT
        };
        let fetched = answers.read_for(&want, &Known::new()).unwrap();
        assert_eq!((answers.api, answers.downloads), (2, 11));
        assert!(versions(&fetched).contains(&"1.0.30".to_string()));
    }

    #[test]
    fn a_deleted_installed_version_stops_once_passed() {
        let mut answers = Answers::stable(150, &[120]);
        let want = Want {
            installed: vec!["1.0.120".parse().unwrap()],
            ..WANT
        };
        answers.read_for(&want, &Known::new()).unwrap();
        assert_eq!((answers.api, answers.downloads), (1, 10));
    }

    #[test]
    fn a_missing_repository_says_so() {
        let error = refused(404, None, None, None, 0, "a/b", false, None);
        assert_eq!(error, "a/b wasn't found on GitHub");
        let error = refused(404, None, None, None, 0, "a/b", true, None);
        assert!(error.contains("or the token can't read it"), "{error}");
    }

    #[test]
    fn rate_limit_and_refusal_say_different_things() {
        let now = 1_000_000;
        let limited =
            |status, remaining, reset, retry| refused(status, remaining, reset, retry, now, "a/b", false, None);
        let reset = (now + 600).to_string();
        assert!(limited(403, Some("0"), Some(reset.as_str()), None).ends_with("in about 10 minutes"));
        assert!(limited(403, Some("12"), None, Some("30")).ends_with("in a minute"));
        assert!(limited(429, None, None, None).ends_with("in a few minutes"));
        assert!(limited(429, None, Some("99999999"), None).ends_with("about 60 minutes"));
        assert!(limited(429, None, Some("5"), None).ends_with("in a minute"));
        assert_eq!(
            limited(403, Some("12"), None, None),
            "GitHub refused the request: try again later"
        );
        let with_token = refused(403, Some("4999"), None, None, now, "a/b", true, None);
        assert!(with_token.starts_with("GitHub refused access to a/b"), "{with_token}");
        assert!(refused(401, None, None, None, now, "a/b", true, None).contains("token"));
        assert!(refused(502, None, None, None, now, "a/b", false, None).contains("it answered 502"));
        let gone = refused(404, None, None, None, now, "a/b", false, Some("bink2w64.dll"));
        assert!(
            gone.starts_with("bink2w64.dll is no longer where the release says"),
            "{gone}"
        );
        let forbidden = refused(403, Some("12"), None, None, now, "a/b", false, Some("bink2w64.dll"));
        assert!(
            !forbidden.contains("token") && forbidden.contains("bink2w64.dll"),
            "{forbidden}"
        );
    }

    #[test]
    fn offline_is_only_when_nothing_got_through() {
        use ureq::Timeout;
        assert!(describe(ureq::Error::HostNotFound).offline);
        assert!(describe(ureq::Error::ConnectionFailed).offline);
        assert!(describe(ureq::Error::Timeout(Timeout::Connect)).offline);
        let stalled = describe(ureq::Error::Timeout(Timeout::PerRead));
        assert!(!stalled.offline && stalled.reason.contains("stopped answering"));
        assert!(
            describe(ureq::Error::Tls("bad certificate"))
                .reason
                .contains("secure connection")
        );
    }

    #[test]
    fn the_token_goes_only_to_the_api() {
        assert!(sends_token("https://api.github.com/repos/a/b/releases?per_page=10"));
        assert!(sends_token("https://api.github.com/repos/a/b/releases/assets/1"));
        assert!(!sends_token(
            "https://github.com/a/b/releases/download/v1/manifest.json"
        ));
        assert!(!sends_token(
            "https://raw.githubusercontent.com/ME3Tweaks/x/bink2w64.dll"
        ));
        assert!(!sends_token("https://api.github.com.evil.example/"));
        assert!(!sends_token("http://api.github.com/repos/a/b"));
    }

    fn of(mod_id: &'static str) -> Want {
        Want {
            mod_id,
            bare_tags: mod_id == "me-coop",
            ..Want::of(&crate::catalog::CATALOG[0])
        }
    }

    fn release_of(mod_id: &str, version: &str) -> (String, Vec<u8>) {
        let mut raw = manifest(version);
        raw["mod"] = mod_id.into();
        let tag = match mod_id {
            "me-coop" => format!("v{version}"),
            _ => format!("{mod_id}-v{version}"),
        };
        (tag, json(raw))
    }

    fn answers_of(releases: &[(String, Vec<u8>)], token: bool) -> Answers {
        let refs: Vec<(&str, bool, Vec<u8>)> = releases.iter().map(|(t, b)| (t.as_str(), true, b.clone())).collect();
        let mut answers = Answers::new(&refs);
        answers.token = token.then(|| "t".into());
        answers
    }

    #[test]
    fn a_mod_reads_only_its_own_releases_from_a_shared_repository() {
        let releases: Vec<_> = (1..=20)
            .rev()
            .flat_map(|n| {
                [
                    release_of("other", &format!("1.0.{n}")),
                    release_of("me-coop", &format!("0.5.{n}")),
                ]
            })
            .collect();
        let mut answers = answers_of(&releases, true);
        let want = Want {
            installed: vec!["1.0.2".parse().unwrap()],
            ..of("other")
        };
        let fetched = answers.read_for(&want, &Known::new()).unwrap();
        let found = versions(&fetched);
        assert!(found.iter().all(|v| v.starts_with("1.0.")), "{found:?}");
        assert!(found.contains(&"1.0.2".to_string()), "{found:?}");
        assert_eq!(answers.downloads, 11);
        assert_eq!((fetched.skipped, fetched.others), (0, 20));
    }

    #[test]
    fn another_mods_lower_versions_dont_end_the_paging() {
        let releases: Vec<_> = (1..=75)
            .rev()
            .flat_map(|n| {
                [
                    release_of("other", &format!("1.0.{n}")),
                    release_of("me-coop", &format!("0.5.{n}")),
                ]
            })
            .collect();
        let mut answers = answers_of(&releases, true);
        let want = Want {
            installed: vec!["1.0.5".parse().unwrap()],
            ..of("other")
        };
        let fetched = answers.read_for(&want, &Known::new()).unwrap();
        assert!(
            versions(&fetched).contains(&"1.0.5".to_string()),
            "{:?}",
            versions(&fetched)
        );
        assert_eq!((answers.api, answers.downloads), (2, 11));
    }

    #[test]
    fn a_mod_past_the_pages_read_is_told_apart_from_none() {
        let mut releases: Vec<_> = (1..=300)
            .rev()
            .map(|n| release_of("me-coop", &format!("0.5.{n}")))
            .collect();
        releases.push(release_of("other", "0.1.0"));
        let mut answers = answers_of(&releases, false);
        let fetched = answers.read_for(&of("other"), &Known::new()).unwrap();
        assert!(fetched.found.is_empty() && fetched.cut_off, "{fetched:?}");
        assert_eq!((answers.api, answers.downloads, fetched.others), (3, 0, 300));
        let mut answers = answers_of(&releases, true);
        let fetched = answers.read_for(&of("other"), &Known::new()).unwrap();
        assert_eq!(versions(&fetched), ["0.1.0"]);
        assert!(!fetched.cut_off);
        assert_eq!((answers.api, answers.downloads), (4, 1));
    }

    #[test]
    fn a_tag_without_a_mods_prefix_is_still_judged() {
        let mut answers = Answers::new(&[("1.2.0", false, json(manifest("1.2.0")))]);
        assert_eq!(versions(&answers.read(&Known::new()).unwrap()), ["1.2.0"]);
    }
}
