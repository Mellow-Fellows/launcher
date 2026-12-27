// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
let libraryEntries = [];
let libraryLoaded = false;
let libraryStale = false;
let sourceChanges = 0;
let checkProblemDismissed = false;

async function loadLibrary(refresh) {
  const changes = sourceChanges;
  libraryEntries = await call('library', { refresh });
  if (refresh) {
    checkProblemDismissed = false;
    if (sourceChanges === changes) libraryStale = false;
  }
  libraryLoaded = true;
  const waiting = libraryEntries.filter((e) => {
    const view = cardView(e);
    return view.action && ['update', 'repair'].includes(view.action[3]);
  }).length;
  const badge = document.getElementById('update-count');
  badge.hidden = waiting === 0;
  badge.replaceChildren(span('sr', 'Needs attention: '), String(waiting));
}

async function pageLibrary() {
  const { root, fields } = clone('tpl-page-library');
  const refresh = libraryStale || (!libraryLoaded && appSettings.checkAtStart);
  const hash = location.hash;
  await loadLibrary(refresh);
  fields.cards.replaceChildren(...libraryEntries.map(renderCard));
  const when = libraryEntries.map((e) => e.lastChecked).filter((t) => t != null);
  if (when.length) {
    fields.checked.hidden = false;
    fields.checked.textContent = `Last checked for updates ${formatWhen(Math.min(...when))}.`;
  }
  if (location.hash === hash) {
    showLauncherUpdate();
    showCheckProblem(libraryEntries);
  }
  fields.check.addEventListener('click', () => checkAgain(fields.check));
  return root;
}

async function checkAgain(button) {
  if (running) return;
  try {
    await spinWhile(button, () => loadLibrary(true));
    clearNotices('check');
    await route();
  } catch (error) {
    showError("Couldn't check for updates.", error);
  }
}

function showCheckProblem(entries) {
  const failed = entries.find((e) => e.check && e.check.kind === 'failed');
  if (!failed || checkProblemDismissed) {
    clearNotices('check');
    return;
  }
  const action = { label: 'Try again', run: checkAgain };
  const onDismiss = () => {
    checkProblemDismissed = true;
  };
  if (failed.check.offline) {
    showBanner('info', "You're offline.",
      "We can't check for updates right now. That's fine: your installed mods keep working, and you can still uninstall. Installing and updating wait until you're back online.",
      { key: 'check', iconName: 'offline', action, onDismiss });
  } else {
    showBanner('danger', "We couldn't check for updates.",
      `${sentence(failed.check.reason)} Your installed mods keep working, and you can still uninstall.`,
      { key: 'check', action, onDismiss });
  }
}

function damage(state) {
  const parts = [];
  if (state.missing) parts.push(`${count(state.missing, 'file')} missing`);
  if (state.changed) parts.push(`${count(state.changed, 'file')} changed`);
  if (state.loader === 'undone') parts.push('loader removed');
  if (state.loader === 'missing') parts.push('loader missing');
  if (state.loader === 'unknown') parts.push('loader unknown');
  return parts.join(' · ');
}

const STORE_CHECK = { steam: 'A Steam “verify files”', eaApp: 'An EA app repair' };
const STORE_FIX = { steam: "verify the game's files in Steam", eaApp: 'repair the game in the EA app' };

function othersText(others, names = true) {
  const named = (list, word) => (names
    ? `${count(list.length, word)} (${list.slice(0, 3).join(', ')}${list.length > 3 ? ', …' : ''})`
    : count(list.length, word));
  const parts = [];
  if (others.loader === 'modManager') parts.push("ME3Tweaks Mod Manager's loader");
  else if (others.loader === 'other') parts.push('another ASI loader');
  if (others.asi.length) parts.push(named(others.asi, 'ASI plugin'));
  if (others.dlc.length) parts.push(named(others.dlc, 'DLC mod'));
  return listText(parts);
}

function othersFor(entry, action) {
  if (action === 'uninstall') return null;
  return action === 'install' ? entry.others : entry.newOthers;
}

