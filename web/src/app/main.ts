import { createRecoveryCode, recover } from './recovery';
import { captureTeamInvitation, offerTeamInvitation } from './team';
import { api, ApiError } from '../lib/api';
import { play } from '../lib/sound';
import type { Billing, Identity, Program, View } from './model';
import {
  button,
  dropdown,
  edit,
  el,
  entry,
  field,
  hint,
  icon,
  link,
  message,
  modal,
  notify,
  required,
  rowLabel,
  words,
} from './ui';
import { programs, partners, resources } from './programs';
import { overview, traffic } from './overview';
import { commissions, conversions, payouts } from './ledger';
import { integrations, team, audit, billing } from './settings';

const access = required<HTMLFormElement>('#access');
const submit = required<HTMLButtonElement>('#submit');
const authError = required('#auth-error');
const start = required('#entry');
const workspace = required('#workspace');
const main = required('#content');
const navigation = required('#navigation');
const menu = required('#menu');
const sections = required('#sections');
const marker = el('span', 'marker');
const query = new URLSearchParams(location.search);
let signup = query.get('mode') === 'signup';
const next = query.get('next') ?? '';
let current: Identity | undefined;
let selected = '';
let revision = 0;

// A returning member sees the workspace frame while the session loads, not the sign-in form.
const returning = 'refercent.returning';

function showAuth() {
  localStorage.removeItem(returning);
  current = undefined;
  workspace.hidden = true;
  start.hidden = false;
  main.replaceChildren();
  sections.replaceChildren();
  required('#switcher').replaceChildren();
  required('#account').textContent = 'Account';
  required('#account').removeAttribute('aria-label');
  document.querySelectorAll('dialog').forEach((item) => item.close());
  access.reset();
  submit.disabled = false;
  const label = signup ? 'Create account' : 'Sign in';
  submit.textContent = label;
  required('#welcome').textContent = label;
  document.title = label + ' | Refercent';
  required('#name-field').hidden = !signup;
  required('#requirements').hidden = !signup;
  required('#terms').hidden = !signup;
  const name = required<HTMLInputElement>('#access input[name="name"]');
  name.disabled = !signup;
  name.required = signup;
  const password = required<HTMLInputElement>('#access input[name="password"]');
  password.minLength = signup ? 12 : 1;
  password.autocomplete = signup ? 'new-password' : 'current-password';
  required('#recover').hidden = signup;
  const toggle = required<HTMLAnchorElement>('#auth-switch');
  const params = new URLSearchParams(query);
  if (signup) params.delete('mode');
  else params.set('mode', 'signup');
  toggle.href = '/app' + (params.size ? '?' + params : '') + location.hash;
  toggle.textContent = signup ? 'Sign in instead' : 'Create an account';
}

required('#recover').addEventListener('click', recover);

access.addEventListener('submit', async (event) => {
  event.preventDefault();
  if (submit.disabled) return;
  authError.textContent = '';
  submit.disabled = true;
  const data = new FormData(access);
  try {
    const user = await api<Identity>(signup ? '/api/signup' : '/api/login', 'POST', {
      email: entry(data, 'email'),
      password: data.get('password'),
      name: signup ? entry(data, 'name') : undefined,
    });
    access.reset();
    await enter(user);
  } catch (error) {
    authError.textContent = message(error);
    play('error');
  } finally {
    submit.disabled = false;
  }
});

