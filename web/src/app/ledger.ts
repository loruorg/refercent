import { api, apiBase } from '../lib/api';
import type { View } from './model';
import { filtered, programName } from './model';
import { type Column, grid } from './grid';
import { amountField, percent } from './programs';
import {
  blank,
  button,
  choose,
  edit,
  el,
  entry,
  field,
  heading,
  hint,
  link,
  minorUnits,
  modal,
  money,
  notify,
  rowLabel,
  section,
  stamp,
  status,
} from './ui';

interface Order {
  id: string;
  partner_id: string;
  program_id: string;
  name: string;
  code: string;
  provider: string;
  order_id: string;
  amount: number;
  currency: string;
  refunded: number;
  commission: number;
  status: 'pending' | 'approved' | 'paid' | 'rejected' | 'reversed';
  created_at: string;
  hold_until: string;
  dispute: 'open' | 'won' | 'lost' | null;
  attribution: {
    source: string;
    sub_id: string | null;
    reason: string;
    click_id: string | null;
    candidates: { click_id: string; code: string; created_at: string; reason: string }[];
    rule: {
      commission_bps: number;
      qualifying_sales?: number | null;
      tier_sales?: number | null;
      flat_amount: number;
      hold_days: number;
      min_order: number;
      recurrence_months: number | null;
    };
  };
}

interface Details extends Order {
  entries: { created_at: string; action: string; delta: number; payout_id: string | null }[];
}

interface Balance {
  partner_id: string;
  program_id: string;
  name: string;
  code: string;
  currency: string;
  partner_status: string;
  payout_method: string;
  pending: number;
  approved: number;
  held: number;
  payable: number;
  minimum: number;
  paid: number;
}

interface Payment {
  id: string;
  partner_id: string;
  name: string;
  code: string;
  amount: number;
  currency: string;
  reference: string;
  created_at: string;
}

function recordSale(view: View) {
  edit(
    'Record sale',
    [
      hint(
        'Use this form for a sale outside Stripe and Turmite. Enter the amount in the smallest currency unit.',
      ),
      field('Order ID', 'order_id'),
      el(
        'div',
        'pair',
        amountField('Sale amount', 'amount'),
        field('Currency', 'currency', {
          minLength: 3,
          maxLength: 3,
          pattern: '[a-zA-Z]{3}',
          value: view.selected?.currency ?? 'USD',
        }),
      ),
      el(
        'div',
        'pair',
        choose('Match by', 'match', [
          ['code', 'Partner code'],
          ['coupon', 'Coupon'],
          ['click_id', 'Click ID'],
        ]),
        field('Code or ID', 'referral'),
      ),
      field(
        'Customer ID',
        'customer_id',
        { required: false },
        'Use the same ID for repeat purchases.',
      ),
      field(
        'Customer email',
        'email',
        { required: false, type: 'email' },
        'Used to check for self-referrals.',
      ),
    ],
    'Record sale',
    async (data) => {
      const result = await api<{ status: string }>('/api/conversions', 'POST', {
        order_id: entry(data, 'order_id'),
        amount: minorUnits(entry(data, 'amount'), 0),
        currency: entry(data, 'currency').toUpperCase(),
        customer_id: entry(data, 'customer_id') || undefined,
        email: entry(data, 'email') || undefined,
        [entry(data, 'match')]: entry(data, 'referral'),
      });
      await view.refresh();
      notify(
        result.status === 'duplicate' ? 'This sale is already in the ledger.' : 'Sale recorded.',
      );
    },
  );
}

function review(
  view: View,
  sale: Order,
  decision: 'approve' | 'reject',
  details?: HTMLDialogElement,
) {
  const action = decision === 'approve' ? 'Approve' : 'Reject';
  return button(
    action,
    () => {
      edit(
        action + ' commission',
        [
          rowLabel(sale.name, sale.order_id),
          hint(money(sale.commission, sale.currency)),
          decision === 'approve' &&
            hint('The hold period ends on ' + stamp(sale.hold_until, true) + '.'),
        ],
        action,
        async () => {
          await api('/api/commissions/' + sale.id + '/' + decision, 'POST', {});
          details?.close();
          await view.refresh();
        },
      );
    },
    decision === 'approve' ? 'primary' : 'quiet',
  );
}

function reviewActions(view: View, sale: Order, details?: HTMLDialogElement) {
  if (!view.finance || sale.status !== 'pending' || sale.dispute === 'open') return null;
  return el(
    'div',
    'actions',
    review(view, sale, 'approve', details),
    review(view, sale, 'reject', details),
  );
}

