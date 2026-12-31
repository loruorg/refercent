import type { Tier } from './model';
import { button, el, field, hint, minorUnits } from './ui';

export function tierEditor(base: HTMLInputElement, saved: Tier[] = []) {
  const help = hint(
    'Each rate starts on the next sale. Rejected sales, full refunds and open disputes do not count. A custom partner rate overrides all tiers.',
  );
  const rows = el('div', 'stack');
  const add = button('Add commission tier', () => append(), 'text');
  const editor = el('div', 'compact', help, rows, el('div', 'actions', add));
  const warning = hint('Saving a fixed commission removes the percentage tiers.');
  const controls = el('div', 'compact', editor, warning);

  function update() {
    const fixed = base.disabled;
    const empty = !rows.childElementCount;
    help.hidden = rows.hidden = empty;
    editor.hidden = fixed;
    warning.hidden = !fixed || empty;
    controls.hidden = fixed && empty;
    base.min = fixed || empty ? '0' : '0.01';
    let previousSales = 0;
    let previousRate = base.valueAsNumber || 0;
    Array.from(rows.children).forEach((row, index) => {
      row.setAttribute('aria-label', 'Tier ' + (index + 1));
      const [sales, rate] = row.querySelectorAll('input');
      sales.disabled = rate.disabled = fixed;
      sales.min = String(previousSales + 1);
      rate.min = ((Math.round(previousRate * 100) + 1) / 100).toFixed(2);
      previousSales = sales.valueAsNumber || 0;
      previousRate = rate.valueAsNumber || 0;
    });
  }

  function append(tier?: Tier) {
    const sales = field('Prior sales', 'tier_sales', {
      type: 'number',
      inputMode: 'numeric',
      max: '2147483647',
      value: tier ? String(tier.sales) : '',
    });
    const rate = field('Rate (%)', 'tier_rate', {
      type: 'number',
      inputMode: 'decimal',
      step: '0.01',
      max: '100',
      value: tier ? String(tier.commission_bps / 100) : '',
    });
    const remove = button(
      'Remove',
      () => {
        row.remove();
        update();
        add.focus();
      },
      'text',
    );
    const row = el('div', 'actions', sales, rate, remove);
    row.setAttribute('role', 'group');
    row.style.alignItems = 'end';
    sales.style.flex = rate.style.flex = '1 1 6rem';
    remove.style.minHeight = 'var(--control)';
    rows.append(row);
    if (!tier) {
      update();
      sales.querySelector('input')!.focus();
    }
  }

  saved.forEach(append);
  base.addEventListener('input', update);
  rows.addEventListener('input', update);
  return { controls, update };
}

export function readTiers(data: FormData): Tier[] {
  const rates = data.getAll('tier_rate');
  return data.getAll('tier_sales').map((sales, index) => ({
    sales: Number(sales),
    commission_bps: minorUnits(String(rates[index])),
  }));
}
