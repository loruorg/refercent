import { readdirSync, readFileSync } from 'node:fs';
import { load } from 'cheerio';

const site = new URL(process.env.SITE_URL);
const file = readdirSync('public').find((name) => /^[a-f0-9]{32}\.txt$/.test(name));
if (!file) throw new Error('Add a public IndexNow verification file.');
const key = readFileSync('public/' + file, 'utf8').trim();
const sitemap = load(readFileSync('dist/sitemap.xml', 'utf8'), { xml: true });
const urlList = sitemap('loc')
  .toArray()
  .map((element) => sitemap(element).text());
if (!urlList.length || urlList.some((url) => new URL(url).origin !== site.origin)) {
  throw new Error('Check the sitemap origin before you submit it.');
}
const proof = await fetch(new URL('/' + file, site));
if (!proof.ok || (await proof.text()).trim() !== key) {
  throw new Error('Check the public IndexNow file on the site.');
}
const response = await fetch('https://api.indexnow.org/indexnow', {
  method: 'POST',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ host: site.hostname, key, urlList }),
});
if (!response.ok) throw new Error('Check the IndexNow response code ' + response.status);
console.log('Submitted ' + urlList.length + ' public pages.');
