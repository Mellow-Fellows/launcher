// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
function call(command, args) {
  return window.__TAURI__.core.invoke(command, args);
}

const LINKS = {
  website: 'https://mellow-fellows.eu/',
  patreon: 'https://www.patreon.com/cw/MellowFellows',
  youtube: 'https://www.youtube.com/@MellowFellowsOfficial',
  reddit: 'https://www.reddit.com/user/TheMellowFellows/',
  github: 'https://github.com/mellow-fellows',
  source: 'https://github.com/Mellow-Fellows/launcher',
  license: 'https://github.com/Mellow-Fellows/launcher/blob/main/LICENSE.md',
};
const SOCIALS = [['youtube', 'YouTube'], ['reddit', 'Reddit'], ['github', 'GitHub']];

function clone(templateId) {
  const root = document.getElementById(templateId).content.firstElementChild.cloneNode(true);
  const fields = {};
  for (const el of root.querySelectorAll('[data-field]')) fields[el.dataset.field] = el;
  for (const a of root.querySelectorAll('a[data-link]')) a.href = LINKS[a.dataset.link];
  return { root, fields };
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function span(className, text) {
  return el('span', className, text);
}

function icon(name, { size = 'sm', brand = false } = {}) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('class', `ico${size ? ` ico--${size}` : ''}${brand ? ' ico--brand' : ''}`);
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const use = document.createElementNS(ns, 'use');
  use.setAttribute('href', `#${brand ? 'brand' : 'icon'}-${name}`);
  svg.append(use);
  return svg;
}

function formatSize(bytes) {
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(1)} MB`;
  if (bytes >= 1e3) return `${Math.round(bytes / 1e3)} KB`;
  return `${bytes} B`;
}

function formatDate(date) {
  const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  const [y, m, d] = (date || '').split('-').map(Number);
  return y && m && d ? `${d} ${months[m - 1]} ${y}` : date;
}

function formatWhen(seconds) {
  const then = new Date(seconds * 1000);
  const day = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(new Date()) - day(then)) / 86_400_000);
  if (days <= 0) return 'earlier today';
  if (days === 1) return 'yesterday';
  const iso = `${then.getFullYear()}-${String(then.getMonth() + 1).padStart(2, '0')}-${String(then.getDate()).padStart(2, '0')}`;
  return `on ${formatDate(iso)}`;
}

function count(n, word) {
  return `${n} ${word}${n === 1 ? '' : 's'}`;
}

const STORES = { steam: ['ST', 'Steam'], eaApp: ['EA', 'EA app'], folder: ['', 'Folder'] };

const PREFIXES = {
  crossOver: (name) => `CrossOver bottle “${name}”`,
  whisky: (name) => `Whisky bottle “${name}”`,
  bottles: (name) => `Bottles bottle “${name}”`,
  heroic: (name) => `Heroic prefix “${name}”`,
  lutris: (name) => `Lutris prefix “${name}”`,
  proton: (name) => `Proton prefix “${name}”`,
  wine: (name) => `Wine prefix ${name}`,
};

function listText(items) {
  return items.length < 2 ? items.join('') : `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`;
}

function setTag(tag, tagText, kind, text) {
  tag.className = `tag tag--${kind}`;
  tagText.textContent = text;
}

function showBanner(kind, title, text, { action, onDismiss, iconName, key = 'page' } = {}) {
  const banner = clone('tpl-banner');
  banner.root.dataset.key = key;
  if (action) {
    banner.fields.action.hidden = false;
    banner.fields.action.textContent = action.label;
    banner.fields.action.addEventListener('click', () => action.run(banner.fields.action));
  }
  banner.fields.icon.classList.add(`banner__icon--${kind}`);
  const kindIcon = kind === 'danger' ? 'alert' : kind === 'ok' ? 'check' : 'info';
  banner.fields.iconUse.setAttribute('href', `#icon-${iconName ?? kindIcon}`);
  banner.fields.title.textContent = title;
  banner.fields.text.textContent = text ? text.charAt(0).toUpperCase() + text.slice(1) : '';
  banner.fields.dismiss.addEventListener('click', () => {
    banner.root.remove();
    if (onDismiss) onDismiss();
  });
  const notices = document.getElementById('notices');
  const same = notices.querySelector(`[data-key="${key}"]`);
  if (same) same.replaceWith(banner.root);
  else notices.append(banner.root);
}

async function spinWhile(button, work, least = 700) {
  button.disabled = true;
  button.classList.add('is-busy');
  try {
    const [result] = await Promise.all([work(), new Promise((resolve) => setTimeout(resolve, least))]);
    return result;
  } finally {
    button.classList.remove('is-busy');
    button.disabled = false;
  }
}

function showError(title, error) {
  showBanner('danger', title, String(error));
}

function clearNotices(key) {
  const notices = document.getElementById('notices');
  if (key) notices.querySelector(`[data-key="${key}"]`)?.remove();
  else notices.replaceChildren();
}