async function enter(user: Identity) {
  if (/^\/(partners|programs)(?:[?#/]|$)/.test(next)) {
    const url = new URL(next, location.origin);
    if (
      url.origin === location.origin &&
      /^\/(partners|programs(?:\/[a-z0-9_-]+)?)\/?$/i.test(url.pathname)
    ) {
      location.replace(url);
      return;
    }
  }
  if (location.search) history.replaceState(null, '', location.pathname + location.hash);
  signup = false;
  start.hidden = true;
  workspace.hidden = false;
  localStorage.setItem(returning, 'yes');
  current = user;
  selected = '';
  required('#account').textContent = user.name;
  required('#account').setAttribute('aria-label', 'Account for ' + user.name);
  await render();
  offerTeamInvitation(user.email);
}

const paths = {
  overview: 'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  programs: 'M4 21V4m0 1C9 1 15 9 20 5v10c-6 4-11-4-16 0',
  partners:
    'M16 21v-1a6 6 0 0 0-6-6H8a6 6 0 0 0-6 6v1M13 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0m4-4a4 4 0 0 1 0 8m0 3c3 .5 5 3 5 6v1',
  resources: 'M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  traffic: 'M4 4l16 6-8 2-2 8zM13 13l7 7',
  conversions: 'M3 18l6-6 4 4 8-10m-7 0h7v7',
  commissions: 'M17 6c-1-1-3-2-5-2-3 0-5 1-5 4 0 5 10 2 10 8 0 3-2 4-5 4-2 0-4-1-5-2M12 2v20',
  payouts: 'M21 8H6a2 2 0 0 1 0-4h12v4M4 6v12a2 2 0 0 0 2 2h15V8m0 4h-4v4h4',
  integrations: 'M9 15l6-6m-3-3 2-2a4 4 0 0 1 6 6l-2 2m-6 6-2 2a4 4 0 0 1-6-6l2-2',
  team: 'M4 20a7 7 0 0 1 14 0M15 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0m4 2h4m-2-2v4',
  audit: 'M4 10a8 8 0 1 1 0 5M4 4v6h6m2-3v5l3 2',
  billing: 'M3 5h18v14H3zM3 10h18M7 15h4',
};

const pages = [
  ['overview', 'Overview', overview],
  ['programs', 'Programs', programs],
  ['partners', 'Partners', partners],
  ['resources', 'Resources', resources],
  ['traffic', 'Traffic', traffic],
  ['conversions', 'Sales', conversions],
  ['commissions', 'Commissions', commissions],
  ['payouts', 'Payouts', payouts],
  ['integrations', 'Integrations', integrations],
  ['team', 'Team', team],
  ['audit', 'Activity', audit],
  ['billing', 'Billing', billing],
] as const;

function showMenu(open: boolean) {
  menu.setAttribute('aria-expanded', String(open));
  navigation.classList.toggle('open', open);
}
menu.addEventListener('click', () => showMenu(!navigation.classList.contains('open')));
navigation.addEventListener('click', (event) => {
  if (!(event.target instanceof Element) || !event.target.closest('a')) return;
  if (event.target.closest('.nav-item:not([aria-current])')) play('tap');
  showMenu(false);
});
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && navigation.classList.contains('open')) {
    showMenu(false);
    menu.focus();
  }
});

required('#account').addEventListener('click', () => {
  const user = current;
  if (!user) return;
  const workspaces = dropdown(
    'workspace',
    user.workspaces.map((w) => [w.id, w.name]),
    user.workspace_id,
  );
  const change = button('Switch workspace', async () => {
    await api('/api/switch', 'POST', { workspace_id: workspaces.value });
    location.reload();
  });
  modal(
    'Account',
    rowLabel(user.name, user.email),
    rowLabel(user.workspace_name, words(user.role)),
    user.workspaces.length > 1 &&
      el('div', 'stack', el('label', 'field', 'Workspace', workspaces), change),
    link('Open partner portal', '/partners'),
    createRecoveryCode(),
    button('Change password', () => {
      edit(
        'Change password',
        [
          field('Current password', 'current', {
            type: 'password',
            autocomplete: 'current-password',
          }),
          field(
            'New password',
            'password',
            { type: 'password', minLength: 12, autocomplete: 'new-password' },
            'Use at least 12 characters. This will sign you out on other devices.',
          ),
        ],
        'Change password',
        async (data) => {
          await api('/api/password', 'POST', {
            current: data.get('current'),
            password: data.get('password'),
          });
          document.querySelectorAll('dialog').forEach((dialog) => dialog.close());
          notify('Password changed.');
        },
      );
    }),
    button('Sign out', async () => {
      await api('/api/logout', 'POST', {});
      location.replace('/app');
    }),
  );
});

