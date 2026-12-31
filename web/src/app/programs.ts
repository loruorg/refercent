import { api, apiBase } from '../lib/api';
import type { Partner, Program, View } from './model';
import { programName } from './model';
import { grid } from './grid';
import { importPartners } from './import';
import { readTiers, tierEditor } from './tiers';
import {
  blank,
  button,
  choose,
  copyText,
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
  moneyField,
  notify,
  readMoney,
  rowLabel,
  section,
  stamp,
  status,
  words,
} from './ui';

interface Creative {
  id: string;
  program_id: string;
  title: string;
  description: string;
  url: string;
}

function urlFor(program: Program) {
  return location.origin + '/programs/' + encodeURIComponent(program.slug);
}

function textArea(label: string, name: string, value = '') {
  const input = el('textarea', '');
  input.name = name;
  input.rows = 3;
  input.value = value;
  return el('label', 'field', label, input);
}

function check(label: string, name: string, checked = false) {
  return field(label, name, { type: 'checkbox', required: false, checked });
}

export function percent(bps: number) {
  return (bps / 100).toLocaleString('en-US', { maximumFractionDigits: 2 }) + '%';
}

function numberField(label: string, name: string, value: number, min: number, max: number) {
  return field(label, name, {
    type: 'number',
    value: String(value),
    min: String(min),
    max: String(max),
  });
}

function rate(bps: number | null, optional = false) {
  return field(
    optional ? 'Custom rate (%)' : 'Commission (%)',
    'commission_bps',
    {
      inputMode: 'decimal',
      value: bps === null ? '' : String(bps / 100),
      required: !optional,
      type: 'number',
      min: '0',
      step: '0.01',
      max: '100',
    },
    optional ? 'Leave blank to use the program rate and tiers.' : undefined,
  );
}

function programChoice(view: View, selected?: string) {
  return choose(
    'Program',
    'program_id',
    view.programs.map((item) => [item.id, item.name]),
    selected ?? view.selected?.id,
  );
}

