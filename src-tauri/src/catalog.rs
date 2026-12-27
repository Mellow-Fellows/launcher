// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub game_id: &'static str,
    pub game: &'static str,
    pub game_title: &'static str,
    pub description: &'static str,
    pub about: &'static str,
    pub disclaimer: &'static str,
    pub next: &'static str,
    pub repo: Option<&'static str>,
    pub bare_tags: bool,
    pub logs: &'static [&'static str],
}

pub const CATALOG: &[CatalogEntry] = &[CatalogEntry {
    id: "me-coop",
    name: "ME-Coop",
    game_id: "me-le",
    game: "Mass Effect Legendary Edition",
    game_title: "Mass Effect Legendary Edition",
    description: "Play the campaign together: the host is Shepard, friends take over squadmates.",
    about: "Play the campaign together, with one or two friends. The host plays Shepard and runs the game; friends \
                join and take over Shepard's squadmates. Everyone needs the same ME-Coop version. Which games it works \
                in is listed under Versions.",
    disclaimer: "Unofficial fan mod. Not affiliated with or endorsed by Electronic Arts or BioWare. Mass Effect \
                     is a trademark of EA International (Studio and Publishing) Ltd.",
    next: "Start {games} as usual. Look for CO-OP MOD under the logo on the main menu.",
    repo: Some("Mellow-Fellows/me-coop"),
    bare_tags: true,
    logs: &[
        "Game/ME1/Binaries/Win64/MECoop",
        "Game/ME1/Binaries/Win64/Logs/bink2w64_proxy.log",
        "Game/ME2/Binaries/Win64/MECoop",
        "Game/ME2/Binaries/Win64/Logs/bink2w64_proxy.log",
        "Game/ME3/Binaries/Win64/MECoop",
        "Game/ME3/Binaries/Win64/Logs/bink2w64_proxy.log",
    ],
}];