function confirmOthers(entry, action) {
  const others = othersFor(entry, action);
  const advice = [];
  if (others.loader === 'modManager' || others.dlc.length) {
    advice.push("remove the mods in ME3Tweaks Mod Manager, or restore your game from its backup");
  }
  if (others.asi.length && others.loader !== 'modManager') advice.push("take the other .asi files out of the game's ASI folder");
  const storeFix = STORE_FIX[entry.install.store] ?? 'verify or repair the game in its store';
  if (others.loader === 'other') advice.push(storeFix);
  return confirmDialog('tpl-dialog-others', (fields) => {
    fields.what.textContent = othersText(others) || "an ASI loader without the game's own file it needs";
    fields.name.textContent = entry.name;
    fields.advice.textContent = advice.join('; ');
    if (others.blocked) {
      fields.blocked.hidden = false;
      fields.blockedName.textContent = entry.name;
      fields.blockedAdvice.textContent = others.loader === 'modManager'
        ? 'set it up again in ME3Tweaks Mod Manager, or restore your game from its backup' : storeFix;
      for (const field of [fields.maybe, fields.same, fields.trouble, fields.confirm]) field.remove();
      fields.cancel.textContent = 'OK';
    } else {
      fields.confirm.textContent = `${ACTION_LABELS[action]} anyway`;
    }
  });
}

function cardView(entry) {
  const state = entry.state;
  const latest = entry.latest;
  if (state && state.kind === 'gameNotFound') {
    return { tag: ['neutral', 'Game not found'],
      description: `We couldn't find ${entry.gameTitle} on this PC. If it's installed somewhere else, show us the folder.`,
      line: [`Looked in ${listText(state.lookedIn)}`],
      action: ['ghost', 'folder', 'Find my game', '#games'] };
  }
  const check = entry.check ? entry.check.kind : 'notChecked';
  const recorded = state && state.kind === 'recorded';
  if (!recorded && !latest) {
    if (check === 'notChecked') {
      return { tag: ['neutral', 'Not checked yet'], line: ['Updates aren\'t checked at start (Settings).'] };
    }
    if (check === 'failed') {
      return { tag: ['neutral', "Couldn't check"],
        line: [entry.check.offline ? "You're offline, so we couldn't check for updates." : "We couldn't check for updates."] };
    }
    if (check === 'noSource') {
      return { tag: ['neutral', 'Not checked yet'], line: ['Nowhere to check for updates (Settings › Private builds).'] };
    }
    if (entry.testsHidden) {
      return { tag: ['neutral', 'No release yet'], line: ['Only test builds so far: turn on Test builds in Settings to see them.'] };
    }
    return { tag: ['neutral', 'No release yet'], line: ["There's nothing to install yet."] };
  }
  const latestText = (v) => span('mono', `v${v}`);
  switch (state.kind) {
    case 'notSupported': {
      const patched = entry.gameVersion ? `The game was patched to ${entry.gameVersion}.` : "Your game's version isn't supported yet.";
      return { tag: ['danger', 'Game version not supported yet'],
        description: `${patched} We're updating the mod to match; the update shows up here when it's ready.`,
        line: [], action: ['link', null, 'Why is that?', '#games'] };
    }
    case 'notInstalled':
      return { tag: ['neutral', 'Not installed'],
        line: ['Latest ', latestText(latest.version), span('dot-sep', '·'), span('mono is-muted', formatSize(latest.size))],
        action: ['primary', 'download', 'Install', 'install'] };
  }
  const version = state.version ? span('mono', `v${state.version}`) : 'version unknown';
  if (recorded && state.gameChanged) {
    const known = { notChecked: " We'll know once we've checked for updates.", failed: " We'll know once we've checked for updates.",
      done: " There's no release for this version yet.", noSource: ' Set up where to check for updates in Settings › Private builds.' }[check] ?? '';
    return { tag: ['danger', 'Game updated since'],
      description: `${entry.gameTitle} changed since we installed ${entry.name}, so the mod may not work with it.${known}`,
      line: ['Installed ', version] };
  }
  const broken = damage(state);
  if (broken) {
    const canRepair = !recorded || ['notChecked', 'failed'].includes(check);
    const noRepair = "There's no release to repair it with right now; you can uninstall it in Details.";
    let description = `Some of the mod's files are missing or changed. ${canRepair ? 'Repair puts them back in a few seconds.' : noRepair}`;
    if (state.loader === 'unknown') {
      const then = canRepair ? ', then come back to Repair' : '';
      const description = entry.others && entry.others.loader === 'modManager'
        ? `ME3Tweaks Mod Manager set up the loader here, and a file check undid it, so Repair can't put it right. Set it up again in Mod Manager, or restore your game from its backup${then}.`
        : `The loader in your game isn't set up in a way we can repair. First ${STORE_FIX[entry.install.store] ?? 'verify or repair the game in its store'}${then}.`;
      return { tag: ['warn', 'Needs repair'], description, line: ['Installed ', version, span('dot-sep', '·'), broken] };
    }
    if (!state.version) {
      description = "These files don't match any of our releases, maybe a build of your own. Repair puts the latest release in.";
    } else if (state.loader === 'missing') {
      description = `The mod's loader is missing; an antivirus may have taken it. ${canRepair ? "Repair puts it back in a few seconds; if it keeps going missing, add the game's folder to your antivirus's exceptions." : noRepair}`;
    } else if (state.loader === 'undone') {
      const fileCheck = STORE_CHECK[entry.install.store] ?? 'A file check';
      const fix = canRepair ? "That's normal after a file check; Repair puts it back in a few seconds." : noRepair;
      description = `${fileCheck} put some original game files back, so part of the mod is gone. ${fix}`;
    }
    const repair = canRepair ? ['primary', 'repair', 'Repair', 'repair'] : null;
    return { tag: ['warn', 'Needs repair'], description,
      line: ['Installed ', version, span('dot-sep', '·'), broken], action: repair };
  }
  if (state.update) {
    return { tag: ['info', 'Update available'],
      line: [span('mono', `v${state.version} → v${state.update}`), span('dot-sep', '·'), `Your friends need v${state.update} too.`],
      action: ['primary', 'download', 'Update', 'update'] };
  }
  const verified = span('verified', '');
  verified.append(icon('verified'), 'Installed · ', span('mono', `v${state.version}`), ' · Verified');
  if (recorded) {
    const why = { notChecked: 'Not checked for updates yet', failed: "Couldn't check for updates",
      noSource: 'Nowhere to check for updates (Settings › Private builds)' }[check] ?? 'No release found';
    return { tag: ['ok', 'Installed'], line: [verified, span('dot-sep', '·'), why] };
  }
  if (check !== 'done') return { tag: ['ok', 'Installed'], line: [verified] };
  return { tag: ['ok', 'Up to date'], line: [verified] };
}

