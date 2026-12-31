import { required } from '../app/ui';
import { tick } from '../lib/sound';
import { split } from './sector';

const sale = required<HTMLInputElement>('#sale');
const rate = required<HTMLInputElement>('#rate');
const coin = document.querySelector<SVGSVGElement>('#coin')!;
const share = coin.querySelector<SVGGElement>('#share')!;
const size = coin.querySelector<SVGGElement>('#size')!;
const shares = coin.querySelectorAll('#share-clip path, #share-side');
const rests = coin.querySelectorAll('#rest-clip path, #rest-side');
const usd = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' });

const position = (input: HTMLInputElement) =>
  (input.valueAsNumber - Number(input.min)) / (Number(input.max) - Number(input.min));

function calculate() {
  const amount = sale.valueAsNumber;
  const percent = rate.valueAsNumber;
  const commission = (amount * percent) / 100;
  required('#amount').textContent = '$' + amount.toLocaleString('en-US');
  required('#percent').textContent = percent + '%';
  required('#commission').textContent = usd.format(commission);
  required('#kept').textContent = usd.format(amount - commission);
  for (const input of [sale, rate]) input.style.setProperty('--fill', position(input) * 100 + '%');
  const paths = split(percent);
  for (const item of shares) item.setAttribute('d', paths.share);
  for (const item of rests) item.setAttribute('d', paths.rest);
  share.style.transform = `translate(${paths.x}px, ${paths.y}px)`;
  size.style.transform = `scale(${0.86 + 0.14 * Math.sqrt(position(sale))})`;
}

for (const input of [sale, rate]) {
  input.addEventListener('input', () => {
    calculate();
    tick(position(input));
  });
}

// A drag around the coin moves the cut. Touch keeps its scroll, and the slider does the same job.
function percentAt(event: PointerEvent) {
  const box = coin.getBoundingClientRect();
  const x = event.clientX - box.left - box.width / 2;
  const y = event.clientY - box.top - box.height / 2;
  const turn = (Math.atan2(y, x) / (2 * Math.PI) + 1.25) % 1;
  return Math.min(100, Math.max(1, Math.round(turn * 100)));
}
function move(event: PointerEvent, first = false) {
  const percent = percentAt(event);
  const current = rate.valueAsNumber;
  // Do not jump between 1% and 100% when the pointer crosses the top.
  if (percent === current || (!first && Math.abs(percent - current) > 50)) return;
  rate.value = String(percent);
  calculate();
  tick(position(rate));
}
coin.addEventListener('pointerdown', (event) => {
  if (event.pointerType === 'touch' || event.button) return;
  event.preventDefault();
  coin.setPointerCapture(event.pointerId);
  move(event, true);
});
coin.addEventListener('pointermove', (event) => {
  if (coin.hasPointerCapture(event.pointerId)) move(event);
});

coin.classList.add('ready');
calculate();