function failure(error: unknown) {
  if (error instanceof ApiError && error.status === 401) {
    showAuth();
    return;
  }
  main.replaceChildren(
    el(
      'div',
      'stack',
      el('h1', '', 'Could not load the workspace'),
      hint(message(error)),
      button('Try again', render),
    ),
  );
}

function navigate(allowed: readonly (readonly [keyof typeof paths, string, ...unknown[]])[]) {
  const shown = Array.from(sections.querySelectorAll('a'), (item) => item.dataset.page);
  if (shown.join() === allowed.map(([name]) => name).join()) return;
  sections.replaceChildren(
    marker,
    ...allowed.map(([name, label]) => {
      const anchor = link(label, '#' + name, 'nav-item');
      anchor.prepend(icon(paths[name]));
      anchor.dataset.page = name;
      return anchor;
    }),
  );
}

// The new page is marked at once. Its data can take a moment.
function markPage(active: string) {
  for (const item of sections.querySelectorAll('a')) {
    if (item.dataset.page !== active) item.removeAttribute('aria-current');
    else {
      item.setAttribute('aria-current', 'page');
      marker.style.transform = 'translateY(' + item.offsetTop + 'px)';
    }
  }
}

async function render() {
  const user = current;
  if (!user) return;
  const request = ++revision;
  const requested = location.hash.slice(1);
  if (sections.querySelector('[data-page="' + CSS.escape(requested) + '"]')) markPage(requested);
  main.setAttribute('aria-busy', 'true');
  main.inert = true;
  try {
    const [all, plan] = await Promise.all([
      api<Program[]>('/api/programs'),
      api<Billing>('/api/billing'),
    ]);
    if (request !== revision) return;
    const manage = ['owner', 'admin'].includes(user.role);
    const view: View = {
      user,
      programs: all,
      selected: all.find((item) => item.id === selected),
      manage,
      finance: manage || user.role === 'finance',
      billing: plan,
      refresh: render,
      requestedPlan: query.get('plan'),
      checkoutReturn: query.get('checkout') === 'done',
      select: (id) => {
        selected = id;
      },
    };
    const allowed = pages.filter(
      ([name]) =>
        (name !== 'billing' || plan.hosted) &&
        (name !== 'audit' || manage) &&
        (name !== 'team' || user.role === 'owner'),
    );
    const [active, title, build] = allowed.find(([name]) => name === requested) ?? pages[0];
    document.title = title + ' | Refercent';
    const program = dropdown(
      'program',
      [['', 'All programs'], ...all.map((item) => [item.id, item.name] as const)],
      selected,
    );
    program.setAttribute('aria-label', 'Filter by program');
    program.addEventListener('change', () => {
      selected = program.value;
      showMenu(false);
      void render();
    });
    required('#switcher').replaceChildren(rowLabel(user.workspace_name), program);
    program.hidden =
      !all.length || ['programs', 'integrations', 'team', 'audit', 'billing'].includes(active);
    navigate(allowed);
    markPage(active);
    const page = await build(view);
    if (request !== revision) return;
    main.replaceChildren(page);
  } catch (error) {
    if (request === revision) failure(error);
  } finally {
    if (request === revision) {
      main.inert = false;
      main.setAttribute('aria-busy', 'false');
    }
  }
}

window.addEventListener('hashchange', () => {
  if (location.hash === '#content') {
    main.focus();
    return;
  }
  document.querySelectorAll('dialog').forEach((dialog) => dialog.close());
  if (captureTeamInvitation() && current) offerTeamInvitation(current.email);
  window.scrollTo(0, 0);
  void render().then(() => main.focus({ preventScroll: true }));
});

captureTeamInvitation();
if (localStorage.getItem(returning)) {
  start.hidden = true;
  workspace.hidden = false;
} else showAuth();
void api<Identity>('/api/me')
  .then(enter)
  .catch((error) => {
    // The form can already hold text, or the person can already be signed in.
    if (start.hidden && !current) showAuth();
    if (!(error instanceof ApiError && error.status === 401))
      authError.textContent = message(error);
  });
