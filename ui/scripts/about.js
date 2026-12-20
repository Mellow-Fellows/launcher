// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
async function pageAbout(anchor) {
  const about = await call('about');
  const { root, fields } = clone('tpl-page-about');
  fields.version.textContent = `v${about.version}`;
  const built = about.build === 'dev' ? 'development build' : `build ${about.build.slice(0, 7)}`;
  fields.build.textContent = about.track === 'internal' ? `internal build · ${built}` : built;
  renderSocials(fields.socials, { labelled: true });
  if (anchor === 'support') requestAnimationFrame(() => root.querySelector('#support').scrollIntoView({ block: 'center' }));
  return root;
}

async function pageNotices() {
  const notices = await call('third_party_notices');
  const { root, fields } = clone('tpl-page-notices');
  fields.text.textContent = notices;
  return root;
}

async function pageWelcome() {
  const { root, fields } = clone('tpl-page-welcome');
  renderSocials(fields.socials);
  return root;
}
