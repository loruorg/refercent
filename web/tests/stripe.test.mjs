import assert from 'node:assert/strict';
import { test } from 'node:test';
import { provision } from '../../scripts/stripe.mjs';
import { plans } from '../src/facts/plans.ts';

const args = ['--mode', 'test', '--account', 'acct_demo', '--site', 'https://example.org'];
const apply = [...args, '--apply', '--', 'secret-manager'];
const key = ['rk', 'test', 'mock'].join('_');
const signing = ['whsec', 'mock'].join('_');

function stripe(t) {
  const products = [];
  const hooks = [];
  const writes = new Set();
  t.mock.method(globalThis, 'fetch', async (input, { headers, body, method, redirect }) => {
    const url = new URL(input);
    assert.equal(url.origin, 'https://api.stripe.com');
    assert.equal(headers.Authorization, 'Bearer ' + key);
    assert.equal(redirect, 'error');
    if (method === 'GET') {
      if (url.pathname === '/v1/account')
        return Response.json({ id: 'acct_demo', charges_enabled: false });
      const list = url.pathname === '/v1/products' ? products : hooks;
      const cursor = url.searchParams.get('starting_after');
      const start = cursor ? list.findIndex((item) => item.id === cursor) + 1 : 0;
      return Response.json({
        data: list.slice(start, start + 1),
        has_more: start + 1 < list.length,
      });
    }
    assert.equal(method, 'POST');
    const operation = headers['Idempotency-Key'];
    assert.ok(operation && !writes.has(operation));
    writes.add(operation);
    if (url.pathname === '/v1/products') {
      const product = {
        id: body.get('id'),
        name: body.get('name'),
        active: true,
        livemode: false,
        statement_descriptor: body.get('statement_descriptor'),
        metadata: { max_programs: body.get('metadata[max_programs]') },
        default_price: {
          id: 'price_' + writes.size,
          product: body.get('id'),
          currency: body.get('default_price_data[currency]'),
          unit_amount: Number(body.get('default_price_data[unit_amount]')),
          recurring: {
            interval: body.get('default_price_data[recurring][interval]'),
            interval_count: 1,
            usage_type: 'licensed',
          },
          active: true,
          livemode: false,
        },
      };
      products.push(product);
      return Response.json(product);
    }
    assert.equal(url.pathname, '/v1/webhook_endpoints');
    const hook = {
      id: 'we_mock',
      url: body.get('url'),
      enabled_events: body.getAll('enabled_events[]'),
      status: 'enabled',
      livemode: false,
    };
    hooks.push(hook);
    return Response.json({ ...hook, secret: signing });
  });
  return { products, hooks, writes };
}

test('Stripe setup refuses the wrong account or mode and needs an explicit write command', async (t) => {
  const { writes } = stripe(t);
  await assert.rejects(provision(args, undefined), /STRIPE_API_KEY/);
  await assert.rejects(provision(args.with(1, 'live'), key), /matching/);
  await assert.rejects(provision(args.with(3, 'acct_other'), key), /different Stripe account/);
  await assert.rejects(provision(args.with(5, 'http://example.org'), key), /HTTPS/);
  await assert.rejects(provision([...args, '--apply'], key), /secret manager/);
  const preview = await provision(args, key);
  assert.equal(preview.dry_run, true);
  assert.equal(preview.webhook, null);
  assert.equal(writes.size, 0);
});

test('Stripe setup saves one secret, reuses all pages, and fails on price or webhook drift', async (t) => {
  const { products, hooks, writes } = stripe(t);
  let saves = 0;
  const save = (command, secret) => {
    assert.deepEqual(command, ['secret-manager']);
    assert.equal(secret, signing);
    saves++;
  };
  const result = await provision(apply, key, save);
  assert.equal(result.webhook, 'we_mock');
  assert.equal(hooks[0].url, 'https://example.org/billing/stripe');
  assert.equal(hooks[0].enabled_events.length, 6);
  assert.deepEqual(
    result.plans,
    plans.map((plan, i) => ({
      id: plan.id,
      name: plan.name,
      amount: plan.price * 100,
      days: 30,
      max_programs: plan.programs,
      stripe_price: 'price_' + (i + 1),
    })),
  );
  for (const secret of [key, signing]) assert.ok(!JSON.stringify(result).includes(secret));
  assert.deepEqual(await provision(apply, key, save), result);
  assert.equal(saves, 1);
  assert.equal(products[0].statement_descriptor, 'EXAMPLE.ORG');
  products.shift();
  products.at(-1).default_price.unit_amount++;
  await assert.rejects(provision(apply, key, save), /settings differ/);
  hooks[0].status = 'disabled';
  await assert.rejects(provision(apply, key, save), /existing Stripe webhook/);
  assert.equal(writes.size, plans.length + 1);
});

test('Stripe error bodies never reach the terminal', async (t) => {
  t.mock.method(globalThis, 'fetch', async () => new Response(key, { status: 403 }));
  await assert.rejects(provision(args, key), (error) => {
    assert.match(error.message, /HTTP 403/);
    return !error.message.includes(key);
  });
});

test('A sandbox catalog can be created without sending events to the live service', async (t) => {
  const { hooks, writes } = stripe(t);
  const result = await provision([...args, '--apply', '--catalog-only'], key);
  assert.ok(result.plans.every((plan) => plan.stripe_price));
  assert.equal(result.webhook, null);
  assert.equal(hooks.length, 0);
  assert.equal(writes.size, plans.length);
});
