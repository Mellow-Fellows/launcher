<!--
  This repository is generated: every file here is written by the Mellow Fellows' export tooling, and each export lands as
  one new commit. Pull requests are welcome all the same (see CONTRIBUTING.md): we port them into our sources by hand, and
  they ship with the next export, with you credited.

  Media: every image below is in media/. The screenshots are the launcher itself, rendered with sample data (versions,
  release notes and folders made up for the pictures).
-->

<p align="center"><img src="media/banner.png" alt="The Mellow Fellows Launcher: our co-op mods, ready in a click. Install, update and repair our mods, then start your game the way you always do." width="100%"></p>

<p align="center">
  <img src="media/badge-windows.png" alt="Windows" height="32">
  <img src="media/badge-linux-deck.png" alt="Linux + Steam Deck" height="32">
</p>

<p align="center">The Mellow Fellows' own launcher for our mods, starting with ME-Coop, our co-op mod for Mass Effect Legendary Edition.</p>

<p align="center"><a href="https://github.com/Mellow-Fellows/launcher/releases/latest"><b>Download the latest release</b></a> · <a href="https://discord.gg/sKvhjmZVBW"><b>Join our Discord</b></a> · <a href="https://www.mellow-fellows.eu">Website</a> · <a href="https://www.youtube.com/@MellowFellowsOfficial">YouTube</a> · <a href="https://www.patreon.com/cw/MellowFellows">Tip jar (Patreon)</a></p>

## Get a mod ready, then play the way you always do.

The launcher installs our mods, keeps them up to date, repairs them when something undoes them, and removes them again cleanly. It finds your game on its own, checks every file before anything in your game folder changes, and tells you in plain words what it's doing and why.

It doesn't replace your game's launcher or store. Once a mod is ready, you start your game as usual: from Steam, the EA app, or wherever you always do. No accounts, no ads, nothing to sign up for.

> [!NOTE]
> **New to modding? Then this is for you.** The launcher isn't a mod manager and won't ever be one: it only takes care of our own mods, so you can play them without knowing anything about modding.
>
> **Already modding your game?** Then you don't need it, and you're best off installing ME-Coop <a href="https://github.com/Mellow-Fellows/me-coop#installation">by hand</a>. If you use <a href="https://github.com/ME3Tweaks/ME3TweaksModManager">ME3Tweaks Mod Manager</a>, you most likely have the ASI loader it needs already, so you only copy our files into your game folder.

## How it works

<table>
  <tr>
    <td width="50%"><img src="media/library.png" alt="The Library: ME-Coop with an update available" width="100%"></td>
    <td><b>Your mods in one place</b><br><br>The Library shows each mod with what it needs right now: install, update, repair, or nothing at all. One button does it. ME-Coop is one card for all of Legendary Edition: Mass Effect 1 today, the other games once ME-Coop supports them.</td>
  </tr>
  <tr>
    <td width="50%"><img src="media/details.png" alt="ME-Coop's page: the update, its release notes and the versions" width="100%"></td>
    <td><b>See what's new before you update</b><br><br>Each mod's page has its release notes, the version you have, the newest one, and whether your game's version is supported. Back up your saves, open the game folder or collect logs for a bug report from there too.</td>
  </tr>
  <tr>
    <td width="50%"><img src="media/installing.png" alt="ME-Coop updating, step 4 of 4" width="100%"></td>
    <td><b>One click, a few seconds</b><br><br>The launcher downloads the release, checks every file against its checksum, and only then puts it in your game folder. If anything goes wrong on the way, your game stays exactly as it was.</td>
  </tr>
  <tr>
    <td width="50%"><img src="media/done.png" alt="Updated to v1.0.3: you're all set" width="100%"></td>
    <td><b>Then go play</b><br><br>When it's done, it tells you how to check the mod works in your game. Playing with friends? It reminds you that everyone needs the same version.</td>
  </tr>
</table>

## Careful with your game

