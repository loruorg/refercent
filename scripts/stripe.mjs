import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { parseArgs } from 'node:util';
import { plans } from '../web/src/facts/plans.ts';

const usage = `node scripts/stripe.mjs --account acct_ID --mode test --site https://example.org [--api https://api.example.org] [--catalog-only] [--apply -- COMMAND ARG...]

Use Node 24 or later. Set STRIPE_API_KEY in the environment. The setup key must
read the account and manage products, prices and webhook endpoints.
Use --mode live for a live account. Omit --apply to check without changes.
Use --catalog-only to skip webhook setup.
For a new webhook, specify a secret manager command after --. It must read
STRIPE_WEBHOOK_SECRET from standard input. The command receives no API key.
Use the returned plans array for BILLING_PLANS. Keep test and live settings separate.`;

const events = [
  'invoice.paid',
  'invoice_payment.paid',
  'customer.subscription.deleted',
  'charge.refunded',
  'checkout.session.completed',
  'checkout.session.expired',
];

class SetupError extends Error {}

function check(condition, message) {
  if (!condition) throw new SetupError(message);
}

function origin(input) {
  const url = URL.parse(input);
  check(
    url?.protocol === 'https:' && (input === url.origin || input === url.origin + '/'),
    'Use an HTTPS origin without credentials, a path, or a query.',
  );
  return url;
}

function saveSecret(command, secret) {
  check(/^whsec_[a-zA-Z0-9]+$/.test(secret), 'Retrieve the signing secret from Stripe.');
  const [file, ...args] = command;
  const child = spawnSync(file, args, {
    input: secret,
    stdio: ['pipe', 'ignore', 'ignore'],
    env: { PATH: process.env.PATH, HOME: process.env.HOME },
    timeout: 30000,
  });
  check(
    child.status === 0,
    'The secret manager failed. Save the signing secret from Stripe before you enable billing.',
  );
}

function client(key) {
  return async (path, data) => {
    const headers = { Authorization: `Bearer ${key}` };
    const body = data && new URLSearchParams(data);
    if (body) {
      headers['Idempotency-Key'] = createHash('sha256')
        .update(path + '?' + body)
        .digest('hex');
    }
    const response = await fetch('https://api.stripe.com/v1/' + path, {
      method: body ? 'POST' : 'GET',
      headers,
      body,
      signal: AbortSignal.timeout(20000),
      redirect: 'error',
    });
    check(
      response.ok,
      `Stripe returned HTTP ${response.status}. Check the key and its permissions.`,
    );
    return response.json();
  };
}

async function list(request, path) {
  const entries = [];
  let cursor = '';
  for (;;) {
    const page = await request(path + cursor);
    entries.push(...page.data);
    if (!page.has_more) return entries;
    const next = '&starting_after=' + encodeURIComponent(page.data.at(-1)?.id);
    check(
      page.data.length && cursor !== next,
      'Stripe returned an invalid page. Check the catalog.',
    );
    cursor = next;
  }
}

function verifyProduct(product, plan, descriptor, live) {
  const price = product.default_price;
  check(
    product.active &&
      product.livemode === live &&
      product.name === 'Refercent ' + plan.name &&
      product.statement_descriptor === descriptor &&
      product.metadata?.max_programs === String(plan.programs) &&
      price?.active &&
      price.livemode === live &&
      price.currency === 'usd' &&
      price.unit_amount === plan.price * 100 &&
      price.recurring?.interval === 'month' &&
      price.recurring.interval_count === 1 &&
      price.recurring.usage_type === 'licensed' &&
      price.product === product.id &&
      /^price_[a-zA-Z0-9]+$/.test(price.id),
    `Check the Stripe product and default monthly price for ${plan.name}. The settings differ.`,
  );
}

function verifyEndpoint(endpoint, url, live) {
  check(
    endpoint.url === url &&
      endpoint.status === 'enabled' &&
      endpoint.livemode === live &&
      !endpoint.application &&
      endpoint.enabled_events?.length === events.length &&
      events.every((event) => endpoint.enabled_events.includes(event)),
    'Check the existing Stripe webhook URL, status, and event selection.',
  );
}

