import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import test from 'node:test';
import { load } from 'cheerio';
import { vendors } from '../src/facts/competitors.ts';
import { plans } from '../src/facts/plans.ts';

const files = new Set(
  readdirSync('dist', { recursive: true }).map((file) => '/' + file.replaceAll('\\', '/')),
);
const read = (path) => readFileSync('dist' + path, 'utf8');
const pages = new Map();
for (const file of files) {
  if (file.endsWith('.html')) {
    pages.set(file === '/index.html' ? '/' : file.slice(0, -5), load(read(file)));
  }
}
const privatePaths = new Set(['/app', '/partners', '/404']);
const publicPaths = [...pages.keys()].filter((path) => !privatePaths.has(path));
const site = new URL(pages.get('/')('link[rel="canonical"]').attr('href'));
const url = (path) => new URL(path, site).href;
const copy = (path) => (path === '/' ? '/index.md' : path + '.md');

test('the site includes every public page and comparison', () => {
  if (process.env.SITE_URL) assert.equal(site.origin, new URL(process.env.SITE_URL).origin);
  for (const path of [
    '/',
    '/docs',
    '/about',
    '/pricing',
    '/programs',
    '/terms',
    '/privacy',
    '/best-affiliate-software',
    ...vendors.flatMap((v) => ['/vs/' + v, '/alternatives/' + v]),
  ]) {
    assert.ok(pages.has(path), 'Missing page ' + path);
  }
  for (const path of privatePaths) {
    const $ = pages.get(path);
    assert.ok($, 'Missing page ' + path);
    assert.match($('meta[name="robots"]').attr('content'), /noindex/i, path);
    assert.ok(!files.has(copy(path)), path);
    assert.equal($('link[type="text/markdown"]').length, 0, path);
  }
});

test('the home and pricing pages show every monthly rate without JavaScript', () => {
  for (const path of ['/', '/pricing']) {
    const content = pages.get(path)('main').text().replace(/\s+/g, ' ');
    for (const { price, programs } of plans) {
      assert.ok(content.includes('$' + price), path);
      assert.ok(content.includes(programs + ' active program'), path);
    }
  }
});

test('public metadata and structured data describe the canonical page', () => {
  const titles = new Set();
  const descriptions = new Set();
  for (const path of publicPaths) {
    const $ = pages.get(path);
    const title = $('title').text().trim();
    const description = $('meta[name="description"]').attr('content');
    assert.equal($('main h1').length, 1, path);
    assert.equal($('title').length, 1, path);
    assert.ok(title && !titles.has(title), 'Missing or duplicate title on ' + path);
    assert.ok(
      description && !descriptions.has(description),
      'Missing or duplicate description on ' + path,
    );
    titles.add(title);
    descriptions.add(description);
    assert.equal($('link[rel="canonical"]').attr('href'), url(path), path);
    assert.equal(
      $('link[rel="alternate"][type="text/markdown"]').attr('href'),
      url(copy(path)),
      path,
    );
    assert.doesNotMatch($('meta[name="robots"]').attr('content') || '', /noindex/i, path);
    for (const [key, expected] of Object.entries({
      title,
      description,
      url: url(path),
      image: url('/share.png'),
    })) {
      assert.equal($('meta[property="og:' + key + '"]').attr('content'), expected, path);
    }
    const nodes = $('script[type="application/ld+json"]')
      .toArray()
      .flatMap((node) => {
        const schema = JSON.parse($(node).text());
        assert.equal(schema['@context'], 'https://schema.org', path);
        return schema['@graph'] || [schema];
      });
    const find = (type) => nodes.find((node) => node['@type'] === type);
    assert.ok(find('Organization') && find('WebSite'), path);
    if (path !== '/') assert.ok(find('BreadcrumbList'), path);
    if (['/', '/pricing'].includes(path)) {
      const app = find('SoftwareApplication');
      assert.equal(app.name, 'Refercent');
      if (site.hostname === 'refercent.com') {
        for (const plan of plans) {
          const offer = app.offers.find((item) => item.name === plan.name);
          assert.equal(Number(offer.price), plan.price);
          assert.equal(offer.priceCurrency, 'USD');
        }
      }
    }
    if (/^\/(vs|alternatives)\//.test(path)) {
      assert.ok(find('Article') && find('FAQPage').mainEntity.length >= 5, path);
      assert.ok($('table tbody tr').length, path);
    }
  }
});

