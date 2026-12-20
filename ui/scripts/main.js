// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
const app = document.getElementById('app');

let appSettings = { checkAtStart: true, welcomeDone: true };

const compact = matchMedia('(max-width: 899px)');
const deck = matchMedia('(min-width: 1200px) and (min-height: 760px)');
function applyLayout() {
  app.classList.toggle('app--compact', compact.matches);
  app.classList.toggle('app--deck', deck.matches);
}
compact.addEventListener('change', applyLayout);
deck.addEventListener('change', applyLayout);
applyLayout();

document.addEventListener('click', (event) => {
  const link = event.target.closest('a[href^="https://"]');
  if (!link) return;
  event.preventDefault();
  window.__TAURI__.opener.openUrl(link.href).catch((e) => showError("Couldn't open the link.", e));
});

{
  const win = window.__TAURI__.window.getCurrentWindow();
  const maximize = document.querySelector('[data-window="maximize"]');
  const showMaximized = async () => {
    const maximized = await win.isMaximized();
    maximize.querySelector('use').setAttribute('href', maximized ? '#icon-restore' : '#icon-maximize');
    maximize.setAttribute('aria-label', maximized ? 'Restore' : 'Maximize');
  };
  document.querySelector('[data-window="minimize"]').addEventListener('click', () => win.minimize());
  maximize.addEventListener('click', () => win.toggleMaximize());
  document.querySelector('[data-window="close"]').addEventListener('click', () => win.close());
  window.__TAURI__.event.listen('close-refused', () => {
    showBanner('info', 'Still working on it.', "Close the launcher once it's done: stopped halfway, a mod would stay half installed.",
      { key: 'closing' });
  });
  win.onResized(showMaximized);
  win.onFocusChanged(({ payload: focused }) => {
    const idle = !running && document.getElementById('scrim').hidden;
    if (focused && idle && document.querySelector('#page [data-running]')) route();
  });
  showMaximized();
}

const PAGES = {
  library: () => pageLibrary(),
  mod: (id) => pageDetails(id),
  games: () => pageGames({ setup: false }),
  setup: () => pageGames({ setup: true }),
  settings: () => pageSettings(),
  about: (anchor) => pageAbout(anchor),
  notices: () => pageNotices(),
  welcome: () => pageWelcome(),
};
const BARE = new Set(['welcome', 'setup']);
const NAV = { library: 'library', mod: 'library', games: 'library', settings: 'settings', about: 'about', notices: 'about' };

let routeTicket = 0;

async function route() {
  const ticket = ++routeTicket;
  const [name, arg] = decodeURIComponent(location.hash.slice(1)).split('/');
  const page = PAGES[name] ? name : 'library';
  const bare = BARE.has(page);
  app.classList.toggle('app--bare', bare);
  document.getElementById('side').hidden = bare;
  document.getElementById('foot').hidden = bare;
  for (const item of document.querySelectorAll('[data-nav]')) {
    if (item.dataset.nav === NAV[page]) item.setAttribute('aria-current', 'page');
    else item.removeAttribute('aria-current');
  }
  const slow = setTimeout(() => {
    if (ticket !== routeTicket) return;
    const waiting = el('div', 'page');
    const checking = (['library', 'games', 'setup'].includes(page) && !libraryLoaded && appSettings.checkAtStart)
      || (page === 'library' && libraryStale);
    waiting.append(el('p', 'body', checking ? 'Checking for updates…' : 'Loading…'));
    document.getElementById('page').replaceChildren(waiting);
  }, 300);
  let root;
  try {
    root = await PAGES[page](arg);
  } catch (error) {
    if (ticket !== routeTicket) return;
    root = el('div', 'page');
    showError("This page didn't load.", error);
  }
  clearTimeout(slow);
  if (ticket !== routeTicket) return;
  document.getElementById('page').replaceChildren(root);
}

window.addEventListener('hashchange', () => {
  clearNotices();
  document.getElementById('main').scrollTop = 0;
  route();
});

let launcherUpdate = null;

function showLauncherUpdate() {
  const onLibrary = ['', '#library'].includes(location.hash);
  if (!launcherUpdate || !onLibrary) return;
  showBanner('info', `A new version of the launcher is ready (v${launcherUpdate.version}).`,
    'Restarting takes a few seconds.', {
      key: 'launcher',
      iconName: 'refresh',
      action: {
        label: 'Restart to update',
        run: async (button) => {
          button.disabled = true;
          button.textContent = 'Updating…';
          try {
            await call('install_launcher_update');
          } catch (error) {
            showError("The launcher's update didn't go through.", error);
          }
        },
      },
      onDismiss: () => {
        launcherUpdate = null;
      },
    });
}

async function start() {
  call('about').then((about) => {
    document.getElementById('foot-version').textContent = `Launcher v${about.version}`;
  });
  try {
    appSettings = await call('get_settings');
  } catch (error) {
    showError("Couldn't read the settings.", error);
  }
  if (appSettings.checkAtStart) {
    call('check_launcher_update').then((update) => {
      launcherUpdate = update;
      showLauncherUpdate();
    });
  }
  if (!appSettings.welcomeDone && !['#welcome', '#setup'].includes(location.hash)) {
    location.hash = '#welcome';
    return;
  }
  route();
}

start();
