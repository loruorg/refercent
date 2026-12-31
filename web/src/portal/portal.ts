import { el, link, message, required } from '../app/ui';
import { api } from '../lib/api';
import { segments } from '../lib/segments';
import { play } from '../lib/sound';
import { account, action, externalLink, feedback, signIn, terms } from './shared';
import type { Membership } from './shared';
import { linkBuilder, resources } from './links';
import { earnings, history as reportHistory, payoutSettings } from './reports';
import type { Report } from './reports';

type Program = Membership & { name: string; active: boolean };
const panel = required('#rc-content');
const notice = required('#rc-notice');
const intro = required('#rc-intro');
const invitationKey = 'refercent.invite';

function acceptInvitation(token: string, email: string) {
  const note = feedback();
  const accept = action(
    'Accept invitation',
    async () => {
      accept.disabled = true;
      note.textContent = '';
      try {
        const result = await api<Membership>('/api/portal/claim', 'POST', { token });
        sessionStorage.removeItem(invitationKey);
        location.replace('/partners?id=' + result.id);
      } catch (error) {
        note.textContent = message(error);
        accept.disabled = false;
        play('error');
      }
    },
    'button',
  );
  const cancel = action('Dismiss', () => {
    sessionStorage.removeItem(invitationKey);
    location.replace('/partners');
  });
  panel.replaceChildren(
    el(
      'section',
      'rc-stack rc-soft',
      el('h2', '', 'Partner invitation'),
      el('p', '', 'You are signed in as ' + email + '.'),
      el('div', 'rc-row', accept, cancel),
      note,
    ),
  );
}

function workspace(report: Report) {
  const { partner } = report;
  const ready = partner.active && partner.status === 'approved';
  const tabs = el('nav', 'rc-tabs segments');
  tabs.setAttribute('aria-label', 'Partner reports');
  const body = el('div', 'rc-sections');
  const options: [string, () => HTMLElement[]][] = [
    [
      'Overview',
      () => {
        const sections = [
          earnings(report),
          reportHistory('commissions', report),
          reportHistory('channels', report),
        ];
        if (ready) sections.unshift(linkBuilder(partner));
        return sections;
      },
    ],
    [
      'Payouts',
      () => {
        const sections = [reportHistory('payouts', report)];
        if (partner.status === 'approved') sections.push(payoutSettings(partner));
        return sections;
      },
    ],
    ['Program terms', () => [terms(partner), externalLink(partner.website, partner.website)]],
  ];
  if (report.creatives.length) options.push(['Resources', () => [resources(report.creatives)]]);
  for (const [name, render] of options) {
    const open = () => {
      tabs.querySelector('[aria-current]')?.removeAttribute('aria-current');
      tab.setAttribute('aria-current', 'page');
      body.replaceChildren(...render());
    };
    const tab = action(
      name,
      () => {
        play('tap');
        open();
      },
      '',
    );
    tabs.append(tab);
    if (name === 'Overview') open();
  }
  segments(tabs);
  const status = {
    approved: 'This program is paused. Referral links are inactive.',
    pending: 'The program owner is reviewing your application.',
    rejected: 'The program owner declined your application.',
    suspended: 'Your account is suspended. Contact the program owner before you share links.',
  };
  return el('div', 'rc-stack', !ready && el('p', 'rc-soft', status[partner.status]), tabs, body);
}

async function showPortal() {
  const token = new URLSearchParams(location.hash.slice(1)).get('invite');
  if (token) {
    history.replaceState(null, '', location.pathname + location.search);
    if (!/^[a-f0-9]{64}$/.test(token)) {
      throw new Error('This link is incomplete. Ask the program owner for a new invitation.');
    }
    sessionStorage.setItem(invitationKey, token);
  }
  const invitation = sessionStorage.getItem(invitationKey);
  const user = await account();
  if (!user) {
    panel.replaceChildren(signIn(!!invitation));
    return;
  }
  const signOut = action(
    'Sign out',
    async () => {
      try {
        await api('/api/logout', 'POST', {});
        location.replace('/partners');
      } catch (error) {
        notice.textContent = message(error);
      }
    },
    'rc-action',
  );
  required('#rc-account').replaceChildren(signOut);
  if (invitation) {
    acceptInvitation(invitation, user.email);
    return;
  }
  const programs = await api<Program[]>('/api/portal');
  if (!programs.length) {
    panel.replaceChildren(
      el(
        'section',
        'rc-soft rc-stack',
        el('h2', '', 'You have no programs yet'),
        el('p', '', 'Use your invitation link or apply to a public program.'),
        link('Browse programs', '/programs', 'button'),
      ),
    );
    return;
  }
  const requested = new URLSearchParams(location.search).get('id');
  const selected = programs.find((item) => item.id === requested) ?? programs[0];
  const selector = el('select', '');
  selector.setAttribute('aria-label', 'Program');
  for (const item of programs) {
    selector.add(new Option(item.name, item.id, false, item.id === selected.id));
  }
  selector.addEventListener('change', () => {
    location.assign('/partners?id=' + encodeURIComponent(selector.value));
  });
  intro.textContent = user.email;
  const header =
    programs.length === 1 ? el('h2', '', selected.name) : el('label', '', 'Program', selector);
  const report = await api<Report>('/api/portal/' + selected.id);
  panel.replaceChildren(header, workspace(report));
}

showPortal().catch((error) => {
  notice.textContent = message(error);
  panel.replaceChildren(link('Return to partner portal', '/partners', 'button secondary'));
});
