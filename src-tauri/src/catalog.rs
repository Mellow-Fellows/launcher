// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub game_id: &'static str,
    pub part: &'static str,
    pub game: &'static str,
    pub game_title: &'static str,
    pub description: &'static str,
    pub about: &'static str,
    pub disclaimer: &'static str,
    pub next: &'static str,
    pub coming_later: bool,
    pub repo: Option<&'static str>,
    pub bare_tags: bool,
}

pub const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: "me-coop",
        name: "ME-Coop",
        game_id: "me-le",
        part: "ME1",
        game: "Mass Effect 1 · Legendary Edition",
        game_title: "Mass Effect Legendary Edition",
        description: "Play the campaign together: the host is Shepard, the partner takes over a squadmate.",
        about: "Play the Mass Effect 1 campaign together. The host plays Shepard and runs the game; the partner \
                joins and takes over one of Shepard's squadmates. You both need the same ME-Coop version.",
        disclaimer: "Unofficial fan mod. Not affiliated with or endorsed by Electronic Arts or BioWare. Mass Effect \
                     is a trademark of EA International (Studio and Publishing) Ltd.",
        next: "Start Mass Effect 1 as usual. Look for CO-OP MOD under the logo on the main menu.",
        coming_later: false,
        repo: Some("Mellow-Fellows/me-coop"),
        bare_tags: true,
    },
    CatalogEntry {
        id: "me2-coop",
        name: "ME2-Coop",
        game_id: "me-le",
        part: "ME2",
        game: "Mass Effect 2 · Legendary Edition",
        game_title: "Mass Effect Legendary Edition",
        description: "We're working on it. It shows up here when there's something to try.",
        about: "",
        disclaimer: "",
        next: "",
        coming_later: true,
        repo: None,
        bare_tags: false,
    },
];
