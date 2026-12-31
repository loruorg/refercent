import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createInterface } from 'node:readline';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { randomUUID } from 'node:crypto';

const cli = fileURLToPath(new URL('refercent.mjs', import.meta.url));
const key = randomUUID();
const id = randomUUID();

async function fixture(t) {
  const requests = [];
  const server = createServer((req, res) => {
    requests.push(req.url);
    assert.equal(req.method, 'GET');
    assert.equal(req.headers.authorization, 'Bearer ' + key);
    res.setHeader('content-type', 'application/json');
    if (req.url.endsWith('q=redirect')) {
      res.writeHead(302, { Location: '/unexpected' }).end();
    } else if (req.url.endsWith('q=error')) {
      res.writeHead(401).end(JSON.stringify({ error: key }));
    } else if (req.url.startsWith('/api/report')) {
      res.end('{"totals":{"revenue":9007199254740993}}');
    } else if (req.url === '/api/conversions/' + id) {
      res.end(JSON.stringify({ id, attribution: { source: 'coupon' }, entries: [{ delta: 100 }] }));
    } else {
      res.end(JSON.stringify([{ id, email: 'test@example.org', notes: 'private', name: key }]));
    }
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => server.close());
  return { requests, env: { API_URL: 'http://127.0.0.1:' + server.address().port, REFERCENT_API_KEY: key } };
}

async function run(env, ...args) {
  const child = spawn(process.execPath, [cli, ...args], { env });
  let output = '';
  let error = '';
  child.stdout.on('data', data => { output += data; });
  child.stderr.on('data', data => { error += data; });
  const [status] = await once(child, 'close');
  assert.ok(!output.includes(key) && !error.includes(key));
  return { output, error, status };
}

test('documented commands use the same read-only API and preserve integer totals', async t => {
  const { env, requests } = await fixture(t);
  const guide = await readFile(new URL('README.md', import.meta.url), 'utf8');
  assert.equal((await run({}, 'instructions')).output, guide);
  const commands = [...guide.matchAll(/^node tools\/refercent\.mjs (.+)$/gm)];
  assert.equal(commands.length, 6);
  for (const [, args] of commands) {
    const { status, output, error } = await run(env, ...args.split(' '));
    assert.equal(status, 0, error);
    const data = JSON.parse(output);
    if (args.startsWith('report')) assert.equal(data.totals.revenue, '9007199254740993');
    if (args === 'partners') assert.deepEqual(data, [{ id, name: '[redacted]' }]);
  }
  assert.deepEqual(requests, [
    '/api/programs', '/api/programs', '/api/partners', '/api/report?days=30&currency=USD',
    '/api/balances?limit=25', '/api/conversions?q=sample-1',
  ]);
  const result = await run(env, 'sale', '--id', id);
  assert.equal(JSON.parse(result.output).attribution.source, 'coupon');
  await run(env, 'sales', '--q', 'ref#1&offset=100');
  assert.equal(requests.at(-1), '/api/conversions?q=ref%231%26offset%3D100');
});

test('invalid origins, fields, redirects and response errors cannot expose the key', async t => {
  const { requests, env } = await fixture(t);
  for (const suffix of ['/api', '/..', '?url=test', '#', '@elsewhere.invalid']) {
    assert.equal((await run({ ...env, API_URL: env.API_URL + suffix }, 'programs')).status, 1);
  }
  for (const args of [['report', '--days', '0'], ['partners', '--url', key],
    ['sale','--id','../keys'], ['balances','--limit','1','--limit','2']]) {
    assert.equal((await run(env, ...args)).status, 1);
  }
  assert.equal((await run({ API_URL: env.API_URL }, 'check')).status, 1);
  assert.equal(requests.length, 0);
  for (const q of ['redirect', 'error']) {
    const result = await run(env, 'sales', '--q', q);
    assert.equal(result.status, 1);
    assert.equal(result.output, '');
  }
  assert.deepEqual(requests, ['/api/conversions?q=redirect', '/api/conversions?q=error']);
});

test('stdio replies before EOF and supports both MCP handshakes and stateless calls', {timeout:10000}, async t => {
  const { requests, env } = await fixture(t);
  const child = spawn(process.execPath, [cli, 'mcp'], { env });
  t.after(() => child.stdin.end());
  const exit = once(child, 'close');
  let stderr = '';
  child.stderr.on('data', chunk => { stderr += chunk; });
  const replies = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let number = 0;
  async function request(method, params) {
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: ++number, method, params }) + '\n');
    const { value } = await replies.next();
    assert.ok(!value.includes(key));
    const response = JSON.parse(value);
    assert.equal(response.id, number);
    return response;
  }
  const init = await request('initialize', { protocolVersion: '2025-11-25' });
  assert.equal(init.result.protocolVersion, '2025-11-25');
  child.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
  const list = await request('tools/list', {});
  assert.equal(list.result.tools.length, 6);
  assert.ok(list.result.tools.every(tool => tool.annotations.readOnlyHint));
  const _meta = { 'io.modelcontextprotocol/protocolVersion': '2026-07-28',
    'io.modelcontextprotocol/clientCapabilities': {} };
  assert.equal((await request('server/discover', { _meta })).result.resultType, 'complete');
  const invalid = await request('tools/call', { name: 'sale', arguments: { id, api_url: key } });
  assert.equal(invalid.error.code, -32602);
  assert.equal(requests.length, 0);
  const result = await request('tools/call', { _meta, name: 'sale', arguments: { id } });
  assert.equal(JSON.parse(result.result.content[0].text).entries[0].delta, 100);
  assert.deepEqual(requests, ['/api/conversions/' + id]);
  child.stdin.end();
  assert.equal((await exit)[0], 0);
  assert.equal(stderr, '');
});
