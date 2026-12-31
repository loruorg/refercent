import { play, type Sound } from '../lib/sound';

type Child = Node | string | number | null | false | undefined;

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  for (const child of children) {
    if (child != null && child !== false)
      node.append(typeof child === 'number' ? String(child) : child);
  }
  return node;
}

export function required<T extends HTMLElement = HTMLElement>(selector: string) {
  const node = document.querySelector<T>(selector);
  if (!node) throw new Error('Reload this page to restore the missing controls.');
  return node;
}

export function link(label: string, href: string, className = 'inline-link') {
  const node = el('a', className, label);
  node.href = href;
  return node;
}

export function message(error: unknown) {
  return error instanceof Error
    ? error.message
    : 'The request failed. Check your connection and try again.';
}

export function icon(path: string) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const shape = document.createElementNS(ns, 'path');
  shape.setAttribute('d', path);
  svg.append(shape);
  return svg;
}

let toastTimer: number;
type Tone = Extract<Sound, 'done' | 'coin' | 'error'>;
export function notify(text: string, tone: Tone = 'done') {
  const toast = required('#notice');
  const sign =
    tone === 'coin'
      ? Object.assign(el('img', ''), { src: '/coins/face-gold.webp', alt: '' })
      : icon(tone === 'error' ? 'M12 7v6m0 4v.01' : 'M5 12.5l4.5 4.5L19 7.5');
  toast.replaceChildren(sign, el('span', '', text));
  toast.classList.add('shown');
  play(tone);
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => toast.classList.remove('shown'), 5000);
}

type Action = () => void | Promise<void>;
export function button(label: string, action: Action, className = 'quiet') {
  const node = el('button', className, label);
  node.type = 'button';
  node.addEventListener('click', async () => {
    if (node.disabled) return;
    try {
      const result = action();
      if (result) {
        node.disabled = true;
        try {
          await result;
        } finally {
          node.disabled = false;
        }
      }
    } catch (error) {
      const current = node.closest('dialog')?.querySelector('[role="alert"]');
      if (current) {
        current.textContent = message(error);
        play('error');
      } else notify(message(error), 'error');
    }
  });
  return node;
}

export function copyText(title: string, value: string) {
  const input = el('textarea', 'sample');
  input.value = value;
  input.rows = Math.min(6, value.split('\n').length);
  input.readOnly = true;
  input.setAttribute('aria-label', title);
  input.addEventListener('focus', () => input.select());
  const copy = button('Copy', async () => {
    try {
      await navigator.clipboard.writeText(value);
      copy.textContent = 'Copied';
      play('copy');
      window.setTimeout(() => {
        copy.textContent = 'Copy';
      }, 1800);
    } catch {
      input.focus();
      input.select();
      copy.textContent = 'Copy selection manually';
    }
  });
  return el('div', 'copy', el('div', 'spread', title, copy), input);
}

export function heading(title: string, ...actions: Child[]) {
  return el('header', 'spread', el('h1', '', title), el('div', 'actions', ...actions));
}

export function section(title: string, ...content: Child[]) {
  return el('section', 'stack', el('h2', '', title), ...content);
}

export function hint(text: string) {
  return el('p', 'hint', text);
}

export function blank(text: string, action?: HTMLElement) {
  return el('div', 'empty', hint(text), action);
}

export function rowLabel(main: string, second?: string | null) {
  return el('div', 'identity', el('span', '', main), second && el('small', '', second));
}

export function facts(...rows: [string, Child][]) {
  return el(
    'dl',
    'facts',
    ...rows.map(([label, value]) => {
      if (value == null || value === false) return null;
      return el('div', '', el('dt', '', label), el('dd', '', value));
    }),
  );
}

// API values such as program.updated and payout_details.
export function words(text: string) {
  const plain = text.replace(/[._]/g, ' ');
  return plain.charAt(0).toUpperCase() + plain.slice(1);
}

export function status(text: string) {
  const node = el('span', 'state', words(text));
  node.dataset.value = text;
  return node;
}

export function stamp(value: string, time = false) {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return 'Unknown';
  const year = date.getFullYear() === new Date().getFullYear() ? undefined : 'numeric';
  return new Intl.DateTimeFormat('en-US', {
    month: 'short',
    day: 'numeric',
    year,
    ...(time ? { hour: 'numeric', minute: '2-digit' } : {}),
  }).format(date);
}

const formatters = new Map<string, Intl.NumberFormat>();
function formatter(currency: string) {
  let format = formatters.get(currency);
  if (!format) {
    format = new Intl.NumberFormat('en-US', { style: 'currency', currency });
    formatters.set(currency, format);
  }
  return format;
}

function digits(currency: string) {
  if (!/^[a-z]{3}$/i.test(currency)) return 2;
  return formatter(currency.toUpperCase()).resolvedOptions().maximumFractionDigits ?? 2;
}

function parts(minor: number, currency: string) {
  const places = digits(currency);
  const amount = String(Math.abs(minor)).padStart(places + 1, '0');
  return places
    ? { major: amount.slice(0, -places), fraction: amount.slice(-places) }
    : { major: amount, fraction: '' };
}

