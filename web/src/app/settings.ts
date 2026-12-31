import { api, apiBase } from '../lib/api';
import type { Role, View } from './model';
import { grid } from './grid';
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
  modal,
  money,
  notify,
  rowLabel,
  section,
  stamp,
  status,
} from './ui';

type Provider = 'stripe' | 'turmite';
interface Connector {
  provider: Provider;
  connected: boolean;
  path: string;
  last_event_at: string | null;
}
interface Key {
  id: string;
  prefix: string;
  name: string;
  created_at: string;
}
interface Member {
  user_id: string;
  name: string;
  email: string;
  role: Role;
}
interface Activity {
  id: string;
  action: string;
  created_at: string;
  entity_id: string;
}

const providers = { stripe: 'Stripe', turmite: 'Turmite' };
const events = [
  'payment_intent.succeeded',
  'checkout.session.completed',
  'checkout.session.async_payment_succeeded',
  'invoice.paid',
  'invoice_payment.paid',
  'charge.refunded',
  'charge.dispute.created',
  'charge.dispute.closed',
];

function connection(view: View, item: Connector) {
  const provider = providers[item.provider];
  const path = '/api/connectors/' + item.provider;
  const configure = () => {
    edit(
      (item.connected ? 'Update ' : 'Connect ') + provider,
      [
        hint('Register this webhook endpoint in ' + provider + '.'),
        copyText('Webhook URL', (apiBase || location.origin) + item.path),
        item.provider === 'stripe'
          ? el(
              'div',
              'stack',
              copyText('Stripe events', events.join('\n')),
              hint(
                'Set client_reference_id to the click ID at checkout. For a subscription, also set subscription_data.metadata.refercent_click. For a standalone PaymentIntent, set metadata.refercent_direct=true and metadata.refercent_click.',
              ),
            )
          : hint(
              'Before checkout, register the order and click ID from your server with POST /api/orders/turmite. Use the same order ID on the invoice.',
            ),
        field(
          item.provider === 'stripe' ? 'Webhook signing secret' : 'Webhook or IPN signing secret',
          'secret',
          { type: 'password', autocomplete: 'new-password' },
        ),
      ],
      'Save connection',
      async (data) => {
        await api(path, 'PUT', { secret: entry(data, 'secret') });
        await view.refresh();
        notify(provider + ' settings saved.');
      },
    );
  };
  const disconnect = () => {
    edit(
      'Disconnect ' + provider,
      [hint('Refercent will stop receiving sales and refunds from ' + provider + '.')],
      'Disconnect',
      async () => {
        await api(path, 'DELETE');
        await view.refresh();
      },
    );
  };
  return el(
    'section',
    'spread panel',
    el(
      'div',
      'compact',
      el('h2', '', provider),
      status(item.connected ? 'connected' : 'disconnected'),
      item.connected &&
        hint(
          item.last_event_at
            ? 'Last event on ' + stamp(item.last_event_at, true)
            : 'No events received yet.',
        ),
    ),
    view.manage &&
      el(
        'div',
        'actions',
        item.connected && button('Disconnect', disconnect),
        button(
          item.connected ? 'Settings' : 'Connect ' + provider,
          configure,
          item.connected ? 'quiet' : 'primary',
        ),
      ),
  );
}

function keyForm(view: View) {
  edit(
    'Create API key',
    [
      field('Key name', 'name'),
      hint('Store this key on your server. Keep it out of browser code.'),
    ],
    'Create key',
    async (data) => {
      const result = await api<{ key: string }>('/api/keys', 'POST', { name: entry(data, 'name') });
      modal(
        'Save your API key',
        hint('Copy this key now. Refercent will not show it again.'),
        copyText('API key', result.key),
      );
      await view.refresh();
    },
  );
}

export async function integrations(view: View) {
  const [connectors, keys] = await Promise.all([
    api<Connector[]>('/api/connectors'),
    view.manage ? api<Key[]>('/api/keys') : [],
  ]);
  const snippet =
    '<script defer src="' +
    location.origin +
    '/track.js" data-api="' +
    (apiBase || location.origin) +
    '"></script>';
  return el(
    'div',
    'screen',
    heading('Integrations'),
    el('div', 'pair', ...connectors.map((item) => connection(view, item))),
    section(
      'Track referrals',
      hint('Add this script to the pages where customers arrive and check out.'),
      copyText('Tracking script', snippet),
      hint('Send window.Refercent.clickId to your server when the customer signs up or pays.'),
      link('Read the integration guide', '/docs'),
    ),
    view.manage &&
      section(
        'API keys',
        el(
          'div',
          'spread',
          hint('Use a separate key for each server integration.'),
          button('Create API key', () => keyForm(view)),
        ),
        grid(
          'Keys',
          keys,
          [
            { title: 'Name', value: (item) => item.name },
            { title: 'Prefix', value: (item) => item.prefix },
            {
              title: 'Created',
              value: (item) => item.created_at,
              render: (item) => stamp(item.created_at),
            },
            {
              title: '',
              render: (item) =>
                button('Revoke', () => {
                  edit(
                    'Revoke API key',
                    [hint('Requests that use "' + item.name + '" will fail immediately.')],
                    'Revoke key',
                    async () => {
                      await api('/api/keys/' + item.id, 'DELETE');
                      await view.refresh();
                    },
                  );
                }),
            },
          ],
          blank('No API keys yet.'),
        ),
      ),
  );
}