function runningView(view) {
  const changes = view.action && ['install', 'update', 'repair'].includes(view.action[3]);
  if (!changes) return view;
  const close = 'Close the game to install or update.';
  const line = view.action[3] === 'update' ? [view.line[0], span('dot-sep', '·'), close] : [close];
  return { ...view, tag: ['neutral', 'Game is running'], line, action: view.action.slice(0, 3) };
}

function renderCard(entry) {
  const { root, fields } = clone('tpl-modcard');
  const view = entry.running ? runningView(cardView(entry)) : cardView(entry);
  if (entry.running) root.dataset.running = '';
  fields.game.textContent = entry.game;
  fields.name.textContent = entry.name;
  fields.name.href = `#mod/${entry.id}`;
  fields.details.href = `#mod/${entry.id}`;
  fields.description.textContent = view.description ?? entry.description;
  setTag(fields.tag, fields.tagText, ...view.tag);
  if (entry.latest && entry.latest.channel === 'test') fields.tag.after(testTag());
  fields.state.append(...view.line);
  if (entry.others && entry.state && entry.state.kind !== 'gameNotFound') {
    if (view.line.length) fields.state.append(span('dot-sep', '·'));
    fields.state.append(span('', 'Other mods found'));
  }
  const patched = entry.games.filter((g) => g.state === 'notSupported').map((g) => g.title);
  if (patched.length && entry.games.some((g) => g.state === 'supported')) {
    if (fields.state.hasChildNodes()) fields.state.append(span('dot-sep', '·'));
    fields.state.append(span('is-warn', `${listText(patched)}: version not supported yet`));
  }
  setAction(fields.action, fields.actionIcon, fields.actionText, view.action, (action) =>
    runAction(entry, action, { tag: fields.tag, tagText: fields.tagText, replace: fields.state, hide: [fields.actions] }));
  return root;
}