function sentence(text) {
  const s = String(text).trim();
  if (!s) return s;
  return s.charAt(0).toUpperCase() + s.slice(1) + (/[.?!]$/.test(s) ? '' : '.');
}

function confirmDialog(templateId, fill) {
  const scrim = document.getElementById('scrim');
  const { root, fields } = clone(templateId);
  fill(fields);
  scrim.replaceChildren(root);
  scrim.hidden = false;
  const before = document.activeElement;
  fields.cancel.focus();
  return new Promise((resolve) => {
    const close = (answer) => {
      scrim.hidden = true;
      scrim.replaceChildren();
      document.removeEventListener('keydown', onKey);
      if (before && before.focus) before.focus();
      resolve(answer);
    };
    const onKey = (event) => {
      if (event.key === 'Escape') close(false);
    };
    document.addEventListener('keydown', onKey);
    fields.cancel.addEventListener('click', () => close(false));
    fields.confirm.addEventListener('click', () => close(true));
    if (fields.skip) fields.skip.addEventListener('click', () => close('skip'));
  });
}

function renderSocials(container, { website = true, labelled = false } = {}) {
  const links = [];
  if (website) {
    const a = el('a', `social${labelled ? ' social--labelled' : ''}`);
    a.href = LINKS.website;
    a.setAttribute('aria-label', 'Website, mellow-fellows.eu');
    a.append(icon('globe', { size: '' }));
    if (labelled) a.append('mellow-fellows.eu');
    links.push(a);
  }
  for (const [name, label] of SOCIALS) {
    const a = el('a', 'social');
    a.href = LINKS[name];
    a.setAttribute('aria-label', `${label}, the Mellow Fellows`);
    a.append(icon(name, { size: '', brand: true }));
    links.push(a);
  }
  if (website && !labelled) links.push(links.shift());
  container.replaceChildren(...links);
}

function renderMarkdown(text) {
  const out = document.createDocumentFragment();
  let list = null;
  let paragraph = null;
  const end = () => {
    list = null;
    paragraph = null;
  };
  for (const raw of (text || '').split('\n')) {
    const line = raw.trimEnd();
    const heading = line.match(/^#{1,6}\s+(.*)$/);
    const item = line.match(/^\s*[-*]\s+(.*)$/);
    if (!line.trim()) {
      end();
    } else if (heading) {
      end();
      out.append(inline(el('h4'), heading[1]));
    } else if (item) {
      paragraph = null;
      if (!list) out.append((list = el('ul')));
      list.append(inline(el('li'), item[1]));
    } else if (paragraph) {
      paragraph.append(' ');
      inline(paragraph, line.trim());
    } else {
      list = null;
      out.append((paragraph = inline(el('p'), line.trim())));
    }
  }
  return out;
}

function inline(parent, text) {
  for (const part of text.split(/(`[^`]+`|\*\*[^*]+\*\*)/)) {
    if (part.startsWith('`') && part.endsWith('`') && part.length > 2) parent.append(el('code', '', part.slice(1, -1)));
    else if (part.startsWith('**') && part.endsWith('**') && part.length > 4) parent.append(el('strong', '', part.slice(2, -2)));
    else if (part) parent.append(part);
  }
  return parent;
}

async function collectLogs(modId, key = 'page') {
  let collected;
  try {
    collected = await call('collect_logs', { modId });
  } catch (error) {
    showBanner('danger', "Couldn't collect the logs.", String(error), { key });
    return false;
  }
  const where = `It's in your Downloads folder: ${collected.path}`;
  showBanner('ok', 'The logs are ready.', where, { key });
  if (!collected.clearable) return true;
  if (collected.running) {
    showBanner('ok', 'The logs are ready.', `${where}. To clear the game's logs afterwards, close the game and collect them again.`, { key });
    return true;
  }
  const clear = await confirmDialog('tpl-dialog-clear-logs', (dialog) => {
    dialog.body.textContent = collected.clearable === 1
      ? 'The zip has a copy of the game log. Clear it now, so your next bug report has only what happens from here on?'
      : `The zip has a copy of the ${collected.clearable} game logs. Clear them now, so your next bug report has only what happens from here on?`;
  });
  if (!clear) return true;
  try {
    const { cleared, kept, changed } = await call('clear_logs', { modId });
    const notes = [];
    const logs = (n) => `${n} ${n === 1 ? 'log' : 'logs'}`;
    if (kept) notes.push(`${logs(kept)} couldn't be deleted (in use or protected).`);
    if (changed) notes.push(`${logs(changed)} had new lines since the zip and stayed.`);
    showBanner('ok', cleared ? 'Logs collected and cleared.' : 'The logs are ready.',
      [where + '.', ...notes].join(' '), { key });
  } catch (error) {
    showBanner('danger', "Couldn't clear the logs. The zip has them all the same.", String(error), { key });
  }
  return true;
}