export function programForm(view: View, item?: Program) {
  const months = item?.recurrence_months;
  const interval = choose(
    'Repeat commissions',
    'repeat',
    [
      ['once', 'First payment only'],
      ['limited', 'For a fixed period'],
      ['lifetime', 'All payments'],
    ],
    months == null ? 'lifetime' : months ? 'limited' : 'once',
  );
  const period = numberField('Months after the first sale', 'months', months || 12, 1, 1200);
  const repeat = interval.querySelector('select')!;
  function togglePeriod() {
    period.hidden = repeat.value !== 'limited';
    period.querySelector('input')!.disabled = period.hidden;
  }
  repeat.addEventListener('change', togglePeriod);
  togglePeriod();
  const method = choose(
    'Commission type',
    'rule',
    [
      ['rate', 'Percentage'],
      ['fixed', 'Fixed amount'],
    ],
    item?.flat_amount ? 'fixed' : 'rate',
  );
  const currency = field('Currency', 'currency', {
    value: item?.currency ?? 'USD',
    maxLength: 3,
    minLength: 3,
    pattern: '[a-zA-Z]{3}',
  });
  const code = currency.querySelector('input')!;
  const fixed = moneyField('Flat commission', 'flat_amount', code.value, item?.flat_amount ?? 0);
  const order = moneyField('Minimum order', 'min_order', code.value, item?.min_order ?? 0);
  const payout = moneyField('Minimum payout', 'min_payout', code.value, item?.min_payout ?? 0);
  function setCurrency() {
    for (const amount of [fixed, order, payout]) amount.setCurrency(code.value);
    fixed.input.min = fixed.input.step;
  }
  code.addEventListener('input', setCurrency);
  setCurrency();
  const percentage = rate(item?.commission_bps ?? 2000);
  const base = percentage.querySelector('input')!;
  const tiers = tierEditor(base, item?.tiers);
  function toggleCommission() {
    const flat = method.querySelector('select')!.value === 'fixed';
    fixed.node.hidden = !flat;
    fixed.input.disabled = !flat;
    percentage.hidden = flat;
    base.disabled = flat;
    tiers.update();
  }
  method.addEventListener('change', toggleCommission);
  toggleCommission();
  const name = field('Program name', 'name', { value: item?.name ?? '' });
  const slug = field(
    'Short name',
    'slug',
    { pattern: '[a-z0-9][a-z0-9\\-]*', value: item?.slug ?? '' },
    'Use lowercase letters, numbers and hyphens.',
  );
  const slugInput = slug.querySelector('input')!;
  let automatic = !item;
  slugInput.addEventListener('input', () => {
    automatic = false;
  });
  name.addEventListener('input', () => {
    if (automatic)
      slugInput.value = name
        .querySelector('input')!
        .value.toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '');
  });
  edit(
    item ? 'Edit program' : 'Create program',
    [
      name,
      field('Destination URL', 'website', {
        type: 'url',
        placeholder: 'https://example.com',
        value: item?.website ?? '',
      }),
      slug,
      el('div', 'pair', currency, method),
      el('div', 'pair', fixed.node, percentage, order.node),
      tiers.controls,
      el(
        'div',
        'pair',
        payout.node,
        numberField('Hold period (days)', 'hold_days', item?.hold_days ?? 30, 0, 365),
      ),
      el('div', 'pair', interval, period),
      el(
        'div',
        'pair',
        choose(
          'Credit the',
          'attribution',
          [
            ['first', 'First click'],
            ['last', 'Last click'],
          ],
          item?.attribution ?? 'last',
        ),
        numberField('Referral window (days)', 'cookie_days', item?.cookie_days ?? 30, 1, 365),
      ),
      textArea('Description', 'description', item?.description),
      textArea('Program terms', 'terms', item?.terms),
      check('List this program in the directory', 'public', item?.public),
      check('Approve new partners automatically', 'auto_approve', item?.auto_approve),
      check('Keep the program active', 'active', item?.active ?? true),
    ],
    item ? 'Save changes' : 'Create program',
    async (data) => {
      const unit = entry(data, 'currency').toUpperCase();
      const result = await api<Program>(
        item ? '/api/programs/' + item.id : '/api/programs',
        item ? 'PATCH' : 'POST',
        {
          name: entry(data, 'name'),
          slug: entry(data, 'slug'),
          website: entry(data, 'website'),
          description: entry(data, 'description'),
          terms: entry(data, 'terms'),
          currency: unit,
          commission_bps: minorUnits(entry(data, 'commission_bps') || '0'),
          tiers: readTiers(data),
          flat_amount: readMoney(data, 'flat_amount', unit),
          cookie_days: Number(data.get('cookie_days')),
          hold_days: Number(data.get('hold_days')),
          min_payout: readMoney(data, 'min_payout', unit),
          min_order: readMoney(data, 'min_order', unit),
          attribution: entry(data, 'attribution'),
          active: data.has('active'),
          public: data.has('public'),
          auto_approve: data.has('auto_approve'),
          recurrence_months:
            repeat.value === 'lifetime'
              ? null
              : repeat.value === 'once'
                ? 0
                : Number(data.get('months')),
        },
      );
      if (!item && result?.id) view.select(result.id);
      await view.refresh();
      notify(item ? 'Program saved.' : 'Program created.');
    },
  );
}

function pauseProgram(view: View, item: Program) {
  edit(
    'Pause ' + item.name + '?',
    [hint('Referral links will stop working until you activate this program again.')],
    'Pause program',
    async () => {
      await api('/api/programs/' + item.id, 'PATCH', { active: false });
      await view.refresh();
    },
    { danger: true, done: 'Program paused.' },
  );
}

