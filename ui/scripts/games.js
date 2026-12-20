// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
async function pageGames({ setup }) {
  const hash = location.hash;
  if (!libraryLoaded && appSettings.checkAtStart) {
    try {
      await loadLibrary(true);
    } catch (error) {
      showError("Couldn't check for updates.", error);
    }
  }
  const data = await call('games');
  if (libraryLoaded && location.hash === hash) showCheckProblem(libraryEntries);
  const { root, fields } = clone('tpl-page-games');
  fields.step.hidden = !setup;
  fields.setupFoot.hidden = !setup;
  const draw = (found) => {
    fields.lookedIn.textContent = found.installs.length
      ? `We looked in ${listText(found.lookedIn)}. Here's what we found.`
      : `We looked in ${listText(found.lookedIn)} and found nothing yet.`;
    renderGameRows(fields.list, found.installs);
    fields.why.hidden = !found.installs.some((i) => i.supported === false);
  };
  draw(data);
  fields.rescan.addEventListener('click', () => rescan(fields.rescan, draw));
  fields.choose.addEventListener('click', chooseFolder);
  fields.done.addEventListener('click', async () => {
    await call('set_settings', { change: { welcomeDone: true } });
    appSettings.welcomeDone = true;
    location.hash = '#library';
  });
  return root;
}

async function rescan(button, draw) {
  try {
    draw(await spinWhile(button, () => call('games')));
  } catch (error) {
    showError("Couldn't look for the games.", error);
  }
}

const UNCHECKED = {
  notChecked: 'Not checked for updates yet',
  failed: "Couldn't check for updates",
  noRelease: 'No mod release yet',
};

function actionRuns() {
  if (running) showError('One thing at a time.', 'Wait until the install, update, repair or uninstall is done, then try again.');
  return running;
}

function renderGameRows(list, installs) {
  const several = installs.length > 1;
  list.replaceChildren(...installs.map((install) => {
    const { root, fields } = clone('tpl-game-row');
    const [tile, store] = STORES[install.store];
    if (tile) fields.store.textContent = tile;
    else fields.store.append(icon('folder', { size: '' }));
    fields.title.textContent = install.gameTitle;
    const prefix = install.prefix && (PREFIXES[install.prefix.kind] ?? PREFIXES.wine)(install.prefix.name);
    const where = prefix ? `${store} in ${prefix}` : store;
    fields.meta.textContent = install.version ? `${where} · game version ${install.version}` : where;
    if (several && install.picked) fields.meta.textContent += ' · the mods go here';
    if (several && !install.picked && (install.supported !== false || install.recorded)) {
      fields.pick.hidden = false;
      fields.pick.addEventListener('click', async () => {
        if (actionRuns()) return;
        try {
          await call('pick_install_for_mods', { path: install.path });
          route();
        } catch (error) {
          showError("Couldn't pick that install.", error);
        }
      });
    }
    fields.path.textContent = install.path;
    fields.path.title = install.path;
    if (install.supported === true) setTag(fields.tag, fields.tagText, 'ok', 'Supported');
    else if (install.supported === false) setTag(fields.tag, fields.tagText, 'danger', "This game version isn't supported yet");
    else {
      setTag(fields.tag, fields.tagText, 'neutral', UNCHECKED[install.unchecked] ?? 'Not checked for updates yet');
      fields.tag.title = 'Whether the mods support this game version shows once we know their releases.';
    }
    if (install.chosen) {
      fields.remove.hidden = false;
      fields.remove.addEventListener('click', async () => {
        if (actionRuns()) return;
        await call('remove_folder', { path: install.path });
        route();
      });
    }
    fields.buttons.hidden = fields.pick.hidden && fields.remove.hidden;
    return root;
  }));
}

async function chooseFolder() {
  if (actionRuns()) return;
  clearNotices('choose');
  const path = await window.__TAURI__.dialog.open({ directory: true, title: 'Choose the game folder' });
  if (!path) return;
  try {
    await call('add_folder', { path });
    await route();
  } catch (error) {
    showBanner('danger', "That's not a game folder we know.", String(error), { key: 'choose' });
  }
}
