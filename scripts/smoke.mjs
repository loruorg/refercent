import assert from 'node:assert/strict';

const site = new URL(process.argv[2] ?? 'http://localhost:8080').origin;
const api = new URL(process.argv[3] ?? site).origin;
const request = (path, options = {}) =>
  fetch(new URL(path, api), { redirect: 'error', signal: AbortSignal.timeout(10000), ...options });

const [health, preflight, anonymous] = await Promise.all([
  request('/health'),
  request('/api/login', {
    method: 'OPTIONS',
    headers: {
      Origin: site,
      'Access-Control-Request-Method': 'POST',
      'Access-Control-Request-Headers': 'content-type',
    },
  }),
  request('/api/me', { headers: { Origin: site } }),
]);
assert.equal(health.status, 200, 'Check API and database connectivity.');
assert.equal((await health.json()).status, 'ok');
assert.ok(preflight.ok, 'Check the login route and the proxy OPTIONS policy.');
assert.equal(anonymous.status, 401, 'Account data must require a session.');
for (const response of [preflight, anonymous]) {
  assert.equal(response.headers.get('access-control-allow-origin'), site, 'Check SITE_URL.');
  assert.equal(response.headers.get('access-control-allow-credentials'), 'true');
}
assert.match(preflight.headers.get('access-control-allow-methods') ?? '', /\bPOST\b/);
assert.match(preflight.headers.get('access-control-allow-headers') ?? '', /\bcontent-type\b/i);
console.log('Database, browser sign-in policy and session checks passed.');