export async function provision(args, key, store = saveSecret) {
  const delimiter = args.indexOf('--');
  const command = delimiter === -1 ? [] : args.slice(delimiter + 1);
  const { values } = parseArgs({
    args: delimiter === -1 ? args : args.slice(0, delimiter),
    options: {
      account: { type: 'string' },
      mode: { type: 'string' },
      site: { type: 'string' },
      api: { type: 'string' },
      apply: { type: 'boolean' },
      'catalog-only': { type: 'boolean' },
    },
  });
  const live = values.mode === 'live';
  check(
    (live || values.mode === 'test') &&
      /^(sk|rk)_(live|test)_/.test(key) &&
      key.split('_')[1] === values.mode,
    'Set STRIPE_API_KEY and specify the matching --mode.',
  );
  check(/^acct_[a-zA-Z0-9]+$/.test(values.account), 'Specify the Stripe account with --account.');
  const site = origin(values.site);
  const api = origin(values.api ?? values.site);
  const descriptor = site.hostname.toUpperCase();
  check(
    descriptor.length <= 22 && /[A-Z]/.test(descriptor),
    'Use a site domain with a letter and at most 22 characters.',
  );
  const url = api.origin + '/billing/stripe';
  const request = client(key);
  const account = await request('account');
  check(
    account.id === values.account,
    'The key belongs to a different Stripe account. Check --account.',
  );
  const withWebhook = !values['catalog-only'];
  const [catalog, endpoints] = await Promise.all([
    list(request, 'products?limit=100&expand[]=data.default_price'),
    withWebhook ? list(request, 'webhook_endpoints?limit=100') : [],
  ]);
  const matches = endpoints.filter((endpoint) => endpoint.url === url);
  check(matches.length <= 1, 'Remove duplicate Stripe webhook endpoints for this URL.');
  let endpoint = matches[0];
  if (endpoint) verifyEndpoint(endpoint, url, live);
  else if (withWebhook)
    check(!values.apply || command.length, 'Specify a secret manager command after --.');

  // Check every existing plan before creating a missing product.
  const items = plans.map((plan) => {
    const id = 'refercent_' + plan.id;
    const name = 'Refercent ' + plan.name;
    const found = catalog.filter((product) => product.id === id || product.name === name);
    check(
      found.length === 0 || (found.length === 1 && found[0].id === id),
      `Resolve the duplicate or unmanaged product for ${plan.name} in Stripe.`,
    );
    if (found[0]) verifyProduct(found[0], plan, descriptor, live);
    return { id, name, plan, product: found[0] };
  });
  if (values.apply) {
    for (const item of items) {
      if (item.product) continue;
      const { id, name, plan } = item;
      item.product = await request('products', {
        id,
        name,
        statement_descriptor: descriptor,
        url: site.origin + '/pricing',
        'metadata[max_programs]': String(plan.programs),
        'default_price_data[currency]': 'usd',
        'default_price_data[unit_amount]': String(plan.price * 100),
        'default_price_data[recurring][interval]': 'month',
        'expand[]': 'default_price',
      });
      verifyProduct(item.product, plan, descriptor, live);
    }
    if (withWebhook && !endpoint) {
      endpoint = await request('webhook_endpoints', [
        ['url', url],
        ...events.map((event) => ['enabled_events[]', event]),
      ]);
      verifyEndpoint(endpoint, url, live);
      store(command, endpoint.secret);
    }
  }
  return {
    mode: values.mode,
    dry_run: !values.apply,
    charges_enabled: account.charges_enabled,
    webhook: endpoint?.id ?? null,
    plans: items.map(({ plan, product }) => ({
      id: plan.id,
      name: plan.name,
      amount: plan.price * 100,
      days: 30,
      max_programs: plan.programs,
      stripe_price: product?.default_price.id ?? null,
    })),
  };
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  try {
    if (args.includes('--help')) console.log(usage);
    else console.log(JSON.stringify(await provision(args, process.env.STRIPE_API_KEY)));
  } catch (error) {
    console.error(
      error instanceof SetupError
        ? error.message
        : 'Stripe setup failed. Check the network and run with --help.',
    );
    process.exitCode = 1;
  }
}