function testTag() {
  const tag = span('tag tag--info', '');
  tag.append(span('tag__dot'), 'Unstable');
  return tag;
}

function setAction(button, iconUse, text, action, run) {
  if (!action) {
    button.remove();
    return;
  }
  const [style, iconName, label, what] = action;
  button.classList.add(`btn--${style}`);
  if (iconName) iconUse.setAttribute('href', `#icon-${iconName}`);
  else iconUse.closest('svg').remove();
  text.textContent = label;
  if (!what) return;
  button.disabled = false;
  button.hidden = false;
  button.addEventListener('click', () => (what.startsWith('#') ? (location.hash = what) : run(what)));
}

const ACTION_TAGS = { install: 'Installing', update: 'Updating', repair: 'Repairing', uninstall: 'Uninstalling' };
const ACTION_LABELS = { install: 'Install', update: 'Update', repair: 'Repair' };
const ACTION_FAILED = {
  install: "The install didn't go through.",
  update: "The update didn't go through.",
  repair: "The repair didn't go through.",
  uninstall: "The uninstall didn't go through.",
};
const STEPS = { download: 'Downloading', check: 'Checking the files', loader: 'Setting up the loader', files: 'Installing the mod' };

let running = false;

async function haveAccess(entry, action) {
  const asked = [];
  for (;;) {
    let need;
    try {
      need = await call('check_access', { modId: entry.id, action, install: seenInstall(entry) });
    } catch (error) {
      showError(ACTION_FAILED[action], error);
      return false;
    }
    if (!need) return true;
    if (!need.canGrant || asked.includes(need.path)) {
      showError(ACTION_FAILED[action], `The launcher can't write to ${need.path}. Make that folder writable for your user.`);
      return false;
    }
    asked.push(need.path);
    const confirmed = await confirmDialog('tpl-dialog-permission', (fields) => {
      fields.path.textContent = need.path;
    });
    if (!confirmed) return false;
    try {
      await call('grant_access', { modId: entry.id, action, install: seenInstall(entry) });
    } catch (error) {
      if (String(error) !== 'cancelled') showError("Windows didn't give the permission.", error);
      return false;
    }
  }
}

function aim(entry, action) {
  const view = cardView(entry);
  if (!view.action || view.action[3] !== action) return null;
  const version = action === 'repair' ? entry.state && entry.state.version : entry.latest && entry.latest.version;
  return `${action} ${version} ${seenInstall(entry)}`;
}

function seenInstall(entry) {
  return entry.install ? entry.install.path : null;
}

async function checkFirst(entry, action, ui) {
  const before = aim(entry, action);
  for (const button of document.querySelectorAll('#page .btn, #page .link-row, #notices .btn')) button.disabled = true;
  setTag(ui.tag, ui.tagText, 'progress', 'Checking for updates');
  for (;;) {
    try {
      await loadLibrary(true);
    } catch (error) {
      await route();
      showError("Couldn't check for updates.", error);
      return null;
    }
    const fresh = libraryEntries.find((e) => e.id === entry.id);
    const check = fresh && fresh.check;
    if (check && check.kind === 'done') {
      if (aim(fresh, action) === before) {
        clearNotices('check');
        document.querySelector('#page [data-field="checked"]')?.setAttribute('hidden', '');
        return fresh;
      }
      await route();
      showBanner('info', 'We checked for updates first.', "There's something new: have a look, then try again.");
      return null;
    }
    if (check && check.kind === 'failed' && check.offline && (await confirmDialog('tpl-dialog-offline', () => {}))) {
      continue;
    }
    await route();
    return null;
  }
}

