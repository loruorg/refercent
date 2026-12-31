import { api, ApiError } from '../lib/api';
import { grid } from './grid';
import type { Partner, View } from './model';
import { blank, button, el, field, hint, link, message, modal, rowLabel } from './ui';

const columns = ['name', 'email', 'code', 'coupon'] as const;
export const template = columns.join(',') + '\r\n';

interface PartnerData {
  name: string;
  email: string;
  code: string;
  coupon: string;
}

export interface ImportRow extends PartnerData {
  row: number;
  state: 'ready' | 'skipped' | 'imported' | 'failed';
  note: string;
}

function records(csv: string) {
  const rows: string[][] = [];
  let row: string[] = [];
  let field = '';
  let quoted = false;
  let closed = false;
  const input = csv.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n') + '\n';
  for (let i = 0; i < input.length; i++) {
    const char = input[i];
    if (quoted) {
      if (char !== '"') field += char;
      else if (input[i + 1] === '"') {
        field += '"';
        i++;
      } else {
        quoted = false;
        closed = true;
      }
    } else if (char === ',' || char === '\n') {
      row.push(field.trim());
      field = '';
      closed = false;
      if (row.length > columns.length) throw new Error('Use no more than four columns.');
      if (char === '\n') {
        if (row.length > 1 || row[0]) rows.push(row);
        if (rows.length > 501) throw new Error('Split the file into groups of up to 500 partners.');
        row = [];
      }
    } else if (char === '"' && field === '' && !closed) quoted = true;
    else if (closed || char === '"')
      throw new Error('Check the quotation marks in row ' + (rows.length + 1) + '.');
    else field += char;
  }
  if (quoted) throw new Error('Close the last quoted field.');
  if (rows.length < 2) throw new Error('Include a header and at least one partner.');
  return rows;
}

export function preview(csv: string, programId: string, existing: Partner[]): ImportRow[] {
  const [labels, ...rows] = records(csv);
  const headers = labels.map((label) => label.toLowerCase());
  if (
    !headers.includes('name') ||
    !headers.includes('email') ||
    new Set(headers).size !== headers.length ||
    headers.some((label) => !columns.some((key) => key === label))
  ) {
    throw new Error('Use name and email as headers. You can also include code and coupon.');
  }
  const emails = new Set(
    existing
      .filter((item) => item.program_id === programId)
      .map((item) => item.email?.toLowerCase()),
  );
  const codes = new Set(existing.map((item) => item.code.toLowerCase()));
  const coupons = new Set(existing.map((item) => item.coupon?.toUpperCase()));
  const encoder = new TextEncoder();
  const valid = /^[a-zA-Z0-9_-]{0,80}$/;
  return rows.map((cells, index) => {
    const read = (key: string) => cells[headers.indexOf(key)] ?? '';
    const name = read('name');
    const email = read('email').toLowerCase();
    const code = read('code').toLowerCase();
    const coupon = read('coupon').toUpperCase();
    let note = '';
    if (cells.length !== headers.length) note = 'Column count differs from the header.';
    else if (!name || encoder.encode(name).length > 120 || /\p{Cc}/u.test(name))
      note = 'Check the name.';
    else if (
      !/^[^\s@]+@[^\s@.][^\s@]*\.[^\s@.]+$/.test(email) ||
      /\p{Cc}/u.test(email) ||
      encoder.encode(email).length > 254
    )
      note = 'Check the email address.';
    else if (!valid.test(read('code')) || !valid.test(read('coupon')))
      note = 'Use up to 80 letters, numbers, underscores or hyphens per code.';
    else if (emails.has(email)) note = 'Email already in this program or file.';
    else if (code && codes.has(code)) note = 'Referral code already in use.';
    else if (coupon && coupons.has(coupon)) note = 'Coupon already in use.';
    if (!note) {
      emails.add(email);
      if (code) codes.add(code);
      if (coupon) coupons.add(coupon);
    }
    return {
      row: index + 2,
      name,
      email,
      code,
      coupon,
      state: note ? 'skipped' : 'ready',
      note: note || 'Ready',
    };
  });
}