function refund(view: View, sale: Order, details: HTMLDialogElement) {
  edit(
    'Record refund',
    [
      rowLabel(sale.order_id, 'Order total ' + money(sale.amount, sale.currency)),
      hint(
        'Already refunded ' +
          money(sale.refunded, sale.currency) +
          '. Include that amount in the new total.',
      ),
      amountField('Total refunded in minor units', 'refunded', sale.amount),
      hint('This updates the commission. Send the money to the customer separately.'),
    ],
    'Record refund',
    async (data) => {
      const refunded = minorUnits(entry(data, 'refunded'), 0);
      if (refunded <= sale.refunded || refunded > sale.amount)
        throw new Error('Use a higher total up to the original sale amount.');
      await api('/api/conversions/' + sale.id + '/refund', 'POST', { refunded });
      details.close();
      await view.refresh();
    },
  );
}

async function inspect(view: View, order: Order) {
  const sale = await api<Details>('/api/conversions/' + order.id);
  const evidence = sale.attribution;
  const rate = evidence.rule;
  const details = modal(
    'Sale details',
    rowLabel(sale.order_id, sale.provider + ' · ' + stamp(sale.created_at, true)),
    el(
      'div',
      'pair',
      rowLabel(sale.name, programName(view, sale.program_id)),
      rowLabel(
        money(sale.amount, sale.currency),
        'Refunded ' + money(sale.refunded, sale.currency),
      ),
    ),
    section(
      'Attribution',
      rowLabel(evidence.source, evidence.reason),
      evidence.click_id && rowLabel('Click ID', evidence.click_id),
      evidence.sub_id && rowLabel('Channel', evidence.sub_id),
      ...evidence.candidates.map((item) =>
        el('div', 'spread', rowLabel(item.code, stamp(item.created_at, true)), status(item.reason)),
      ),
    ),
    section(
      'Commission',
      el(
        'div',
        'spread',
        rowLabel(
          money(sale.commission, sale.currency),
          'Hold ends ' + stamp(sale.hold_until, true),
        ),
        status(sale.status),
      ),
      sale.dispute && hint('Dispute status is ' + sale.dispute + '.'),
      rowLabel(
        'Rate',
        rate.flat_amount ? money(rate.flat_amount, sale.currency) : percent(rate.commission_bps),
      ),
      rate.qualifying_sales != null &&
        rowLabel('Prior qualifying sales', String(rate.qualifying_sales)),
      rate.tier_sales != null && rowLabel('Tier threshold', String(rate.tier_sales)),
      rowLabel(
        'Eligible payments',
        rate.recurrence_months === null
          ? 'All payments'
          : rate.recurrence_months === 0
            ? 'First payment'
            : 'First ' + rate.recurrence_months + ' months',
      ),
      !!rate.min_order && rowLabel('Minimum sale', money(rate.min_order, sale.currency)),
    ),
    section(
      'History',
      ...sale.entries.map((item) =>
        el(
          'div',
          'spread',
          rowLabel(
            item.action.replaceAll('_', ' '),
            stamp(item.created_at, true) + (item.payout_id ? ' · ' + item.payout_id : ''),
          ),
          money(item.delta, sale.currency),
        ),
      ),
    ),
  );
  const actions = reviewActions(view, sale, details);
  if (actions) details.append(actions);
  if (view.finance && sale.provider === 'manual' && sale.refunded < sale.amount) {
    details.append(button('Record refund', () => refund(view, sale, details)));
  }
}

function amount<T extends { currency: string }>(
  title: string,
  value: (row: T) => number,
): Column<T> {
  return {
    title,
    exportTitle: title + ' (minor units)',
    value,
    numeric: true,
    render: (row) => money(value(row), row.currency),
  };
}

async function orders(view: View, mode: 'conversions' | 'commissions') {
  const source = filtered(view, mode);
  const rows = await api<Order[]>(source);
  const sales = mode === 'conversions';
  const title = sales ? 'Sales' : 'Commissions';
  const columns: Column<Order>[] = [
    {
      title: 'Order',
      value: (item) => item.order_id,
      render: (item) => button(item.order_id, () => inspect(view, item), 'text'),
    },
    {
      title: 'Partner',
      value: (item) => item.name,
      render: (item) => rowLabel(item.name, item.code),
    },
    { title: 'Date', value: (item) => item.created_at, render: (item) => stamp(item.created_at) },
    { title: 'Currency', value: (item) => item.currency },
  ];
  if (sales) {
    columns.push(
      { title: 'Source', value: (item) => item.provider },
      amount('Sale', (item) => item.amount),
      amount('Refunded', (item) => item.refunded),
    );
  } else {
    columns.push({
      title: 'Hold ends',
      value: (item) => item.hold_until,
      render: (item) => stamp(item.hold_until),
    });
  }
  columns.push(
    amount('Commission', (item) => item.commission),
    {
      title: 'Status',
      value: (item) => (item.dispute === 'open' ? 'disputed' : item.status),
      render: (item) => status(item.dispute === 'open' ? 'disputed' : item.status),
    },
  );
  if (!sales && view.finance)
    columns.push({ title: '', render: (item) => reviewActions(view, item) ?? '' });
  const inspectOrder = () => {
    edit(
      'Find a sale',
      [field('Order ID, sale ID, click ID or partner code', 'q')],
      'Find sale',
      async (data) => {
        const lookup = filtered(view, mode, { q: entry(data, 'q') });
        const matches = await api<Order[]>(lookup);
        if (!matches.length)
          throw new Error('No sale matches this ID. Check the program filter and try again.');
        if (matches.length === 1) await inspect(view, matches[0]);
        else
          modal(
            'Matching sales',
            grid('Sales', matches, columns.slice(0, 4), blank('No sales.'), undefined, lookup),
          );
      },
    );
  };
  return el(
    'div',
    'screen',
    heading(
      title,
      button('Find a sale', inspectOrder),
      sales && view.finance && button('Record sale', () => recordSale(view), 'primary'),
    ),
    grid(
      title,
      rows,
      columns,
      blank(
        sales
          ? 'Connect a payment service or record a sale to see it here.'
          : 'Commissions appear after a referred customer pays.',
        link(sales ? 'Integrations' : 'View sales', sales ? '#integrations' : '#conversions'),
      ),
      (item) => (item.dispute === 'open' ? 'disputed' : item.status),
      source,
    ),
  );
}

