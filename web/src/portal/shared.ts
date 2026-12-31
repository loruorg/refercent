import type { Partner, Program } from '../app/model';
import { el, link, money } from '../app/ui';
import { api, ApiError } from '../lib/api';

export type Listing = Omit<Program, 'id' | 'public' | 'active'>;
export type Membership = Pick<Partner, 'id' | 'status'>;
export type Account = { name: string; email: string };
type Terms = Omit<Listing, 'slug' | 'description' | 'auto_approve'>;
export type PartnerTerms = Terms &
  Membership &
  Required<Pick<Partner, 'code' | 'coupon' | 'payout_method' | 'payout_address'>> & {
    active: boolean;
  };

export function amount(value: number, currency: string) {
  return money(value, currency) + ' ' + currency;
}

export function days(n: number) {
  return n.toLocaleString('en-US') + (n === 1 ? ' day' : ' days');
}

function percent(bps: number) {
  return (bps / 100).toLocaleString('en-US', { maximumFractionDigits: 2 }) + '%';
}

export function rate(program: Terms) {
  if (program.flat_amount > 0) return amount(program.flat_amount, program.currency);
  return percent(program.commission_bps);
}

export function rateRange(program: Terms) {
  const top = program.tiers?.at(-1);
  return rate(program) + (top ? ' to ' + percent(top.commission_bps) : '');
}

export function duration(program: Terms) {
  const n = program.recurrence_months;
  if (n === 0) return 'First payment only';
  if (n === null) return 'All payments';
  return n === 1 ? 'First month' : 'First ' + n + ' months';
}

export function fact(label: string, value: string) {
  return el('div', '', el('dt', '', label), el('dd', '', value));
}

export function terms(program: Terms) {
  const { currency, min_order, min_payout } = program;
  const section = el(
    'section',
    'rc-section',
    el('h2', '', 'Program terms'),
    el(
      'dl',
      'rc-facts',
      fact('Commission', rate(program)),
      ...(program.tiers ?? []).map(({ sales, commission_bps }) =>
        fact(
          `After ${sales} qualifying ${sales === 1 ? 'sale' : 'sales'}`,
          percent(commission_bps),
        ),
      ),
      fact('Eligible payments', duration(program)),
      fact('Referral window', days(program.cookie_days)),
      fact('Credit goes to', program.attribution === 'first' ? 'First click' : 'Last click'),
      fact('Hold period', days(program.hold_days)),
      fact('Minimum order', amount(min_order, currency)),
      fact('Minimum payout', amount(min_payout, currency)),
    ),
  );
  if (program.terms) section.append(el('p', 'rc-pre', program.terms));
  return section;
}

export function externalLink(label: string, url: string) {
  if (!/^https?:\/\//i.test(url)) return el('span', '', label);
  const anchor = link(label, url);
  anchor.target = '_blank';
  anchor.rel = 'noopener noreferrer nofollow ugc';
  return anchor;
}

export async function account() {
  try {
    return await api<Account>('/api/me');
  } catch (failure) {
    if (failure instanceof ApiError && failure.status === 401) return null;
    throw failure;
  }
}

export function signIn(invited = false) {
  const next = encodeURIComponent(location.pathname.replace(/\/$/, '') + location.search);
  return el(
    'section',
    'rc-soft rc-stack',
    el('h2', '', invited ? 'Accept your invitation' : 'Sign in to continue'),
    invited && el('p', '', 'Use the same email address that received the invitation.'),
    el(
      'div',
      'rc-row',
      link('Sign in', '/app?next=' + next, 'button'),
      link('Create account', '/app?mode=signup&next=' + next, 'button secondary'),
    ),
  );
}

export function feedback() {
  const note = el('p', 'rc-note');
  note.setAttribute('role', 'status');
  return note;
}

export function action(text: string, handler: () => void, classes = 'button secondary') {
  const button = el('button', classes, text);
  button.type = 'button';
  button.addEventListener('click', handler);
  return button;
}