export async function team(view: View) {
  const rows = await api<Member[]>('/api/team');
  const add = () => {
    edit(
      'Add team member',
      [
        field(
          'Account email',
          'email',
          { type: 'email' },
          'This person must already have a Refercent account.',
        ),
        choose('Role', 'role', [
          ['viewer', 'Viewer'],
          ['finance', 'Finance'],
          ['admin', 'Admin'],
        ]),
        hint(
          'Viewers can read reports. Finance can also review commissions and record payouts. Admins can manage programs and integrations.',
        ),
      ],
      'Add member',
      async (data) => {
        await api('/api/team', 'POST', { email: entry(data, 'email'), role: data.get('role') });
        await view.refresh();
      },
    );
  };
  return el(
    'div',
    'screen',
    heading('Team', button('Add member', add, 'primary')),
    grid(
      'Members',
      rows,
      [
        { title: 'Name', value: (item) => item.name },
        { title: 'Email', value: (item) => item.email },
        { title: 'Role', value: (item) => item.role },
        {
          title: '',
          render: (item) =>
            item.role !== 'owner'
              ? button('Remove', () => {
                  edit(
                    'Remove member',
                    [hint(item.name + ' will lose access to this workspace.')],
                    'Remove member',
                    async () => {
                      await api('/api/team/' + item.user_id, 'DELETE');
                      await view.refresh();
                    },
                  );
                })
              : '',
        },
      ],
      blank('No members found.'),
    ),
  );
}

export async function audit() {
  const rows = await api<Activity[]>('/api/audit');
  return el(
    'div',
    'screen',
    heading('Activity'),
    grid(
      'Activity',
      rows,
      [
        {
          title: 'Time',
          value: (item) => item.created_at,
          render: (item) => stamp(item.created_at, true),
        },
        {
          title: 'Action',
          value: (item) => item.action,
          render: (item) => item.action.replace(/[._]/g, ' '),
        },
        { title: 'Record ID', value: (item) => item.entity_id },
      ],
      blank('Changes to your workspace will appear here.'),
    ),
  );
}

async function redirect(path: string, body: Record<string, string> = {}) {
  const result = await api<{ url: string }>('/api/billing/' + path, 'POST', body);
  const target = new URL(result.url);
  const development =
    target.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(target.hostname);
  if (target.protocol !== 'https:' && !development) {
    throw new Error('Checkout needs a secure connection. Contact your administrator.');
  }
  location.assign(target);
}

export function billing(view: View) {
  const value = view.billing;
  const owner = view.user.role === 'owner';
  const plan = value.plans.find((item) => item.id === value.plan);
  const active = value.expires_at && new Date(value.expires_at) > new Date();
  const selection = value.plans.find((item) => item.id === view.requestedPlan);
  const ordered = selection
    ? [selection, ...value.plans.filter((item) => item.id !== selection.id)]
    : value.plans;
  const choices = value.providers.filter(
    (provider): provider is Provider =>
      (provider === 'stripe' || provider === 'turmite') && (!active || value.provider === provider),
  );
  return el(
    'div',
    'screen',
    heading(
      'Billing',
      owner && value.portal && button('Manage subscription', () => redirect('portal')),
    ),
    value.plan && active && value.expires_at
      ? rowLabel(plan?.name ?? value.plan, 'Paid through ' + stamp(value.expires_at) + '.')
      : view.checkoutReturn
        ? el(
            'div',
            'spread',
            hint('Payment confirmation has not arrived. Check the status before you pay again.'),
            button('Check status', view.refresh),
          )
        : hint('This workspace has no active subscription.'),
    !owner && hint('The workspace owner can manage billing.'),
    !choices.length &&
      owner &&
      !active &&
      !value.portal &&
      hint('Checkout is unavailable. Contact support.'),
    ...ordered.map((item) =>
      el(
        'section',
        'panel spread',
        rowLabel(
          selection === item && !active ? item.name + ' (selected)' : item.name,
          item.max_programs
            ? String(item.max_programs) + (item.max_programs === 1 ? ' program' : ' programs')
            : 'Unlimited programs',
        ),
        owner &&
          el(
            'div',
            'actions',
            ...choices.map((provider) => {
              const label = provider === 'stripe' ? 'Subscribe' : 'Prepay';
              const duration =
                provider === 'stripe'
                  ? item.days === 30
                    ? 'month'
                    : String(item.days / 30) + ' months'
                  : String(item.days) + ' days';
              return provider === 'stripe' && value.portal && active
                ? null
                : button(
                    label +
                      ' with ' +
                      providers[provider] +
                      ' · ' +
                      money(item.amount, 'USD') +
                      ' / ' +
                      duration,
                    () => redirect('checkout', { provider, plan: item.id }),
                  );
            }),
          ),
      ),
    ),
  );
}
