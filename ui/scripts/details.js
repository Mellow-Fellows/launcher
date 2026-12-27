// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
async function pageDetails(modId) {
  const hash = location.hash;
  const data = await call('details', { modId });
  const entry = data.entry;
  const { root, fields } = clone('tpl-page-details');
  const view = entry.running ? runningView(cardView(entry)) : cardView(entry);
  if (entry.running) root.dataset.running = '';

  fields.game.textContent = entry.game;
  fields.name.textContent = entry.name;
  setTag(fields.tag, fields.tagText, ...view.tag);
  if (entry.running) setTag(fields.tag, fields.tagText, 'neutral', 'Game is running');
  if (entry.latest && entry.latest.channel === 'test') fields.tag.after(testTag());
  fields.about.textContent = entry.about;
  fields.disclaimer.textContent = entry.disclaimer;

  const state = entry.state && ['installed', 'recorded'].includes(entry.state.kind) ? entry.state : null;
  if (state && state.version && !damage(state) && !state.gameChanged) {
    fields.verified.hidden = false;
    fields.verifiedText.append('Installed · ', span('mono', `v${state.version}`), ' · Verified');
  }

  const action = view.action && view.action[3] && !view.action[3].startsWith('#') ? [...view.action] : null;
  if (action && action[3] === 'update') action[2] = `Update to v${state.update}`;
  setAction(fields.action, fields.actionIcon, fields.actionText, action, (what) =>
    runAction(entry, what, { tag: fields.tag, tagText: fields.tagText, replace: fields.progress, hide: [fields.actions] }));

  if (entry.install) {
    fields.folder.hidden = false;
    fields.folder.addEventListener('click', () =>
      call('open_folder', { which: 'game', modId }).catch((e) => showError("Couldn't open the game folder.", e)));
  }
  if (data.saves) {
    fields.backup.hidden = false;
    fields.backup.addEventListener('click', () => makeZip(fields.backup, 'backup_saves', modId,
      'Your saves are backed up.', "The backup didn't go through."));
  }
  fields.logs.hidden = false;
  fields.logs.addEventListener('click', async () => {
    fields.logs.disabled = true;
    await collectLogs(modId);
    fields.logs.disabled = false;
  });
  if (state || data.recorded) {
    fields.uninstall.hidden = false;
    fields.uninstall.disabled = entry.running;
    if (entry.running) fields.uninstall.title = 'Close the game to uninstall.';
    fields.uninstall.addEventListener('click', () => uninstall(entry, data, fields));
  }

  fields.installed.textContent = state ? (state.version ? `v${state.version}` : 'unknown')
    : data.recorded ? `v${data.recorded}` : '—';
  fields.latest.textContent = entry.latest ? `v${entry.latest.version}` : '—';
  if (entry.latest && entry.lastChecked != null) {
    fields.latest.append(span('kv__note', ` · last checked ${formatWhen(entry.lastChecked)}`));
  }
  if (data.gameBuild) {
    fields.gameVersion.append(span('mono', data.gameBuild), span('is-ok', ' · supported'));
  } else if (entry.state && entry.state.kind === 'notSupported') {
    fields.gameVersion.append(span('mono', entry.gameVersion || 'unknown'), ' · not supported yet');
  } else if (entry.gameVersion) {
    fields.gameVersion.append(span('mono', entry.gameVersion));
  } else {
    fields.gameVersion.textContent = entry.install ? '—' : 'not found';
  }

  if (entry.games.length) {
    const why = { notSupported: ' (version not supported yet)', notThere: ' (not installed)' };
    fields.gamesLabel.hidden = false;
    fields.games.hidden = false;
    fields.games.textContent = listText(entry.games.map((g) => g.title + (why[g.state] ?? '')));
  }

  if (entry.others) {
    fields.othersLabel.hidden = false;
    fields.others.hidden = false;
    fields.others.textContent = sentence(othersText(entry.others, false));
  }

  const kind = entry.check ? entry.check.kind : 'notChecked';
  const noNotes = !entry.latest && ['notChecked', 'failed', 'noSource'].includes(kind)
    ? "Release notes show here once we've checked for updates." : 'No release yet.';
  renderNotes(fields, data.notes, noNotes);
  renderInstalls(fields, entry, data);
  if (location.hash === hash) showCheckProblem([entry]);
  return root;
}