export function programs(view: View) {
  return el(
    'div',
    'screen',
    heading(
      'Programs',
      view.manage && button('Create program', () => programForm(view), 'primary'),
    ),
    grid(
      'Programs',
      view.programs,
      [
        {
          title: 'Name',
          value: (item) => item.name,
          render: (item) => rowLabel(item.name, item.website),
        },
        {
          title: 'Commission',
          value: (item) =>
            item.flat_amount
              ? money(item.flat_amount, item.currency)
              : percent(item.commission_bps) +
                (item.tiers?.length ? ' to ' + percent(item.tiers.at(-1)!.commission_bps) : ''),
        },
        {
          title: 'Window',
          value: (item) => item.cookie_days,
          render: (item) => item.cookie_days + ' days',
        },
        {
          title: 'Status',
          value: (item) => (item.active ? 'Active' : 'Paused'),
          render: (item) => status(item.active ? 'active' : 'paused'),
        },
        {
          title: 'Directory',
          value: (item) => (item.public ? urlFor(item) : 'Private'),
          render: (item) =>
            item.public && item.active ? link('View listing', urlFor(item)) : 'Unlisted',
        },
        {
          title: '',
          render: (item) =>
            el(
              'div',
              'actions',
              button('View results', () => {
                view.select(item.id);
                location.hash = 'overview';
              }),
              view.manage && button('Edit', () => programForm(view, item)),
              item.active &&
                view.user.role === 'owner' &&
                button('Pause', () => pauseProgram(view, item)),
            ),
        },
      ],
      blank('When you create a program, you can set the commission and share referral links.'),
    ),
  );
}

function editCreative(view: View) {
  edit(
    'Add resource',
    [
      programChoice(view),
      field('Title', 'title'),
      field('File or page URL', 'url', {
        type: 'url',
        placeholder: 'https://example.com/press-kit',
      }),
      textArea('How to use this resource', 'description'),
    ],
    'Share with partners',
    async (data) => {
      await api('/api/creatives', 'POST', {
        title: entry(data, 'title'),
        url: entry(data, 'url'),
        program_id: entry(data, 'program_id'),
        description: entry(data, 'description'),
      });
      await view.refresh();
    },
    { done: 'Resource shared with partners.' },
  );
}

export async function resources(view: View) {
  const items = await api<Creative[]>('/api/creatives');
  const rows = items.filter((item) => !view.selected || item.program_id === view.selected.id);
  return el(
    'div',
    'screen',
    heading(
      'Resources',
      view.manage &&
        !!view.programs.length &&
        button('Add resource', () => editCreative(view), 'primary'),
    ),
    grid(
      'Resources',
      rows,
      [
        {
          title: 'Resource',
          value: (item) => item.title,
          render: (item) => rowLabel(item.title, item.description),
        },
        { title: 'Program', value: (item) => programName(view, item.program_id) },
        {
          title: 'URL',
          value: (item) => item.url,
          render: (item) =>
            /^https?:\/\//i.test(item.url) ? link('Open resource', item.url) : 'Invalid URL',
        },
        {
          title: '',
          render: (item) =>
            view.manage
              ? button('Remove', () => {
                  edit(
                    'Remove resource',
                    [hint('Partners will lose access to the link for "' + item.title + '".')],
                    'Remove link',
                    async () => {
                      await api('/api/creatives/' + item.id, 'DELETE');
                      await view.refresh();
                    },
                    { danger: true, done: 'Resource removed.' },
                  );
                })
              : '',
        },
      ],
      blank(
        view.programs.length
          ? 'Share links to images, product guides or approved copy with your partners.'
          : 'Create a program first.',
        !view.programs.length ? link('Programs', '#programs') : undefined,
      ),
    ),
  );
}

async function invitation(item: Partner) {
  const result = await api<{ token: string }>('/api/partners/' + item.id + '/invite', 'POST', {});
  const url = location.origin + '/partners#invite=' + encodeURIComponent(result.token);
  modal(
    'Partner invitation',
    hint('Send this link to ' + item.email + '. It expires in seven days.'),
    copyText('Invitation link', url),
  );
}