export function conversions(view: View) {
  return orders(view, 'conversions');
}
export function commissions(view: View) {
  return orders(view, 'commissions');
}

function recordPayout(view: View, row: Balance) {
  edit(
    'Record payout',
    [
      rowLabel(row.name, programName(view, row.program_id) + ' · ' + row.code),
      el('p', 'amount', money(row.payable, row.currency)),
      hint(
        'Record this payout after you send the money to the partner. Refercent does not move funds.',
      ),
      field('Payment reference', 'reference', { maxLength: 255 }),
      field('I sent this amount to the partner.', 'paid', { type: 'checkbox' }),
    ],
    'Record payout',
    async (data) => {
      const result = await api<{ status: string }>('/api/payouts', 'POST', {
        partner_id: row.partner_id,
        amount: row.payable,
        reference: entry(data, 'reference'),
      });
      await view.refresh();
      notify(
        result.status === 'duplicate'
          ? 'This payment reference is already in the ledger.'
          : 'Payout recorded.',
      );
    },
  );
}

export async function payouts(view: View) {
  const [balances, history] = await Promise.all([
    api<Balance[]>(filtered(view, 'balances')),
    api<Payment[]>(filtered(view, 'payouts')),
  ]);
  const eligible = (row: Balance) =>
    row.partner_status === 'approved' && row.payable > 0 && row.payable >= row.minimum;
  const ready = view.finance && balances.some(eligible);
  const paypal = new Set(
    balances
      .filter((row) => eligible(row) && row.payout_method === 'paypal')
      .map((row) => row.currency),
  );
  return el(
    'div',
    'screen',
    heading(
      'Payouts',
      ready && link('Download payout CSV', apiBase + filtered(view, 'balances.csv'), 'quiet'),
      ...Array.from(
        paypal,
        (currency) =>
          ready &&
          link(
            'PayPal ' + currency + ' CSV',
            apiBase + filtered(view, 'balances.csv', { format: 'paypal', currency }),
            'quiet',
          ),
      ),
    ),
    section(
      'Balances',
      hint('Record a payment after the commission clears its hold and meets the minimum payout.'),
      grid(
        'Balances',
        balances,
        [
          {
            title: 'Partner',
            value: (item) => item.name,
            render: (item) => rowLabel(item.name, item.code),
          },
          { title: 'Currency', value: (item) => item.currency },
          amount('Pending', (item) => item.pending),
          amount('Held', (item) => item.held),
          amount('Minimum', (item) => item.minimum),
          amount('Balance', (item) => item.payable),
          amount('Paid', (item) => item.paid),
          {
            title: '',
            render: (item) =>
              view.finance && eligible(item)
                ? button('Record payout', () => recordPayout(view, item))
                : '',
          },
        ],
        blank('Partner balances appear here after the first commission.'),
        undefined,
        filtered(view, 'balances'),
      ),
    ),
    section(
      'Payout history',
      grid(
        'Payments',
        history,
        [
          {
            title: 'Date',
            value: (item) => item.created_at,
            render: (item) => stamp(item.created_at, true),
          },
          {
            title: 'Partner',
            value: (item) => item.name,
            render: (item) => rowLabel(item.name, item.code),
          },
          { title: 'Reference', value: (item) => item.reference },
          { title: 'Currency', value: (item) => item.currency },
          amount('Paid', (item) => item.amount),
        ],
        blank('No payouts recorded.'),
        undefined,
        filtered(view, 'payouts'),
      ),
    ),
  );
}
