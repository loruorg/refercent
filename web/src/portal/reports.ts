import { el, entry, message, stamp } from '../app/ui';
import { api } from '../lib/api';
import { play } from '../lib/sound';
import { action, amount, fact, feedback } from './shared';
import type { PartnerTerms } from './shared';
import type { Resource } from './links';

type Commission = {
  id: string;
  created_at: string;
  amount: number;
  refunded: number;
  commission: number;
  currency: string;
  hold_until: string;
  dispute: string | null;
  status: string;
  sub_id: string;
};
type Payout = { id: string; created_at: string; currency: string; amount: number };
type Line = { id: string; sale_date: string; currency: string; amount: number };
type Channel = { sub_id: string; clicks: number; sales: number; commission: number };
type Balance = { pending: number; held: number; payable: number; paid: number };
type Traffic = { clicks: number; visitors: number; leads: number; sales: number };
export type Report = {
  partner: PartnerTerms;
  balance: Balance;
  traffic: Traffic;
  commissions: Commission[];
  channels: Channel[];
  payouts: Payout[];
  creatives: Resource[];
};

export function earnings({ balance, partner, traffic }: Report) {
  const { currency, min_payout } = partner;
  const statement =
    balance.payable < 0
      ? 'Refunds reduced your paid commissions. Future earnings cover the difference.'
      : min_payout && balance.payable < min_payout
        ? 'The minimum payout is ' + amount(min_payout, currency) + '.'
        : '';
  return el(
    'section',
    'rc-section',
    el('h2', '', 'Earnings'),
    el(
      'dl',
      'rc-facts rc-money',
      fact('Ready for payout', amount(balance.payable, currency)),
      fact('In review', amount(balance.pending, currency)),
      fact('On hold', amount(balance.held, currency)),
      fact('Paid', amount(balance.paid, currency)),
    ),
    statement && el('p', 'rc-muted', statement),
    el('h2', '', 'All referrals'),
    el(
      'dl',
      'rc-facts',
      fact('Clicks', traffic.clicks.toLocaleString()),
      fact('Visitors', traffic.visitors.toLocaleString()),
      fact('Leads', traffic.leads.toLocaleString()),
      fact('Sales', traffic.sales.toLocaleString()),
    ),
  );
}

function table<T>(
  title: string,
  labels: string[],
  items: T[],
  cells: (item: T) => (string | HTMLElement)[],
) {
  if (!items.length) return el('p', 'rc-muted', 'No ' + title.toLowerCase() + ' yet.');
  const rows = items.slice(0, 20).map((item) =>
    el(
      'tr',
      '',
      ...cells(item).map((value, index) => {
        const cell = el('td', '', value);
        cell.dataset.label = labels[index];
        return cell;
      }),
    ),
  );
  const grid = el(
    'table',
    'rc-table',
    el('thead', '', el('tr', '', ...labels.map((label) => el('th', '', label)))),
    el('tbody', '', ...rows),
  );
  grid.setAttribute('aria-label', title);
  return grid;
}

function status(sale: Commission) {
  const state = sale.status.charAt(0).toUpperCase() + sale.status.slice(1);
  if (sale.dispute === 'open') return 'Under dispute';
  if (sale.status === 'approved' && Date.parse(sale.hold_until) > Date.now()) {
    return 'Held until ' + stamp(sale.hold_until);
  }
  return state;
}

async function download(partner: string, payout: Payout) {
  const lines = await api<Line[]>('/api/portal/' + partner + '/statements/' + payout.id);
  const rows = ['Payout ID,Payment date,Commission ID,Sale date,Currency,Amount in minor units'];
  for (const line of lines) {
    if (!/^[A-Z]{3}$/.test(line.currency) || !Number.isSafeInteger(line.amount)) {
      throw new Error('Check the payout currency and amount with the program owner.');
    }
    rows.push(
      [
        payout.id,
        new Date(payout.created_at).toISOString(),
        line.id,
        new Date(line.sale_date).toISOString(),
        line.currency,
        line.amount,
      ].join(','),
    );
  }
  const file = new Blob([rows.join('\r\n') + '\r\n'], { type: 'text/csv;charset=utf-8' });
  const anchor = el('a', '');
  anchor.href = URL.createObjectURL(file);
  anchor.download = 'payout-' + payout.id + '.csv';
  anchor.click();
  setTimeout(() => URL.revokeObjectURL(anchor.href), 1000);
}

type Section = 'channels' | 'commissions' | 'payouts';

