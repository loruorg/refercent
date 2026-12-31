import { api } from '../lib/api';
import { grid } from './grid';
import { filtered, type View, type Partner } from './model';
import { programForm } from './programs';
import { play } from '../lib/sound';
import {
  blank,
  button,
  choose,
  dropdown,
  edit,
  el,
  entry,
  field,
  heading,
  hint,
  link,
  message,
  money,
  rowLabel,
  section,
  stamp,
  status,
} from './ui';

interface Metrics {
  clicks: number;
  leads: number;
  sales: number;
  revenue: number;
  commission: number;
}

interface Report {
  currency: string;
  currencies: string[];
  totals: Metrics & {
    visitors: number;
    pending: number;
    approved: number;
    paid: number;
    refunds: number;
  };
  daily: (Metrics & { day: string })[];
  partners: (Metrics & { partner_id: string; name: string; code: string })[];
}

interface Visit {
  id: string;
  created_at: string;
  code: string;
  name: string;
  sub_id: string;
  bot: boolean;
}
interface Lead {
  id: string;
  created_at: string;
  name: string;
  code: string;
  provider: string;
  click_id: string;
  first_sale_at: string | null;
}

function setup(view: View) {
  const paid = view.billing.hosted && !view.billing.plan;
  return el(
    'div',
    'screen',
    heading('Overview'),
    el(
      'section',
      'intro panel',
      el(
        'div',
        'stack',
        el('h2', '', 'Set up your affiliate program'),
        hint('Choose a commission and the page where your partner links should send visitors.'),
        !view.manage
          ? hint('Ask the workspace owner to create the first program.')
          : paid
            ? link('Choose a plan', '#billing', 'primary')
            : button('Create program', () => programForm(view), 'primary'),
      ),
      Object.assign(el('img', ''), { src: '/coins/gold.webp', alt: '', width: 380, height: 370 }),
    ),
    el(
      'div',
      'pair',
      section(
        'Payment services',
        hint('Connect Stripe or Turmite so that sales and refunds update your commissions.'),
        link('Set up tracking', '#integrations'),
      ),
      section(
        'Partner access',
        hint('Invite a partner or publish a program in the directory.'),
        link('View the directory', '/programs'),
      ),
    ),
  );
}

const series = {
  revenue: 'Revenue',
  commission: 'Commission',
  sales: 'Sales',
  clicks: 'Clicks',
  leads: 'Leads',
};

function metric(report: Report, key: keyof Metrics, value: number) {
  return key === 'revenue' || key === 'commission'
    ? money(value, report.currency)
    : value.toLocaleString('en-US');
}

function chart(report: Report) {
  const options = el('div', 'metrics');
  const graph = el('div', 'plot');
  const day = el('output', '');
  const range = el('input', 'range');
  range.type = 'range';
  range.min = '0';
  range.max = String(report.daily.length - 1);
  range.value = range.max;
  range.setAttribute('aria-label', 'Day in report');
  const axis = el('div', 'spread');
  function point(event: PointerEvent) {
    const box = graph.getBoundingClientRect();
    const index = Math.floor(((event.clientX - box.left) * report.daily.length) / box.width);
    range.value = String(index);
    range.dispatchEvent(new Event('input'));
  }
  graph.addEventListener('pointermove', point);
  graph.addEventListener('pointerdown', point);
  const values = el('div', 'trend');
  const control = el('div', 'plot-control', graph, range);
  const detail = el('div', 'compact', day, control, axis);
  const nav = new Map<keyof Metrics, HTMLButtonElement>();
  // The bars stay in place between metrics, so each day grows or shrinks to its new value.
  const bars = report.daily.map(() => el('span', ''));
  graph.append(...bars.map((bar) => el('div', 'column', bar)));
  const formatDay = (index: number) => {
    const date = report.daily[index]?.day;
    return date ? stamp(date.slice(0, 10) + 'T12:00:00') : '';
  };
  function show(key: keyof Metrics) {
    for (const [name, item] of nav) item.setAttribute('aria-pressed', String(key === name));
    const data = report.daily;
    if (!data.length || data.every((item) => item[key] === 0)) {
      values.replaceChildren(blank('No ' + series[key].toLowerCase() + ' in this period.'));
      return;
    }
    const max = Math.max(...data.map((row) => row[key]), 1);
    const min = Math.min(...data.map((row) => row[key]), 0);
    const inset = (from: number, to: number) => (100 * (to - from)) / (max - min) + '%';
    for (const [index, row] of data.entries()) {
      const value = row[key];
      const [top, bottom] = [Math.max(value, 0), Math.min(value, 0)];
      bars[index].style.clipPath =
        'inset(' + inset(top, max) + ' 0 ' + inset(min, bottom) + ' 0 round 0.2rem)';
    }
    const first = formatDay(0);
    const last = formatDay(data.length - 1);
    axis.replaceChildren(el('small', '', first), first !== last ? el('small', '', last) : '');
    range.oninput = () => {
      const index = range.valueAsNumber;
      const current = data[index];
      if (!current) return;
      const label =
        formatDay(index) + ' · ' + series[key] + ' ' + metric(report, key, current[key]);
      day.textContent = label;
      range.setAttribute('aria-valuetext', label);
      for (const [day, bar] of bars.entries())
        bar.parentElement!.classList.toggle('chosen', day === index);
    };
    range.dispatchEvent(new Event('input'));
    values.replaceChildren(detail);
  }
  for (const key of Object.keys(series) as (keyof Metrics)[]) {
    const item = button(
      series[key],
      () => {
        if (item.getAttribute('aria-pressed') === 'false') play('tap');
        show(key);
      },
      'metric',
    );
    item.append(el('span', '', metric(report, key, report.totals[key])));
    nav.set(key, item);
    options.append(item);
  }
  show('revenue');
  return el('div', 'panel stack', options, values);
}