function renderNotes(fields, notes, none) {
  const block = (release) => {
    const part = document.createDocumentFragment();
    const heading = el('h4', '', `v${release.version} · ${formatDate(release.released)}`);
    if (release.channel === 'test') heading.append(testTag());
    part.append(heading, renderMarkdown(release.notes));
    return part;
  };
  if (!notes.length) {
    fields.notes.append(el('p', '', none));
    return;
  }
  fields.notes.append(block(notes[0]));
  if (notes.length > 1) {
    fields.allNotes.hidden = false;
    fields.allNotes.addEventListener('click', () => {
      fields.notes.append(...notes.slice(1).map(block));
      fields.allNotes.hidden = true;
    });
  }
}

function renderInstalls(fields, entry, data) {
  if (!data.files.length) {
    fields.installs.hidden = true;
    return;
  }
  const rows = [];
  const row = (path, what, hash) => {
    const tr = el('tr');
    const file = el('td');
    file.append(span('mono', path.replaceAll('/', '\\')));
    const shown = el('td');
    if (hash) shown.append(span('hash', hash.length === 64 ? `${hash.slice(0, 4)} ${hash.slice(4, 8)} … ${hash.slice(-4)}` : hash));
    tr.append(file, el('td', '', what), shown);
    rows.push(tr);
  };
  for (const file of data.files) row(file.path, `Added: ${entry.name}`, file.sha256);
  for (const loader of data.loaders) {
    if (loader.willInstall) {
      row(loader.path, `Added: ${loader.name}, the ASI loader by ME3Tweaks`, loader.sha256);
      const name = loader.path.split('/').pop();
      row(loader.original, `Renamed: the game's own ${name}, kept unchanged`, 'unchanged');
    } else {
      row(loader.path, 'Kept: the ASI loader that is already set up', 'unchanged');
    }
  }
  fields.files.replaceChildren(...rows);
  const changed = data.files.length + 2 * data.loaders.filter((l) => l.willInstall).length;
  fields.installsSummary.textContent = `${count(changed, 'file')} in your game folder · built from public source`;
  fields.installsIntro.textContent = `Everything ${entry.name} puts in your game folder. It changes nothing outside it, apart from the save backup if you ask for one.`;
  fields.commit.textContent = data.commit ? `commit ${data.commit.slice(0, 7)}` : '';
  if (data.source) fields.source.href = data.source;
  else fields.source.remove();
  fields.copy.addEventListener('click', async () => {
    const lines = data.files.map((f) => `${f.sha256}  ${f.path}`);
    lines.push(...data.loaders.map((l) => `${l.sha256}  ${l.path}`));
    try {
      await navigator.clipboard.writeText(`${lines.join('\n')}\n`);
      fields.copyText.textContent = 'Copied';
    } catch (error) {
      showError("Couldn't copy the checksums.", error);
    }
  });
}

async function makeZip(button, command, modId, done, failed) {
  button.disabled = true;
  try {
    const path = await call(command, { modId });
    showBanner('ok', done, `It's in your Downloads folder: ${path}`);
  } catch (error) {
    showError(failed, error);
  } finally {
    button.disabled = false;
  }
}

async function uninstall(entry, data, fields) {
  const confirmed = await confirmDialog('tpl-dialog-uninstall', (dialog) => {
    dialog.title.textContent = `Uninstall ${entry.name}?`;
    dialog.removed.textContent = `${entry.name} is removed from your game folder.`;
    dialog.loader.textContent = data.restoresLoader === 'all'
      ? 'The loader we added is removed, and the game file we renamed gets its name back.'
      : data.restoresLoader === 'some'
        ? 'The loader we added is removed, and the game file we renamed gets its name back, except where other mods still use it or a game file check already did that.'
      : data.loaderGone
        ? "The loader we added is already gone: a game file check put the game's own file back."
        : 'The ASI loader stays: another mod manager set it up, or other mods still use it.';
  });
  if (confirmed) {
    runAction(entry, 'uninstall', { tag: fields.tag, tagText: fields.tagText, replace: fields.progress, hide: [fields.actions] });
  }
}