function grid(key: Section, report: Report, note: HTMLElement) {
  if (key === 'channels') {
    return table(
      'Channels',
      ['Channel', 'Clicks', 'Sales', 'Commission'],
      report.channels,
      (channel) => [
        channel.sub_id || 'No channel',
        channel.clicks.toLocaleString(),
        channel.sales.toLocaleString(),
        amount(channel.commission, report.partner.currency),
      ],
    );
  }
  if (key === 'commissions') {
    return table(
      'Commissions',
      ['Sale date', 'Channel', 'Net sale', 'Status', 'Commission'],
      report.commissions,
      (sale) => [
        stamp(sale.created_at),
        sale.sub_id || 'No channel',
        amount(sale.amount - sale.refunded, sale.currency),
        status(sale),
        amount(sale.commission, sale.currency),
      ],
    );
  }
  return table('Payouts', ['Paid on', 'Amount', 'Statement'], report.payouts, (payout) => [
    stamp(payout.created_at),
    amount(payout.amount, payout.currency),
    action(
      'Save CSV',
      async () => {
        try {
          note.textContent = '';
          await download(report.partner.id, payout);
        } catch (error) {
          note.textContent = message(error);
        }
      },
      'rc-action',
    ),
  ]);
}

export function history(key: Section, initial: Report) {
  const title = key.charAt(0).toUpperCase() + key.slice(1);
  const note = feedback();
  const section = el('section', 'rc-section');
  const content = el('div', 'rc-stack');
  content.setAttribute('aria-live', 'polite');
  section.append(el('h2', '', title), content, note);
  function draw(report: Report, page: number) {
    const previous = action('Previous', () => void load(page - 1));
    const next = action('Next', () => void load(page + 1));
    previous.disabled = !page;
    next.disabled = report[key].length <= 20;
    content.replaceChildren(grid(key, report, note));
    if (page || !next.disabled) {
      content.append(el('div', 'rc-row', previous, 'Page ' + (page + 1), next));
    }
    async function load(target: number) {
      const canGoNext = !next.disabled;
      next.disabled = previous.disabled = true;
      note.textContent = '';
      try {
        const update = await api<Report>(
          '/api/portal/' + report.partner.id + '?' + key + '=' + target,
        );
        draw(update, target);
        section.scrollIntoView({ block: 'start' });
      } catch (error) {
        note.textContent = message(error);
        next.disabled = !canGoNext;
        previous.disabled = !page;
      }
    }
  }
  draw(initial, 0);
  return section;
}

export function payoutSettings(partner: PartnerTerms) {
  const method = el('select', '');
  method.name = 'payout_method';
  for (const [value, label] of [
    ['manual', 'Manual payment'],
    ['paypal', 'PayPal'],
    ['wise', 'Wise'],
  ]) {
    method.add(new Option(label, value, false, value === partner.payout_method));
  }
  const address = Object.assign(el('input', ''), {
    name: 'payout_address',
    maxLength: 254,
    value: partner.payout_address,
  });
  const label = el('span', '');
  const button = el('button', 'button', 'Save payout details');
  button.type = 'submit';
  const note = feedback();
  const form = el(
    'form',
    'rc-stack',
    el('div', 'rc-pair', el('label', '', 'Method', method), el('label', '', label, address)),
    el(
      'small',
      'rc-muted',
      'The program owner pays you directly. Keep bank details and passwords out of this form.',
    ),
    button,
    note,
  );
  function change() {
    const manual = method.value === 'manual';
    label.textContent = manual ? 'Contact or payment instructions (optional)' : 'Account email';
    address.type = manual ? 'text' : 'email';
    address.required = !manual;
    address.value = method.value === partner.payout_method ? partner.payout_address : '';
    note.textContent = '';
  }
  method.addEventListener('change', change);
  change();
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (button.disabled) return;
    const data = new FormData(form);
    button.disabled = method.disabled = address.disabled = true;
    note.textContent = '';
    const destination = {
      payout_method: entry(data, 'payout_method'),
      payout_address: entry(data, 'payout_address'),
    };
    try {
      await api('/api/portal/' + partner.id + '/payout', 'PUT', destination);
      Object.assign(partner, destination);
      note.textContent = 'Payout details saved.';
      play('done');
    } catch (failure) {
      note.textContent = message(failure);
      play('error');
    } finally {
      button.disabled = method.disabled = address.disabled = false;
    }
  });
  return el('section', 'rc-section', el('h2', '', 'Payout details'), form);
}