export function importPartners(view: View, program: HTMLLabelElement) {
  const select = program.querySelector('select')!;
  const file = field('CSV file', 'file', { type: 'file', accept: '.csv,text/csv' });
  const picker = file.querySelector('input')!;
  const sample = link(
    'Download CSV template',
    'data:text/csv;charset=utf-8,' + encodeURIComponent(template),
  );
  sample.download = 'partners.csv';
  const result = el('div', 'stack');
  const summary = el('p', 'hint');
  summary.setAttribute('role', 'status');
  let rows: ImportRow[] = [];
  let revision = 0;
  const dialog = modal(
    'Import partners',
    program,
    file,
    hint(
      'Use up to 500 rows. Each partner needs a name and email. Leave code or coupon blank if needed.',
    ),
    sample,
    summary,
    result,
  );
  dialog.style.width = 'min(49rem, 100% - 1.5rem)';
  function show() {
    const pending = rows.filter((row) => row.state === 'ready' || row.state === 'failed');
    const saved = rows.filter((row) => row.state === 'imported').length;
    const skipped = rows.length - saved - pending.length;
    const retry = pending.some((row) => row.state === 'failed');
    summary.textContent =
      saved + ' imported, ' + pending.length + ' remaining, ' + skipped + ' skipped.';
    const action = button(
      retry ? 'Retry remaining rows' : 'Import partners',
      async () => {
        const id = select.value;
        picker.disabled = select.disabled = true;
        result.inert = true;
        let added = saved;
        try {
          // A lost response can hide a committed row. Reconcile by the program's unique email first.
          const existing = await api<Partner[]>('/api/partners');
          const emails = new Set(
            existing.filter((item) => item.program_id === id).map((item) => item.email),
          );
          for (const row of pending) {
            if (!dialog.open) break;
            if (emails.has(row.email)) {
              row.state = 'skipped';
              row.note = 'Already in this program.';
              continue;
            }
            try {
              await api('/api/partners', 'POST', {
                program_id: id,
                name: row.name,
                email: row.email,
                code: row.code || undefined,
                coupon: row.coupon || null,
                status: 'approved',
              });
              row.state = 'imported';
              row.note = 'Imported';
              summary.textContent = ++added + ' imported.';
            } catch (error) {
              row.state = 'failed';
              row.note = message(error);
              if (
                !(error instanceof ApiError) ||
                [401, 402, 403, 429].includes(error.status) ||
                error.status >= 500
              )
                break;
            }
          }
        } finally {
          picker.disabled = select.disabled = false;
          result.inert = false;
          if (dialog.open) show();
          if (added > saved || retry) await view.refresh();
        }
      },
      'primary',
    );
    result.replaceChildren();
    if (pending.length)
      result.append(
        hint('Import adds approved partners. It skips existing partners and sends no invitations.'),
        action,
      );
    result.append(
      grid(
        'Import preview',
        rows,
        [
          { title: 'Row', value: (row) => row.row },
          {
            title: 'Partner',
            value: (row) => row.name + ' ' + row.email,
            render: (row) => rowLabel(row.name, row.email),
          },
          {
            title: 'Code and coupon',
            value: (row) => [row.code, row.coupon].filter(Boolean).join(' / '),
            render: (row) => rowLabel(row.code || 'Automatic', row.coupon),
          },
          { title: 'Result', value: (row) => row.note },
        ],
        blank('Choose a CSV file.'),
        (row) => row.state,
      ),
    );
  }
  async function read() {
    const current = ++revision;
    const source = picker.files?.[0];
    result.replaceChildren();
    summary.textContent = '';
    if (!source) return;
    try {
      if (source.size > 1048576) throw new Error('Use a CSV file smaller than 1 MB.');
      const [bytes, existing] = await Promise.all([
        source.arrayBuffer(),
        api<Partner[]>('/api/partners'),
      ]);
      if (current !== revision || !dialog.open) return;
      rows = preview(
        new TextDecoder('utf-8', { fatal: true }).decode(bytes),
        select.value,
        existing,
      );
      show();
    } catch (error) {
      if (current === revision) summary.textContent = message(error);
    }
  }
  picker.addEventListener('change', read);
  select.addEventListener('change', read);
}
