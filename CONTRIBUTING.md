# Contributing to the Mellow Fellows Launcher

Thanks for helping. Bug reports and pull requests are both welcome.

## Bug reports

Open an issue with the bug report form. Please say:

- which build you run: the version and build from the About page, your system (Windows, or which Linux, the Steam Deck included), and whether it is an official release (its files match the release's checksums) or a modified version (issues with modified versions go to their makers);
- what happened and what you expected;
- and attach `launcher.log` from the launcher's data folder (`%LOCALAPPDATA%\eu.mellow-fellows.launcher\` on Windows, `~/.local/share/eu.mellow-fellows.launcher/` on Linux). It names your game folders, which may contain your user name.

A problem inside a game with one of our mods goes to that mod's repository; the launcher's "Collect logs for a bug report" gathers what it needs.

Code you post in an issue is used only if you grant it under term 8 of the license: the form has a box for that.

## Pull requests

- This repository is generated from our working copy, with the comments removed. We apply your change there by hand, it ships with the next update of this repository, and we close your pull request with a link to it. Comments in your change are welcome; they stay in our source.
- Keep changes focused, explain what and why, and say how you tested (Windows or Linux, which game install). We run our own tests before anything ships.
- Don't include code or files from any game, or decompiled code. Ask first if you think code under another license is needed, and list it in the pull request. Say which parts you made with AI tools.
- **Ticking the grant box in the pull request template is your grant**, for the pull request and every commit in it. You give us (Konstantin Köppe and Dominik König) all rights in `LICENSE.md`, term 8.2: in short, a lasting, non-exclusive right to use, change, combine, publish and distribute your contribution and to pass that right on, also with comments removed and under other terms. We promise (term 8.4) to use your contribution only in software everyone gets free of charge, with no ads, paywalls or paid features, and whoever we pass the rights to is bound by that promise. You keep your copyright and may use your code anywhere else. Term 8 decides. We port no pull request without the ticked boxes.
- Your name or handle, as you choose, goes into `CONTRIBUTORS` and into the commit that takes your change; or none, if you ask.

## Your own version

Forking this repository to send pull requests needs nothing more: a fork that offers no builds only keeps the license files and doesn't pose as the official Mellow Fellows Launcher. A public fork is shared with others, though, so it gives us the rights of term 5.7 in its changes; a pull request alone doesn't, there only the ticked box (term 8) does. A build you send the friends you test a change with, just for that test, may keep our credits if it shows "Test build, not an official release" where the launcher shows its version; give them its source too.

You may fork, change and share the Mellow Fellows Launcher under the Mellow Fellows Noncommercial License 1.0 (`LICENSE.md`). In short (the license decides):

- keep `LICENSE.md`, `THIRD-PARTY-NOTICES.txt` and `CONTRIBUTORS` with every copy you pass on, and once you share builds, add your own "Required Notice: Changes copyright …" line to `LICENSE.md`;
- give builds of your version a name of its own, or "Mellow Fellows Launcher (your name's fork)", never plain "Mellow Fellows Launcher", and a version with a suffix of your own (such as 1.4.2-alex.1);
- a build of your version shows "[its name] · based on the Mellow Fellows Launcher by the Mellow Fellows" with our mark, and "Unofficial: not made or endorsed by the Mellow Fellows", where ours shows its credit (the About page, the footer, the welcome page), and never poses as the official Mellow Fellows Launcher;
- publish your version's source next to its builds, under the same license and with no added terms; sharing your version also gives us the same rights in your changes as a contribution's (`LICENSE.md`, term 5.7), under the same promise (term 8.4): only in software everyone gets free of charge, with no ads, paywalls or paid features;
- never charge for it or earn from it;
- share it publicly only in a public code repository (GitHub, GitLab, Codeberg) with its source, or privately with people you know; not on mod sites, app stores or file hosts. Links from anywhere are fine; a page or post that offers or links to your builds says they are unofficial.

A build of your version should update itself from your own releases, not from ours: set `PUBLIC_REPO` in `src-tauri/src/launcher_update.rs` and the public key in `src-tauri/updater-key.pub` to your own (`cargo tauri signer generate` makes a key). Otherwise our next release replaces your build.

To get a fix into the official Mellow Fellows Launcher the quickest way, send it as a pull request.
