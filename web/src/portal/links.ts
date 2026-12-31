import { el, link } from '../app/ui';
import { apiBase } from '../lib/api';
import { play } from '../lib/sound';
import { action, externalLink, feedback } from './shared';
import type { PartnerTerms } from './shared';

export interface Resource {
  title: string;
  url: string;
  description: string;
}

export function referral(code: string, channel: string, path: string, origin: string) {
  const url = new URL('/r/' + encodeURIComponent(code), origin);
  if (!/^[A-Za-z0-9._-]{0,100}$/.test(channel)) {
    throw new Error('Use up to 100 letters, digits, dots, hyphens or underscores for the channel.');
  }
  if (
    path &&
    (!path.startsWith('/') ||
      path.startsWith('//') ||
      path.includes('\\') ||
      [...path].some((c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127) ||
      new TextEncoder().encode(path).length > 2048)
  ) {
    throw new Error('Enter a page path on the program website, such as /pricing.');
  }
  if (channel) url.searchParams.set('sub_id', channel);
  if (path) url.searchParams.set('path', path);
  return url.href;
}

export function linkBuilder(partner: PartnerTerms) {
  const channel = Object.assign(el('input', ''), {
    maxLength: 100,
    placeholder: 'newsletter',
    autocomplete: 'off',
  });
  const page = Object.assign(el('input', ''), {
    maxLength: 2048,
    placeholder: '/pricing',
    autocomplete: 'off',
  });
  const ref = Object.assign(el('input', ''), { readOnly: true, id: 'rc-link' });
  ref.addEventListener('focus', () => ref.select());
  const status = feedback();
  const qr = el('div', 'rc-row');
  const copy = action(
    'Copy link',
    async () => {
      try {
        await navigator.clipboard.writeText(ref.value);
        status.textContent = 'Link copied.';
        play('copy');
      } catch {
        ref.focus();
        ref.select();
        status.textContent = 'Copy the selected link.';
      }
    },
    'button',
  );
  const show = action('Get QR code', async () => {
    const url = ref.value;
    try {
      const { toDataURL } = await import('qrcode');
      const image = await toDataURL(url, { width: 512 });
      if (url !== ref.value) return;
      const code = Object.assign(el('img', 'rc-qr'), {
        src: image,
        alt: 'QR code for your referral link',
        width: 152,
        height: 152,
      });
      const save = link('Download PNG', image, 'button secondary');
      save.download = 'referral-' + partner.code + '.png';
      qr.replaceChildren(code, save);
      status.textContent = '';
      play('open');
    } catch {
      status.textContent = 'The QR code could not load. Shorten the link or try again.';
    }
  });
  function refresh() {
    qr.replaceChildren();
    status.textContent = '';
    try {
      ref.value = referral(
        partner.code,
        channel.value.trim(),
        page.value.trim(),
        apiBase || location.origin,
      );
    } catch (error) {
      ref.value = '';
      status.textContent = error instanceof Error ? error.message : 'Check your link.';
    }
    copy.disabled = show.disabled = !ref.value;
  }
  channel.addEventListener('input', refresh);
  page.addEventListener('input', refresh);
  refresh();
  const options = el(
    'details',
    'rc-custom',
    el('summary', '', 'Customize link'),
    el('div', 'rc-pair', el('label', '', 'Channel', channel), el('label', '', 'Page path', page)),
    el(
      'small',
      'rc-muted',
      'Add a channel to compare links. Leave the path blank for the default page.',
    ),
  );
  const outputLabel = el('label', '', 'Referral link');
  outputLabel.htmlFor = ref.id;
  return el(
    'section',
    'rc-stack rc-soft',
    outputLabel,
    el('div', 'rc-copy', ref, copy, show),
    status,
    qr,
    options,
    partner.coupon && el('p', '', 'Coupon code ', el('strong', '', partner.coupon)),
  );
}

export function resources(items: Resource[]) {
  return el(
    'section',
    'rc-section',
    el('h2', '', 'Resources'),
    ...items.map((item) =>
      el(
        'div',
        'rc-stack',
        externalLink(item.title, item.url),
        item.description && el('p', 'rc-pre', item.description),
      ),
    ),
  );
}
