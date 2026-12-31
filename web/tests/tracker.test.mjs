import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
const source = readFileSync('public/track.js', 'utf8');
const click = '12345678-1111-7777-8888-111111111111';
const visitor = 'abcd1234-2222-7777-8888-222222222222';
function page(search, cookie = '', fetch) {
  const events = [];
  const window = { dispatchEvent: (e) => events.push(e) };
  const document = {
    cookie,
    currentScript: {
      src: 'https://site.example.org/track.js',
      dataset: { api: 'https://api.example.org' },
    },
  };
  const location = { search, protocol: 'https:' };
  class CustomEvent {
    constructor(type, { detail }) {
      this.type = type;
      this.detail = detail;
    }
  }
  runInNewContext(source, { fetch, location, window, document, URL, URLSearchParams, CustomEvent });
  return { events, document, window };
}
test('A redirected visit survives a second page without extending the attribution period', () => {
  const first = page('?ref=river&rc_click=' + click + '&rc_visitor=' + visitor + '&rc_days=14');
  assert.equal(first.window.Refercent.clickId, click);
  assert.match(first.document.cookie, /Max-Age=1209600; SameSite=Lax; Secure/);
  const next = page('', first.document.cookie.split(';')[0]);
  assert.equal(next.events.length, 1);
  assert.equal(next.events[0].type, 'refercent:ready');
  assert.equal(next.events[0].detail.code, 'river');
  assert.doesNotMatch(next.document.cookie, /Max-Age/);
});
test('A query sends anonymous tracking data once and saves the click', async () => {
  const requests = [];
  const result = page('?via=tide&sub_id=inbox', '', async (url, opts) => {
    requests.push([url, opts]);
    return {
      ok: true,
      json: async () => ({ code: 'tide', visitor_id: visitor, click_id: click, cookie_days: 30 }),
    };
  });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(requests.length, 1);
  assert.equal(requests[0][0], 'https://api.example.org/api/track');
  assert.equal(requests[0][1].credentials, 'omit');
  assert.deepEqual(JSON.parse(requests[0][1].body), { code: 'tide', sub_id: 'inbox' });
  assert.equal(result.window.Refercent.clickId, click);
});
test('Bad cookies and failed tracking requests do not interrupt checkout', async () => {
  const result = page('?ref=bad', 'rc_ref=%', async () => {
    throw new Error('offline');
  });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(result.window.Refercent.clickId, null);
});
