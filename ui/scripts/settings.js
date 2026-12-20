// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
async function pageSettings() {
  const [settings, games] = await Promise.all([call('get_settings'), call('games')]);
  const { root, fields } = clone('tpl-page-settings');

  renderGameRows(fields.list, games.installs);
  fields.rescan.addEventListener('click', () => rescan(fields.rescan, (found) => renderGameRows(fields.list, found.installs)));
  fields.choose.addEventListener('click', chooseFolder);

  const toggle = (input, key) => {
    input.checked = settings[key];
    input.addEventListener('change', async () => {
      try {
        await call('set_settings', { change: { [key]: input.checked } });
        appSettings[key] = input.checked;
      } catch (error) {
        input.checked = !input.checked;
        showError("Couldn't save that.", error);
      }
    });
  };
  toggle(fields.checkAtStart, 'checkAtStart');
  toggle(fields.testBuilds, 'testBuilds');

  fields.dataDir.textContent = settings.dataDir;
  fields.dataDir.title = settings.dataDir;
  fields.openData.addEventListener('click', () =>
    call('open_folder', { which: 'data' }).catch((e) => showError("Couldn't open the folder.", e)));
  fields.welcomeHint.textContent = settings.welcomeDone ? 'Show it again next start' : 'Shows at the next start';
  fields.resetWelcome.addEventListener('click', async () => {
    await call('set_settings', { change: { welcomeDone: false } });
    appSettings.welcomeDone = false;
    fields.welcomeHint.textContent = 'Shows at the next start';
  });

  const showPrivate = async (shown) => {
    fields.private.hidden = !shown;
    try {
      await call('set_settings', { change: { developer: shown } });
    } catch (error) {
      showError("Couldn't save that.", error);
    }
  };
  fields.private.hidden = !settings.developer;
  fields.hidePrivate.addEventListener('click', () => showPrivate(false));
  let typed = '';
  const onKey = (event) => {
    if (!root.isConnected) {
      document.removeEventListener('keydown', onKey);
      return;
    }
    if (event.key.length !== 1 || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.target.closest && event.target.closest('input, textarea')) return;
    typed = (typed + event.key.toLowerCase()).slice(-'developer'.length);
    if (typed === 'developer' && fields.private.hidden) {
      showPrivate(true);
      fields.private.scrollIntoView({ block: 'nearest' });
    }
  };
  document.addEventListener('keydown', onKey);

  const store = settings.tokenStore;
  fields.tokenWhere.replaceChildren(
    `In ${store.name}, listed as “`, el('strong', '', store.entry),
    '”. Not in a file, and once saved the launcher never shows it again, not even here.');
  const repos = [...Object.values(settings.privateRepos ?? {}).filter(Boolean), ...(settings.launcherRepo ? [settings.launcherRepo] : [])]
    .filter((repo, i, all) => all.findIndex(r => r.toLowerCase() === repo.toLowerCase()) === i);
  const owner = (repos[0] ?? 'Mellow-Fellows').split('/')[0];
  const prefill = {
    name: 'Mellow Fellows Launcher',
    description: 'Reads test builds for the Mellow Fellows Launcher',
    target_name: owner,
    expires_in: '90',
    contents: 'read',
  };
  const create = el('a', 'link', 'Create one on GitHub');
  create.href = 'https://github.com/settings/personal-access-tokens/new?'
    + Object.entries(prefill).map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join('&');
  const paragraph = (...parts) => {
    const p = el('p', 'notice__text');
    p.append(...parts);
    return p;
  };
  fields.tokenHow.replaceChildren(
    create, ': the form opens filled in (owner ', el('strong', '', owner), ', read-only access to contents, 90 days).');
  fields.tokenHow.after(
    paragraph('There, under “Repository access”, choose “Only select repositories” and pick ',
      repos.length ? el('strong', '', listText(repos)) : 'the repositories below',
      '. Leave the other permissions as they are, then “Generate token” and paste it above (it starts with ',
      el('span', 'mono', 'github_pat_'), ').'),
    paragraph(`If ${owner} approves tokens first, it works once an admin has. Remove deletes it here; you can also `
      + 'delete it on GitHub.'));
  if (store.error) {
    fields.tokenWhere.textContent = `Your system has no password store the launcher can use (${store.error}), so a token can't be saved here.`;
    fields.token.disabled = true;
    fields.saveToken.disabled = true;
  }
  const tokenState = (has) => {
    fields.removeToken.hidden = !has;
    fields.token.value = '';
    fields.token.placeholder = has ? 'Saved · paste to replace' : 'github_pat_…';
  };
  tokenState(settings.hasToken);
  fields.saveToken.addEventListener('click', async () => {
    if (!fields.token.value.trim()) return;
    try {
      await call('set_token', { token: fields.token.value });
      libraryStale = true;
      sourceChanges += 1;
      tokenState(true);
      showBanner('ok', 'The token is saved.', '');
    } catch (error) {
      showError("Couldn't save the token.", error);
    }
  });
  fields.removeToken.addEventListener('click', async () => {
    try {
      await call('set_token', { token: '' });
      libraryStale = true;
      sourceChanges += 1;
      tokenState(false);
    } catch (error) {
      showError("Couldn't remove the token.", error);
    }
  });
  const inputs = {};
  fields.repos.replaceChildren(...settings.mods.map((mod) => {
    const row = clone('tpl-repo-row');
    row.fields.label.textContent = mod.name;
    row.fields.label.htmlFor = `repo-${mod.id}`;
    row.fields.input.id = `repo-${mod.id}`;
    row.fields.input.value = settings.privateRepos[mod.id] || '';
    inputs[mod.id] = row.fields.input;
    return row.root;
  }));
  fields.saveRepos.addEventListener('click', async () => {
    const privateRepos = Object.fromEntries(Object.entries(inputs).map(([id, input]) => [id, input.value.trim()]));
    try {
      await call('set_settings', { change: { privateRepos } });
      libraryStale = true;
      sourceChanges += 1;
      showBanner('ok', 'The repositories are saved.', 'The Library checks them next time you open it.');
    } catch (error) {
      showError("Couldn't save the repositories.", error);
    }
  });
  return root;
}