export function money(minor: number, currency: string) {
  if (!Number.isSafeInteger(minor)) return 'Amount unavailable';
  const { major, fraction } = parts(minor, currency);
  const value = formatter(currency)
    .formatToParts(BigInt(major))
    .map((part) => (part.type === 'fraction' ? fraction : part.value))
    .join('');
  return (minor < 0 ? '-' : '') + value;
}

export function minorUnits(value: string, places = 2) {
  const [whole, decimals = ''] = value.trim().split('.');
  const fraction = decimals.replace(/0+$/, '');
  if (!/^\d+(\.\d+)?$/.test(value) || fraction.length > places) {
    throw new Error(
      places
        ? 'Enter an amount with up to ' + places + ' decimal places.'
        : 'Enter an amount without decimal places.',
    );
  }
  const minor = Number(whole + fraction.padEnd(places, '0'));
  if (!Number.isSafeInteger(minor)) throw new Error('Enter a smaller amount.');
  return minor;
}

// The API counts in the smallest currency unit. People type the amount that they see on an invoice.
export function moneyField(label: string, name: string, currency: string, minor?: number) {
  const unit = el('span', '');
  const node = field(label, name, { type: 'number', min: '0', inputMode: 'decimal' });
  const input = node.querySelector('input')!;
  if (minor != null) {
    const { major, fraction } = parts(minor, currency);
    input.value = major + (fraction && '.' + fraction);
  }
  const box = el('span', 'money');
  input.replaceWith(box);
  box.append(input, unit);
  function setCurrency(code: string) {
    unit.textContent = code.toUpperCase();
    input.step = String(10 ** -digits(code));
  }
  setCurrency(currency);
  return { node, input, setCurrency };
}

export function readMoney(data: FormData, name: string, currency: string) {
  return minorUnits(entry(data, name) || '0', digits(currency));
}

export function field(
  label: string,
  name: string,
  options: Partial<HTMLInputElement> = {},
  info?: string,
) {
  const input = el('input', '');
  Object.assign(input, { name, required: true }, options);
  return el(
    'label',
    input.type === 'checkbox' ? 'check' : 'field',
    input.type !== 'checkbox' && label,
    input,
    input.type === 'checkbox' && label,
    info && el('small', '', info),
  );
}

export function dropdown(
  name: string,
  options: readonly (readonly [string, string])[],
  selected = '',
) {
  const select = el('select', '');
  select.name = name;
  for (const [value, label] of options)
    select.add(new Option(label, value, false, selected === value));
  return select;
}

export function choose(
  label: string,
  name: string,
  options: readonly (readonly [string, string])[],
  selected?: string,
) {
  return el('label', 'field', label, dropdown(name, options, selected));
}

export function entry(data: FormData, key: string) {
  return String(data.get(key) ?? '').trim();
}

export function modal(title: string, ...children: Child[]) {
  const dialog = el('dialog', 'sheet');
  dialog.setAttribute('aria-label', title);
  const close = button('', () => dialog.close(), 'dismiss');
  close.setAttribute('aria-label', 'Close');
  close.append(icon('M6 6l12 12M18 6L6 18'));
  dialog.append(
    el('header', 'spread', el('h2', '', title), close),
    el('div', 'stack', ...children),
  );
  const error = el('p', 'error');
  error.setAttribute('role', 'alert');
  dialog.append(error);
  dialog.addEventListener(
    'close',
    async () => {
      // The dialog leaves the page after its exit transition. Until then nothing may reach it.
      dialog.inert = true;
      dialog.setAttribute('aria-hidden', 'true');
      await Promise.allSettled(dialog.getAnimations().map((animation) => animation.finished));
      dialog.remove();
    },
    { once: true },
  );
  dialog.addEventListener('cancel', () => play('close'));
  close.addEventListener('click', () => play('close'));
  required('.merchant').append(dialog);
  dialog.showModal();
  play('open');
  dialog
    .querySelector<HTMLElement>(
      'input:not([type="hidden"], [readonly]), select, textarea:not([readonly])',
    )
    ?.focus();
  return dialog;
}

export function edit(
  title: string,
  fields: Child[],
  submitText: string,
  submit: (data: FormData) => Promise<void>,
  options: { danger?: boolean; done?: string } = {},
) {
  const save = el('button', options.danger ? 'primary danger' : 'primary', submitText);
  save.type = 'submit';
  const form = el('form', 'stack', ...fields, save);
  const dialog = modal(title, form);
  const error = dialog.querySelector<HTMLElement>('[role="alert"]');
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (save.disabled) return;
    save.disabled = true;
    if (error) error.textContent = '';
    try {
      await submit(new FormData(form));
      dialog.close();
      if (options.done) notify(options.done);
    } catch (failure) {
      if (error) {
        error.textContent = message(failure);
        error.scrollIntoView({ block: 'nearest' });
        play('error');
      }
    } finally {
      save.disabled = false;
    }
  });
  return form;
}