function results(report: Report) {
  const totals = report.totals;
  const rates = new Intl.NumberFormat('en-US', { style: 'percent', maximumFractionDigits: 2 });
  const summary = [
    ['Visitors', totals.visitors.toLocaleString('en-US')],
    ['Sales per click', totals.clicks ? rates.format(totals.sales / totals.clicks) : 'No clicks'],
    ['Refunded', money(totals.refunds, report.currency)],
    ['Pending', money(totals.pending, report.currency)],
    ['Approved', money(totals.approved, report.currency)],
    ['Paid', money(totals.paid, report.currency)],
  ];
  return el(
    'div',
    'screen',
    chart(report),
    el('div', 'summary', ...summary.map(([title, amount]) => rowLabel(amount, title))),
    section(
      'Partner results',
      grid(
        'Partner results',
        report.partners,
        [
          {
            title: 'Partner',
            value: (item) => item.name,
            render: (item) => rowLabel(item.name, item.code),
          },
          { title: 'Clicks', value: (item) => item.clicks, numeric: true },
          { title: 'Leads', value: (item) => item.leads, numeric: true },
          { title: 'Sales', value: (item) => item.sales, numeric: true },
          {
            title: 'Revenue',
            exportTitle: 'Revenue (' + report.currency + ' minor units)',
            value: (item) => item.revenue,
            numeric: true,
            render: (item) => money(item.revenue, report.currency),
          },
          {
            title: 'Commission',
            exportTitle: 'Commission (' + report.currency + ' minor units)',
            value: (item) => item.commission,
            numeric: true,
            render: (item) => money(item.commission, report.currency),
          },
        ],
        blank(
          'When partners share their links, you can compare their results here.',
          link('Manage partners', '#partners'),
        ),
      ),
    ),
  );
}

