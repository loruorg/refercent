import { required } from '../app/ui';
import { highestCost, monthlyCost, services } from '../facts/costs';
import { tick } from '../lib/sound';

const input = required<HTMLInputElement>('#volume');
const usd = new Intl.NumberFormat('en-US', {
  style: 'currency',
  currency: 'USD',
  maximumFractionDigits: 0,
});

input.addEventListener('input', () => {
  const sales = input.valueAsNumber;
  const position = (sales - Number(input.min)) / (Number(input.max) - Number(input.min));
  input.style.setProperty('--fill', position * 100 + '%');
  required('#volume-value').textContent = required('#volume-text').textContent = usd.format(sales);
  for (const service of services) {
    const row = required('[data-service="' + service.id + '"]');
    const cost = monthlyCost(service, sales);
    row.querySelector('.cost')!.textContent = cost === null ? 'Ask for a quote' : usd.format(cost);
    row.querySelector<HTMLElement>('.bar')!.style.transform =
      `scaleX(${(cost ?? 0) / highestCost})`;
  }
  tick(position);
});