async function runAction(entry, action, ui) {
  if (running) return;
  running = true;
  clearNotices('page');
  clearNotices('logs');
  let backup = null;
  const checkedFirst = action !== 'uninstall' && (!entry.check || entry.check.kind !== 'done');
  if (checkedFirst) {
    const fresh = await checkFirst(entry, action, ui);
    if (!fresh) {
      running = false;
      return;
    }
    if (fresh.running) {
      running = false;
      await route();
      return;
    }
    entry = fresh;
  }
  if (othersFor(entry, action) && !(await confirmOthers(entry, action))) {
    running = false;
    if (checkedFirst) await route();
    return;
  }
  let backUp = false;
  if (action === 'install' && entry.saves) {
    const answer = await confirmDialog('tpl-dialog-backup', (fields) => {
      fields.name.textContent = entry.name;
    });
    if (!answer) {
      running = false;
      if (checkedFirst) await route();
      return;
    }
    backUp = answer === true;
  }
  if (!(await haveAccess(entry, action))) {
    running = false;
    await route();
    return;
  }
  for (const button of document.querySelectorAll('#page .btn, #page .link-row, #notices .btn')) button.disabled = true;
  for (const hidden of ui.hide) hidden.hidden = true;
  if (backUp) {
    setTag(ui.tag, ui.tagText, 'progress', 'Backing up your saves');
    try {
      backup = await call('backup_saves', { modId: entry.id, install: seenInstall(entry) });
    } catch (error) {
      running = false;
      await route();
      showError("The backup didn't go through, so nothing was installed.", error);
      return;
    }
  }
  setTag(ui.tag, ui.tagText, 'progress', ACTION_TAGS[action]);
  const progress = clone('tpl-progress');
  progress.fields.bar.setAttribute('aria-label', `${ACTION_TAGS[action]} ${entry.name}`);
  ui.replace.replaceWith(progress.root);
  const showStep = (step) => {
    const names = Object.keys(STEPS);
    const done = step === 'done' ? names.length : names.indexOf(step);
    const percent = Math.round((done / names.length) * 100);
    progress.fields.label.textContent = step === 'done' ? 'Done' : `Step ${done + 1} of ${names.length} · ${STEPS[step]}`;
    progress.fields.percent.textContent = `${percent} %`;
    progress.fields.bar.setAttribute('aria-valuenow', String(percent));
    progress.fields.fill.style.width = `${percent}%`;
  };
  showStep(action === 'uninstall' ? 'files' : 'download');
  const unlisten = await window.__TAURI__.event.listen('mod-progress', (event) => {
    if (event.payload.modId === entry.id) showStep(event.payload.step);
  });
  let failed = null;
  try {
    await call('mod_action', { modId: entry.id, action, install: seenInstall(entry) });
  } catch (error) {
    failed = error;
  } finally {
    unlisten();
    running = false;
  }
  clearNotices('closing');
  if (!['', '#library'].includes(location.hash)) await loadLibrary(false).catch(console.error);
  await route();
  if (failed) showFailure(entry, action, failed);
  else if (action === 'uninstall') showBanner('ok', `${entry.name} is uninstalled.`, 'Your game is back the way it was.');
  else showDone(entry, action, backup);
}

function showDone(entry, action, backup) {
  const fresh = libraryEntries.find((e) => e.id === entry.id) ?? entry;
  const latest = (action === 'repair' ? fresh : entry).latest;
  const version = action === 'repair' && fresh.state && fresh.state.version ? fresh.state.version : latest && latest.version;
  const title = { install: `Installed v${version}.`, update: `Updated to v${version}.`, repair: 'Repaired.' }[action];
  const text = [`You're all set. ${fresh.next}`];
  if (version) text.push(`Playing with friends? Make sure they're on v${version} too.`);
  if (backup) text.push(`Your saves are backed up in ${backup}.`);
  showBanner('ok', title, text.join(' '));
}

function showFailure(entry, action, error) {
  const reason = String(error);
  let text = sentence(reason);
  if (reason.includes("doesn't match its checksum")) {
    text = "The download didn't match our checksums, so nothing was installed. Your game and your saves are exactly as they were. This usually means the download was cut off. Try again; if it keeps happening, send us the logs and we'll take a look.";
  } else if (/can't reach GitHub|stopped answering|file server|broke off/.test(reason)) {
    text = "We couldn't finish the download. Check your connection and try again.";
  }
  showBanner('danger', ACTION_FAILED[action], text, {
    action: {
      label: 'Collect logs',
      run: async (button) => {
        button.disabled = true;
        if (!(await collectLogs(entry.id, 'logs'))) button.disabled = false;
      },
    },
  });
}
