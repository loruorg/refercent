import { spawnSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { Resvg } from '@resvg/resvg-js';
import { load } from 'cheerio';
import Turndown from 'turndown';
import { plans } from '../src/facts/plans.ts';

const site = new URL(process.env.SITE_URL || 'http://localhost:8080');

const read = (file) => readFileSync(file, 'utf8');
const save = (file, data) => writeFileSync('dist/' + file, data);
const pages = new Map();
for (const file of readdirSync('dist', { recursive: true }).sort()) {
  if (!file.endsWith('.html')) continue;
  const path = file === 'index.html' ? '/' : '/' + file.slice(0, -5).replaceAll('\\', '/');
  const $ = load(read('dist/' + file));
  if (
    /^\/(app|partners|404)(\/|$)/.test(path) ||
    /noindex/i.test($('meta[name="robots"]').attr('content') || '')
  )
    continue;
  const name = path === '/' ? 'index' : path.slice(1);
  pages.set(path, {
    $,
    name,
    url: new URL(path, site).href,
    md: new URL('/' + name + '.md', site).href,
    title: $('main h1').text().trim(),
    description: $('meta[name="description"]').attr('content'),
  });
}

function modified(name) {
  const sources = ['src/pages/' + name + '.astro', 'src/pages/' + name + '.md'];
  const group = name.split('/')[0];
  if (['vs', 'alternatives', 'best-affiliate-software'].includes(group)) {
    sources.push(
      'src/pages/' + group + '/[vendor].astro',
      'src/facts/competitors.ts',
      'src/components/Comparison.astro',
      'src/facts/plans.ts',
    );
  }
  if (['index', 'pricing', 'about'].includes(name)) sources.push('src/facts/plans.ts');
  // An archive can have no Git history. A build timestamp would misdate the content.
  const result = spawnSync(
    'git',
    ['--literal-pathspecs', 'log', '-1', '--format=%cI', '--', ...sources],
    { encoding: 'utf8' },
  );
  const date = result.stdout?.trim();
  return date ? `<lastmod>${date}</lastmod>` : '';
}

const convert = new Turndown({
  headingStyle: 'atx',
  codeBlockStyle: 'fenced',
  bulletListMarker: '-',
});
convert.addRule('table', {
  filter: 'table',
  replacement(_, table) {
    const rows = Array.from(table.querySelectorAll('tr')).map((row) =>
      Array.from(row.querySelectorAll('th,td')).map((cell) =>
        convert.turndown(cell.innerHTML).replaceAll('|', '\\|').replace(/\s+/g, ' '),
      ),
    );
    const columns = rows[0].length;
    // Keep the first value in a label and value table out of the header.
    if (table.querySelector('tr').querySelector('td')) {
      rows.unshift(Array(columns).fill(''));
    }
    rows.splice(1, 0, Array(columns).fill('---'));
    return '\n\n' + rows.map((cells) => '| ' + cells.join(' | ') + ' |').join('\n') + '\n\n';
  },
});
function markdown({ $, url, title }) {
  const main = $('main');
  if (!title || main.find('h1').length !== 1) throw new Error('Check the main heading on ' + url);
  main
    .find(
      'script,style,svg,nav,form,noscript,button,[aria-hidden="true"],[data-no-copy],img[alt=""]',
    )
    .remove();
  main
    .find('.calculator')
    .replaceWith(
      `<p>For a ${$('#amount').text()} order at ${$('#percent').text()}, the partner earns ${$('#commission').text()}.</p>`,
    );
  main.find('summary').each((_, node) => $(node).replaceWith($('<h3>').text($(node).text())));
  main.find('[href],[src]').each((_, node) => {
    const attr = node.attribs.href ? 'href' : 'src';
    const link = new URL(node.attribs[attr], url);
    const target = link.origin === site.origin && pages.get(link.pathname);
    $(node).attr(attr, target ? target.md : link.href);
  });
  const output = convert.turndown(main.html()) + '\n';
  if (Buffer.byteLength(output) > 50000) throw new Error('Split the page at ' + url);
  return output;
}

const locations = [];
const links = [];
for (const page of pages.values()) {
  save(page.name + '.md', markdown(page));
  locations.push(
    `  <url><loc>${page.url.replaceAll('&', '&amp;')}</loc>${modified(page.name)}</url>`,
  );
  links.push(`- [${page.title}](${page.md}) ${page.description}`);
}
save(
  'sitemap.xml',
  `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${locations.join('\n')}
</urlset>
`,
);
save(
  'robots.txt',
  `User-agent: *
Allow: /
Disallow: /app
Disallow: /partners
Disallow: /404
Disallow: /programs?
Disallow: /api/
Disallow: /r/
Disallow: /webhooks/
Disallow: /billing/

Sitemap: ${new URL('/sitemap.xml', site)}
Sitemap: ${new URL('/programs/sitemap.xml', site)}
`,
);

save(
  'llms.txt',
  `# Refercent

> Refercent is open source affiliate software for businesses that take payments through Stripe or Turmite.

You can run Refercent on your own server. The hosted service charges by active program count.

## Hosted plans

${plans.map(({ name, price, programs }) => `- ${name} costs $${price} per month for ${programs} active ${programs === 1 ? 'program' : 'programs'}.`).join('\n')}

## Pages

${links.join('\n')}
`,
);

const css = read('src/styles/global.css');
const color = (token) => css.match(new RegExp('--' + token + ':\\s*(#[a-f0-9]+)', 'i'))[1];
const artwork = (name) => read('dist/' + name + '.svg').replace(/<style>[\s\S]*?<\/style>/g, '');
const card = `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630">
  <rect width="1200" height="630" fill="${color('surface')}"/>
  <g transform="translate(66 76) scale(.58)">${artwork('mark')}</g>
  <g transform="translate(570 73)">${artwork('hero')}</g>
  <g font-family="Bricolage Grotesque, Arial, DejaVu Sans, sans-serif" font-weight="700" fill="${color('text')}">
    <text x="140" y="119" font-size="42">Refercent</text>
    <text x="64" y="281" font-size="68">Open source</text>
    <text x="64" y="365" font-size="68">affiliate</text>
    <text x="64" y="449" font-size="68">software</text>
    <text x="68" y="530" font-size="34" fill="${color('accent')}">For Stripe and Turmite</text>
  </g>
</svg>`;
save('share.png', new Resvg(card).render().asPng());