export async function overview(view: View) {
  if (!view.programs.length) return setup(view);
  const period = dropdown(
    'days',
    [
      ['7', 'Last 7 days'],
      ['30', 'Last 30 days'],
      ['90', 'Last 90 days'],
    ],
    '30',
  );
  period.setAttribute('aria-label', 'Report period');
  const unit = dropdown('currency', []);
  unit.setAttribute('aria-label', 'Currency');
  const [partners, connectors] = await Promise.all([
    api<Partner[]>('/api/partners'),
    api<{ connected: boolean }[]>('/api/connectors'),
  ]);
  const active = partners.filter((row) => !view.selected || row.program_id === view.selected.id);
  const partner = dropdown('partner_id', [
    ['', 'All partners'],
    ...active.map((row) => [row.id, row.name] as const),
  ]);
  partner.setAttribute('aria-label', 'Filter by partner');
  const content = el('div', '');
  let revision = 0;
  const load = async (resetCurrency = false) => {
    const current = ++revision;
    const options: Record<string, string> = { days: period.value };
    if (unit.value && !resetCurrency) options.currency = unit.value;
    if (partner.value) options.partner_id = partner.value;
    content.setAttribute('aria-busy', 'true');
    try {
      const report = await api<Report>(filtered(view, 'report', options));
      if (current !== revision) return;
      unit.replaceChildren(
        ...report.currencies.map(
          (value) => new Option(value, value, false, value === report.currency),
        ),
      );
      unit.hidden = report.currencies.length <= 1;
      content.replaceChildren(results(report));
    } catch (error) {
      if (current === revision)
        content.replaceChildren(
          blank(
            message(error),
            button('Try again', () => load(true)),
          ),
        );
    } finally {
      if (current === revision) content.setAttribute('aria-busy', 'false');
    }
  };
  partner.addEventListener('change', () => {
    void load(true);
  });
  period.addEventListener('change', () => {
    void load();
  });
  unit.addEventListener('change', () => {
    void load();
  });
  await load();
  const pending = active.filter((item) => item.status === 'pending').length;
  const untracked = !connectors.some((row) => row.connected);
  return el(
    'div',
    'screen',
    heading('Overview', !!active.length && partner, unit, period),
    view.manage &&
      (untracked || pending > 0) &&
      el(
        'div',
        'nudge',
        untracked && link('Connect a payment service to track sales', '#integrations'),
        pending > 0 && link('Review partner applications (' + pending + ')', '#partners'),
      ),
    content,
  );
}

function recordLead(view: View, click?: string) {
  edit(
    'Record lead',
    [
      field('Click ID', 'click_id', { value: click ?? '' }),
      choose('Payment service', 'provider', [
        ['manual', 'Manual'],
        ['stripe', 'Stripe'],
        ['turmite', 'Turmite'],
      ]),
      field('Customer ID', 'customer_id'),
      field('Customer email', 'email', { type: 'email', required: false }),
    ],
    'Record lead',
    async (data) => {
      await api('/api/leads', 'POST', {
        click_id: entry(data, 'click_id'),
        provider: entry(data, 'provider'),
        customer_id: entry(data, 'customer_id'),
        email: entry(data, 'email') || undefined,
      });
      await view.refresh();
    },
    { done: 'Lead recorded.' },
  );
}

export async function traffic(view: View) {
  const [clicks, leads] = await Promise.all([
    api<Visit[]>(filtered(view, 'clicks')),
    api<Lead[]>(filtered(view, 'leads')),
  ]);
  return el(
    'div',
    'screen',
    heading('Traffic', view.finance && button('Record lead', () => recordLead(view), 'primary')),
    section(
      'Clicks',
      grid(
        'Clicks',
        clicks,
        [
          {
            title: 'Time',
            value: (row) => row.created_at,
            render: (row) => stamp(row.created_at, true),
          },
          {
            title: 'Partner',
            value: (row) => row.name,
            render: (row) => rowLabel(row.name, row.code),
          },
          { title: 'Channel', value: (row) => row.sub_id || 'Direct' },
          { title: 'Click ID', value: (row) => row.id },
          { title: 'Type', value: (row) => (row.bot ? 'Bot' : 'Visit') },
          {
            title: '',
            render: (row) =>
              view.finance && !row.bot ? button('Add lead', () => recordLead(view, row.id)) : '',
          },
        ],
        blank('Referral clicks will appear here.', link('View partners', '#partners')),
        undefined,
        filtered(view, 'clicks'),
      ),
    ),
    section(
      'Leads',
      grid(
        'Leads',
        leads,
        [
          {
            title: 'Time',
            value: (row) => row.created_at,
            render: (row) => stamp(row.created_at, true),
          },
          {
            title: 'Partner',
            value: (row) => row.name,
            render: (row) => rowLabel(row.name, row.code),
          },
          { title: 'Source', value: (row) => row.provider },
          { title: 'Click ID', value: (row) => row.click_id },
          {
            title: 'First sale',
            value: (row) => row.first_sale_at,
            render: (row) => (row.first_sale_at ? stamp(row.first_sale_at) : status('pending')),
          },
        ],
        blank('Link a customer ID to a click to track the first sale.'),
        undefined,
        filtered(view, 'leads'),
      ),
    ),
  );
}