<table>
  <tr>
    <td width="50%"><img src="media/what-gets-installed.png" alt="What gets installed: every file, what happens to it, and its SHA-256" width="100%"></td>
    <td><b>Nothing hidden</b><br><br>"What gets installed" lists every file the mod puts in your game folder, what happens to it, and its checksum, along with the source code the release was built from.</td>
  </tr>
  <tr>
    <td width="50%"><img src="media/needs-repair.png" alt="ME-Coop needs repair after Steam's file check" width="100%"></td>
    <td><b>Repairs in a click</b><br><br>Steam's "Verify integrity of game files" and the EA app's repair take out the ASI loader our mods need. The launcher notices, explains what happened, and puts it back in a few seconds.</td>
  </tr>
  <tr>
    <td width="50%"><img src="media/other-mods.png" alt="Your game has other mods: Install anyway or Cancel" width="100%"></td>
    <td><b>A heads-up about other mods</b><br><br>If your game has other mods (another ASI loader, ASI plugins, DLC mods), the launcher says which ones it found and what to know: ME-Coop might work with them, but that's untested so far, and everyone you play with needs the exact same mods. Whether you install it is up to you.</td>
  </tr>
  <tr>
    <td width="50%"><img src="media/backup-saves.png" alt="Back up your saves first?" width="100%"></td>
    <td><b>Your saves, backed up</b><br><br>Before the first install it offers to back up your saves into a zip in your Downloads folder. The button is on the mod's page too, whenever you want another one.</td>
  </tr>
</table>

### And the little things

