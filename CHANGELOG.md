# Changelog

What changed in each release of the Mellow Fellows Launcher, newest first. Each release's notes on GitHub are its section here.

## 1.0.3 (2027-01-02)

- **Faster and lighter.** We rebuilt the launcher's interface from scratch. It opens in a moment, reacts as soon as you click, and takes less than half the memory next to your game. The Linux download is now about 10 MB instead of 82.
- **Checks for updates by itself.** While it's open, the launcher now looks for new versions of our mods and of itself every hour. "Check for updates" now covers both, too. If you'd rather only check by hand, turn off "Check automatically" in Settings.
- **Crash reports.** If a game crashed recently on Windows, "Collect logs for a bug report" can now include the crash report, if you want. We scrub personal data from it first.
- **Leaner bug reports.** The zip now has only log files, no longer the mod's settings.
- **Clearer uninstall.** The dialog now says that the mod's settings and logs stay on your PC.
- **Less motion.** If you've turned animations off in your system, the launcher now stands still too.

## 1.0.2 (2026-12-27)

- **One ME-Coop for all of Legendary Edition.** ME-Coop's card is now ready for more games of the trilogy. ME-Coop supports Mass Effect 1 today; once a release brings another game, the launcher installs, updates and repairs it from the same card.
- **Bug reports from every game.** "Collect logs for a bug report" now takes the logs of all three games, also where a part was put in by hand. Afterwards it offers to clear the game's logs, so your next report starts fresh; the zip keeps its copy.
- **For two or three players.** The launcher's texts now speak of your friends, not of one partner: ME-Coop is for up to three of you.
- **Other mods: untested, not ruled out.** If your game has other mods, the launcher now says what we know: ME-Coop might work with them, but we haven't tested that yet, and everyone you play with needs the exact same mods. The logs for a bug report name the mods it found.

## 1.0.1 (2026-12-20)

No changes to the launcher itself. 1.0.0 was released while this repository was still private, so GitHub made no build attestation for it. 1.0.1 is released with the repository public, so its AppImage and installer come with a proper build attestation: GitHub's signed record of the source and the workflow that built them. Check one with `gh attestation verify <file> -R Mellow-Fellows/launcher`.

## 1.0.0 (2026-12-20)

The first public release of the Mellow Fellows Launcher: our own launcher for our mods, starting with ME-Coop, our co-op mod for Mass Effect Legendary Edition.

- **Get a mod ready, then play as usual.** It installs, updates and repairs our mods, and removes them again without a trace. It finds your game on its own; you keep starting it from Steam, the EA app or wherever you always do.
- **Careful with your game.** Every file is checked before anything in your game folder changes, and after a "Verify integrity" or a repair in your store, it puts the mod's loader back in a click.
- **Your saves and bug reports.** It offers to back up your saves before the first install, and collects all logs into one zip when you want to report a bug.
- **Windows, Linux and the Steam Deck.** No admin rights needed, and it keeps itself up to date.