test('local pages, assets, fragments and links resolve', () => {
  const reachable = new Set(['/']);
  for (const path of reachable) {
    const $ = pages.get(path);
    for (const node of $('a[href]').toArray()) {
      const link = new URL($(node).attr('href'), url(path));
      if (link.origin === site.origin && pages.has(link.pathname)) reachable.add(link.pathname);
    }
  }
  for (const [path, $] of pages) {
    if (!privatePaths.has(path)) assert.ok(reachable.has(path), 'No link to ' + path);
    for (const node of $('img').toArray()) {
      assert.ok($(node).is('[alt][width][height]'), 'Check image attributes on ' + path);
    }
    for (const node of $('a[href],link[href],img[src],script[src],form[action]').toArray()) {
      const target = node.attribs.href ?? node.attribs.src ?? node.attribs.action;
      const link = new URL(target, url(path));
      assert.ok(['https:', 'http:', 'mailto:', 'tel:'].includes(link.protocol), target);
      if (link.origin !== site.origin) continue;
      const dest = pages.get(link.pathname);
      assert.ok(dest || files.has(link.pathname), 'Missing ' + target + ' on ' + path);
      if (link.hash && dest && !privatePaths.has(link.pathname)) {
        const id = decodeURIComponent(link.hash.slice(1));
        assert.ok(
          dest('[id]')
            .toArray()
            .some((item) => item.attribs.id === id),
          'Missing ' + target + ' on ' + path,
        );
      }
    }
  }
});

test('the sitemap, crawler rules and IndexNow key match the build', () => {
  const xml = load(read('/sitemap.xml'), { xml: true });
  const listed = xml('urlset url loc')
    .toArray()
    .map((node) => xml(node).text())
    .sort();
  assert.deepEqual(listed, publicPaths.map(url).sort());
  for (const date of xml('lastmod').toArray())
    assert.ok(Number.isFinite(Date.parse(xml(date).text())));
  const robots = read('/robots.txt');
  assert.ok(robots.includes('Sitemap: ' + url('/sitemap.xml')));
  assert.match(robots, /^User-agent: \*$/m);
  assert.doesNotMatch(robots, /^Disallow:\s*\/$/m);
  for (const path of privatePaths) assert.ok(robots.includes('Disallow: ' + path));
  const key = readdirSync('public')
    .find((file) => /^[a-f0-9]{32}\.txt$/.test(file))
    .slice(0, -4);
  assert.equal(read('/' + key + '.txt').trim(), key);
  const image = readFileSync('dist/share.png');
  assert.equal(image.toString('ascii', 1, 4), 'PNG');
  assert.equal(image.readUInt32BE(16), 1200);
  assert.equal(image.readUInt32BE(20), 630);
});

test('Markdown copies include working links, plan facts and code examples', () => {
  const index = read('/llms.txt');
  assert.ok(Buffer.byteLength(index) <= 15000);
  const pricing = read('/pricing.md');
  for (const plan of plans) {
    assert.ok(index.includes(plan.name + ' costs $' + plan.price));
    assert.ok(pricing.includes(plan.name) && pricing.includes('$' + plan.price));
  }
  for (const path of publicPaths) {
    const text = read(copy(path));
    assert.ok(index.includes('(' + url(copy(path)) + ')'), path);
    assert.ok(Buffer.byteLength(text) <= 50000, path);
    assert.match(text, /^# .+/m, path);
    if (pages.get(path)('main table').length) assert.match(text, /^\| --- \|/m, path);
    for (const [, href] of text.matchAll(/\]\(([^)]+)\)/g)) {
      const link = new URL(href);
      if (link.origin !== site.origin || privatePaths.has(link.pathname)) continue;
      assert.ok(files.has(link.pathname), 'Missing ' + href + ' on ' + copy(path));
      if (link.pathname.endsWith('.md')) assert.equal(link.hash, '');
    }
  }
  for (const node of pages.get('/docs')('pre code').toArray()) {
    assert.ok(
      read('/docs.md').includes(pages.get('/docs')(node).text().trim()),
      'Check the code in docs.md',
    );
  }
});

test('The site policy can run every executable script without inline permission', () => {
  for (const [path, $] of pages) {
    assert.equal(
      $('script:not([src]):not([type="application/ld+json"]):not([type="application/json"])')
        .length,
      0,
      path,
    );
  }
});