- **Only versions that work:** the launcher checks your game's version and installs a mod only on a game build it supports. After a game patch, the mod waits until we've updated it.
- **Game running?** It waits until you close the game before it changes anything.
- **Offline is fine:** your installed mods keep working, the launcher remembers the last releases it saw, and you can still uninstall. Installing and updating wait until you're back online.
- **No admin rights:** it installs for your Windows user only. A game in a protected folder (the EA app's, in `C:\Program Files`) gets Windows' own permission prompt once, for that one folder, and never again.
- **Clean uninstall:** it removes only what it added, removes the ASI loader only if it installed it and nothing else uses it, and never touches your saves. The mod's own settings and logs stay on your PC, in case you come back.
- **An existing ASI loader stays:** one set up by ME3Tweaks Mod Manager is reused as it is.
- **Bug reports made easy:** "Collect logs for a bug report" puts the mod's logs from every game of the trilogy, the launcher's own log and a summary of what's installed where (other mods it found included) into one zip. If the game crashed recently and Windows kept a crash dump, you can include a small part of it: where it crashed, without the rest of the game's memory. Afterwards it offers to clear the game's logs, so your next report starts fresh.
- **Checks for updates by itself,** for the mods and the launcher: at start and every hour while it's open, or only when you press the button. Your choice in Settings.
- **Test builds** for our testers, switched on in Settings. Things may break there.
- **Made for the Steam Deck's screen** as well as a desktop's.

## Download and install

Get the newest release from the <a href="https://github.com/Mellow-Fellows/launcher/releases/latest">releases page</a>.

### Windows

1. Download `mellow-fellows-launcher_<version>_x64-setup.exe` and run it. It installs for your Windows user, without admin rights.
2. **Windows SmartScreen will warn you** ("Windows protected your PC"), because the installer isn't code-signed. Click **More info**, then **Run anyway**. We don't sign our releases because a code-signing certificate costs money every year, and the launcher is free. You can still check the file: it's exactly the bytes anyone can rebuild from the source (see [Builds are reproducible](#source-available)), and the release lists its SHA-256.

### Linux and the Steam Deck

1. Download `mellow-fellows-launcher_<version>_amd64.AppImage`. One file for every distribution, nothing to install.
2. Make it executable: `chmod +x mellow-fellows-launcher_*.AppImage`, or in your file manager: Properties › Permissions › "Is executable" (or "Allow executing file as program").
3. Double-click it.

**On the Steam Deck,** switch to desktop mode, download the AppImage there, make it executable in the file manager as above, and start it. The launcher finds games in Steam's libraries, Proton prefixes (the EA app added to Steam, as is usual on the Deck), Bottles, Heroic, Lutris and plain Wine prefixes; "Choose folder…" covers anywhere else. Once the mod is ready, go back to gaming mode and start the game as usual.

The AppImage needs FUSE, which nearly every distribution and the Steam Deck have. Without it, start it with `--appimage-extract-and-run`.

## First start

<table>
  <tr>
    <td width="50%"><img src="media/welcome.png" alt="The welcome screen: Co-op mods, ready in a click" width="100%"></td>
    <td width="50%"><img src="media/finding-games.png" alt="Finding your games: Steam, a folder, and the EA app in a Proton prefix" width="100%"></td>
  </tr>
</table>

A short welcome, then the launcher looks for your games and shows what it found: where each install is, which store it's from, and whether its version is supported. Pick the one the mods go into, add a folder it didn't find, and you're in your Library. You can rescan or change this any time in Settings.

## Privacy

- **No accounts, no telemetry, no ads.** The launcher doesn't phone home.
- **It talks only to GitHub:** to check our releases, to download a mod and the ASI loader (from ME3Tweaks' GitHub), and to check for a new version of itself. It sends nothing about you or your PC beyond what any download needs.
- **Your settings and install records stay on this PC,** in the launcher's data folder (`%LOCALAPPDATA%\eu.mellow-fellows.launcher` on Windows, `~/.local/share/eu.mellow-fellows.launcher` on Linux).
- **For testers:** private test builds can be read with a read-only GitHub token. The token is kept in your system's credential store (Windows' Credential Manager, or your desktop's keyring on Linux), never in a file, and is sent only to GitHub.

## Updating itself

<p align="center"><img src="media/launcher-update.png" alt="A new version of the launcher is ready: Restart to update" width="49%"></p>

When there's a new version of the launcher, the Library says so. **Restart to update** downloads it from this repository's releases, checks its signature against our key before installing it, and restarts the launcher in a few seconds. An update without our signature is refused.

## Something went wrong?

- **The mod doesn't work in your game?** On the mod's page, use **Collect logs for a bug report** and attach the zip to an issue in the mod's repository (for ME-Coop: <a href="https://github.com/Mellow-Fellows/me-coop">Mellow-Fellows/me-coop</a>).
- **The launcher itself misbehaves?** Open an issue here with our bug report form, and attach `launcher.log` from the data folder above. Tell us the version from the About page and your system.
- Looking for people to play with, or just want to say hi? Come by our <a href="https://discord.gg/sKvhjmZVBW">Discord</a>.

## Source available

**The source is public for transparency.** Everything that runs on your PC is published here, so you can see exactly what the launcher does with your game folder.

**Source available, not open source.** The launcher is under the [Mellow Fellows Noncommercial License 1.0](LICENSE.md), our own license, built on the PolyForm Noncommercial License (`LICENSE.md` explains how). Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see [CONTRIBUTORS](CONTRIBUTORS)). In short:

- **Free forever.** We promise it stays free of charge, with no ads, paywalls or paid features, in every version we publish, and we use contributed and fork code only in software like that. Nobody else may sell it or earn from it: no selling (alone or in bundles), paid add-ons, paid setup, paywalls, early access, donor perks, ads, tip requests inside it, or platform rewards. Being paid for your own work on the code is fine.
- **Use it, show it,** in videos and streams, monetized or not. Anyone, companies included, may rebuild our releases and compare them.
- **Fork it, fix it, share it** under the same license. Keep `LICENSE.md`, `THIRD-PARTY-NOTICES.txt` and `CONTRIBUTORS` with every copy you pass on, and add your own "Required Notice: Changes copyright …" line to `LICENSE.md` once you share builds.
- **Builds of your version** have a name of their own (or "Mellow Fellows Launcher (your name's fork)", never plain "Mellow Fellows Launcher"), show "based on the Mellow Fellows Launcher by the Mellow Fellows" with our mark and "Unofficial: not made or endorsed by the Mellow Fellows", and never pose as the official launcher. They should update from your own releases, not ours (`CONTRIBUTING.md` says how).
- **Publish your version's source** next to its builds, under the same license. By sharing your version you also give us the same rights in your changes as a contribution's, under the same promise.
- **Where to share:** publicly only in a public code repository with the source next to the files (such as a GitHub fork and its releases), or privately with people you know. Not on mod sites, app stores or file hosts. Linking to it from anywhere is fine; a page or post that offers or links to your builds says they are unofficial.
- **Reusing code:** a program that takes code from the launcher counts as a version of it: it comes under this same license, shows the same credit, and stays off mod sites and app stores too. GPL or MIT projects can't take it. Ideas and techniques are free for anyone.
- **Official builds** come only from us: the releases of https://github.com/Mellow-Fellows/launcher and the download pages we link from there. Check yours against the release's checksums.

The `LICENSE.md` file is binding; this is only a summary. Builds contain third-party code under its own licenses (the Rust crates, the libraries the Linux AppImage bundles, the fonts and icons), and Windows builds contain Microsoft's Visual C++ runtime: see `THIRD-PARTY-NOTICES.txt` (also in About). The source of their LGPL, GPL and MPL parts is in the `sources-…` release each release's notes link. Rebuilding the Windows installer uses Microsoft's build tools under [Microsoft's terms](https://visualstudio.microsoft.com/license-terms/); a company may need a paid Visual Studio license.

**Our tooling stays private.** We publish the launcher's own code: everything that goes into the release, and the files to build it. Our development tools (test drivers, sample releases, our export and release tooling) and our internal notes aren't part of it, and the published code has its comments stripped.

**Builds are reproducible.** Every release is built by GitHub Actions in this repository, from the tagged source, in a pinned build container, and it's published only if that build is byte-identical to the one we tested. Anyone can rebuild it and get byte-identical files, so a release can't contain anything the source doesn't. Each release lists its files' SHA-256 hashes, and [`build/reproduce.sh`](build/reproduce.sh) rebuilds one and compares its files for you (it needs Docker). Every month this repository rebuilds the latest release itself and opens an issue if the bytes don't match ([`rebuild.yml`](.github/workflows/rebuild.yml)).

**Bug reports are appreciated.** Found a bug? Open an issue with our bug report form, and attach your `launcher.log`.

## Who made this

<img src="media/mellow-fellows-monogram.svg" alt="Mellow Fellows logo" width="96" align="left">

We're the <a href="https://www.mellow-fellows.eu">Mellow Fellows</a>: Konstantin and Dominik, two friends who simply wanted to play Mass Effect together. We built this launcher so getting our mods running is one click, not a list of steps. If you'd like to say thanks, our <a href="https://www.patreon.com/cw/MellowFellows">Patreon</a> is a completely optional tip jar. Follow along on <a href="https://www.youtube.com/@MellowFellowsOfficial">YouTube</a>, or hang out with us on <a href="https://discord.gg/sKvhjmZVBW">Discord</a>.

We're both software engineers by trade and have been building software for over 15 years. The launcher and our mods are our own projects, so here every call is ours: what they should be, how they're built and when they're good enough to ship. AI is one of the tools we use for them, just like in our regular jobs: we write very little code by hand these days, and our work has shifted from writing code to architecting it.

<br clear="left">

## Thanks

The launcher stands on some excellent open-source work:

- **<a href="https://gpui.rs">GPUI</a>** by the makers of the <a href="https://zed.dev">Zed</a> editor, and the other Rust crates it's built with: everything you see.
- **<a href="https://github.com/ME3Tweaks/LEBinkProxy">LEBinkProxy</a>** by <a href="https://github.com/ME3Tweaks">ME3Tweaks</a>: the ASI loader the launcher installs for our mods, used with thanks.
- **Fraunces, Nunito and JetBrains Mono:** the fonts, under the SIL Open Font License 1.1.
- **<a href="https://simpleicons.org">Simple Icons</a>:** the brand icons, under CC0.
- **BioWare and EA**, for Mass Effect.

Mass Effect is a trademark of Electronic Arts Inc. Steam and Steam Deck are trademarks of Valve Corporation; Windows is a trademark of Microsoft. The Mellow Fellows Launcher is an unofficial fan project, not affiliated with or endorsed by Electronic Arts, BioWare, Valve or Microsoft, and our mods need your own copy of the game.
