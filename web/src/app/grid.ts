import { api } from '../lib/api';
import { button, dropdown, el, words } from './ui';

type Cell = string | number | boolean | null | undefined;
export interface Column<T> {
  title: string;
  exportTitle?: string;
  value?: (row: T) => Cell;
  render?: (row: T) => Node | string;
  numeric?: boolean;
}

function csvCell(cell: Cell) {
  let value = String(cell ?? '');
  if (typeof cell === 'string' && /^[\s\u0000-\u001f]*[=+@-]/.test(cell)) value = "'" + value;
  return '"' + value.replaceAll('"', '""') + '"';
}

export function download<T>(filename: string, rows: T[], columns: Column<T>[]) {
  const fields = columns.filter((column) => column.value);
  const content = [
    fields.map((column) => column.exportTitle ?? column.title),
    ...rows.map((row) => fields.map((column) => column.value?.(row))),
  ]
    .map((row) => row.map(csvCell).join(','))
    .join('\r\n');
  const url = URL.createObjectURL(new Blob([content], { type: 'text/csv;charset=utf-8' }));
  const anchor = el('a', '');
  anchor.download = filename + '.csv';
  anchor.href = url;
  anchor.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 5000);
}

export function grid<T>(
  title: string,
  rows: T[],
  columns: Column<T>[],
  empty: HTMLElement,
  filter?: (row: T) => string,
  source?: string,
) {
  if (!rows.length) return empty;
  const search = el('input', '');
  search.type = 'search';
  search.placeholder = 'Search ' + title.toLowerCase();
  search.setAttribute('aria-label', search.placeholder);
  const statuses = filter ? Array.from(new Set(rows.map(filter))).sort() : [];
  const select = dropdown('status', [
    ['', 'All statuses'],
    ...statuses.map((value) => [value, words(value)] as const),
  ]);
  select.setAttribute('aria-label', 'Filter by status');
  const mobileSort = dropdown('sort', [['', 'Sort by']]);
  mobileSort.setAttribute('aria-label', 'Sort ' + title.toLowerCase());
  mobileSort.className = 'mobile-sort';
  const table = el('table', '');
  const body = el('tbody', '');
  const headers = el('tr', '');
  const count = el('span', 'hint');
  count.setAttribute('aria-live', 'polite');
  table.setAttribute('aria-label', title);
  table.append(el('thead', '', headers), body);
  const pageSize = 25;
  // A table this short needs no search or sort.
  const few = 8;
  const filters = el('div', 'filters', search, select, mobileSort);
  let page = 0;
  let order: Column<T> | undefined;
  let direction = 1;
  let filtered: T[] = [];
  const previous = button('Previous', () => {
    page -= 1;
    render();
  });
  const next = button('Next', () => {
    page += 1;
    render();
  });
  const paging = el('div', 'actions', previous, next);
  const more = button('Load more rows', async () => {
    if (!source) return;
    const request = new URL(source, location.origin);
    request.searchParams.set('offset', String(rows.length));
    const extra = await api<T[]>(request.pathname + request.search);
    rows.push(...extra);
    more.hidden = extra.length < 250;
    if (filter) {
      const known = new Set(Array.from(select.options, (option) => option.value));
      for (const value of new Set(extra.map(filter)))
        if (!known.has(value)) select.add(new Option(words(value), value));
      select.hidden = select.options.length <= 2;
    }
    update();
  });
  more.hidden = !source || rows.length < 250;
  select.hidden = statuses.length <= 1;
  const csv = button('Export CSV', () =>
    download(title.toLowerCase().replaceAll(' ', '-'), filtered, columns),
  );
  const compare = new Intl.Collator('en-US', { numeric: true });
  function sortBy(index: number, sign: number) {
    for (const item of headers.children) item.removeAttribute('aria-sort');
    order = columns[index];
    direction = sign;
    headers.children[index]?.setAttribute(
      'aria-sort',
      direction === 1 ? 'ascending' : 'descending',
    );
    update();
  }
  mobileSort.addEventListener('change', () => {
    const sorted = Number(mobileSort.value);
    sortBy(Math.abs(sorted) - 1, Math.sign(sorted));
  });
  for (const [index, column] of columns.entries()) {
    const header = el('th', column.numeric ? 'numeric' : '');
    header.scope = 'col';
    if (column.value) {
      mobileSort.add(new Option(column.title + ' ↑', String(index + 1)));
      mobileSort.add(new Option(column.title + ' ↓', String(-(index + 1))));
      const sort = button(
        column.title,
        () => {
          sortBy(index, order === column ? -direction : 1);
          mobileSort.value = String((index + 1) * direction);
        },
        'sort',
      );
      header.append(sort);
    } else header.textContent = column.title;
    headers.append(header);
  }
  function render() {
    const start = page * pageSize;
    const visible = filtered.slice(start, start + pageSize);
    previous.disabled = page === 0;
    next.disabled = start + pageSize >= filtered.length;
    paging.hidden = filtered.length <= pageSize;
    body.replaceChildren(
      ...visible.map((row) =>
        el(
          'tr',
          '',
          ...columns.map((column) => {
            const raw = column.value?.(row) ?? '';
            const plain = typeof raw === 'number' ? raw.toLocaleString('en-US') : String(raw);
            const value = column.render?.(row) ?? plain;
            const cell = el('td', column.numeric ? 'numeric' : '', value);
            cell.dataset.label = column.title;
            return cell;
          }),
        ),
      ),
    );
    const complete = more.hidden && filtered.length === rows.length;
    count.textContent = !filtered.length
      ? 'No matches'
      : complete && paging.hidden
        ? ''
        : start +
          1 +
          ' to ' +
          (start + visible.length) +
          ' of ' +
          filtered.length +
          (more.hidden ? '' : ' loaded');
    csv.disabled = !filtered.length;
    csv.textContent = more.hidden ? 'Export CSV' : 'Export loaded rows';
  }
  function update() {
    page = 0;
    filters.hidden = rows.length <= few && select.hidden;
    const text = search.value.trim().toLowerCase();
    filtered = rows.filter(
      (row) =>
        (!select.value || filter?.(row) === select.value) &&
        (!text ||
          columns.some((field) =>
            String(field.value?.(row) ?? '')
              .toLowerCase()
              .includes(text),
          )),
    );
    const value = order?.value;
    if (value) {
      filtered.sort((a, b) => {
        const left = value(a);
        const right = value(b);
        return (
          direction *
          (typeof left === 'number' && typeof right === 'number'
            ? left - right
            : compare.compare(String(left ?? ''), String(right ?? '')))
        );
      });
    }
    render();
  }
  search.addEventListener('input', update);
  select.addEventListener('change', update);
  update();
  const area = el('div', 'table-wrap', table);
  area.tabIndex = 0;
  area.setAttribute('role', 'region');
  area.setAttribute('aria-label', title);
  return el('div', 'grid-view', filters, area, el('div', 'actions foot', count, more, paging, csv));
}