function partnerForm(view: View, item?: Partner) {
  const statusChoices: Partner['status'][] = ['pending', 'approved', 'rejected', 'suspended'];
  edit(
    item ? 'Edit partner' : 'Add partner',
    [
      item ? hint(programName(view, item.program_id)) : programChoice(view),
      field('Name', 'name', { value: item?.name ?? '' }),
      field('Email address', 'email', {
        type: 'email',
        value: item?.email ?? '',
        readOnly: !!item?.user_id,
      }),
      el(
        'div',
        'pair',
        field(
          'Referral code',
          'code',
          { value: item?.code ?? '', required: false },
          'Leave blank to generate a code.',
        ),
        field('Coupon', 'coupon', { value: item?.coupon ?? '', required: false }),
      ),
      el(
        'div',
        'pair',
        choose(
          'Status',
          'status',
          statusChoices.map((value) => [value, words(value)]),
          item?.status ?? 'approved',
        ),
        rate(item?.commission_bps ?? null, true),
      ),
      textArea('Private notes', 'notes', item?.notes),
      item?.application && section('Application', hint(item.application)),
    ],
    item ? 'Save changes' : 'Add partner',
    async (data) => {
      await api(item ? '/api/partners/' + item.id : '/api/partners', item ? 'PATCH' : 'POST', {
        program_id: item?.program_id ?? entry(data, 'program_id'),
        name: entry(data, 'name'),
        email: entry(data, 'email'),
        code: entry(data, 'code') || undefined,
        coupon: entry(data, 'coupon') || null,
        status: entry(data, 'status'),
        notes: entry(data, 'notes'),
        commission_bps: entry(data, 'commission_bps')
          ? minorUnits(entry(data, 'commission_bps'))
          : null,
      });
      await view.refresh();
      notify(item ? 'Partner saved.' : 'Partner added. Open the partner to create an invitation.');
    },
  );
}

function partnerDetails(view: View, item: Partner) {
  const referral = (apiBase || location.origin) + '/r/' + encodeURIComponent(item.code);
  const dialog = modal(
    item.name,
    rowLabel(item.email || item.code, programName(view, item.program_id)),
    status(item.status),
    item.application && section('Application', hint(item.application)),
    item.notes && section('Private notes', hint(item.notes)),
    !!item.coupon && section('Coupon', hint(item.coupon)),
    item.status === 'approved' && copyText('Referral link', referral),
    view.finance &&
      item.payout_address &&
      section('Payout method', rowLabel(item.payout_method, item.payout_address)),
    view.manage &&
      el(
        'div',
        'actions',
        button(
          item.status === 'pending' ? 'Review application' : 'Edit partner',
          () => {
            dialog.close();
            partnerForm(view, item);
          },
          'primary',
        ),
        item.email &&
          !item.user_id &&
          item.status === 'approved' &&
          button('Create invitation', () => {
            edit(
              'Create invitation',
              [hint('This will cancel previous invitations for ' + item.email + '.')],
              'Create link',
              async () => {
                await invitation(item);
              },
            );
          }),
      ),
  );
}

export async function partners(view: View) {
  const items = await api<Partner[]>('/api/partners');
  const rows = items.filter((item) => !view.selected || item.program_id === view.selected.id);
  return el(
    'div',
    'screen',
    heading(
      'Partners',
      view.manage &&
        !!view.programs.length &&
        button('Import CSV', () => importPartners(view, programChoice(view))),
      view.manage &&
        !!view.programs.length &&
        button('Add partner', () => partnerForm(view), 'primary'),
    ),
    grid(
      'Partners',
      rows,
      [
        {
          title: 'Partner',
          value: (item) => item.name,
          render: (item) => button(item.name, () => partnerDetails(view, item), 'text'),
        },
        ...(view.finance ? [{ title: 'Email', value: (item: Partner) => item.email }] : []),
        { title: 'Program', value: (item) => programName(view, item.program_id) },
        { title: 'Code', value: (item) => item.code },
        {
          title: 'Rate',
          value: (item) =>
            item.commission_bps === null ? 'Program rate' : percent(item.commission_bps),
        },
        { title: 'Status', value: (item) => item.status, render: (item) => status(item.status) },
        {
          title: 'Joined',
          value: (item) => item.created_at,
          render: (item) => stamp(item.created_at),
        },
        {
          title: '',
          render: (item) =>
            view.manage && item.status === 'pending'
              ? button('Review', () => partnerForm(view, item))
              : button('Details', () => partnerDetails(view, item)),
        },
      ],
      blank(
        view.programs.length
          ? 'Applications and partners will appear here.'
          : 'Create a program before you add partners.',
        link('View programs', '#programs'),
      ),
      (item) => item.status,
    ),
  );
}
