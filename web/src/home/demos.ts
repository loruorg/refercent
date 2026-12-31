import { required } from '../app/ui';
import { segments } from '../lib/segments';
import { play, tick } from '../lib/sound';

const still = matchMedia('(prefers-reduced-motion: reduce)');
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const usd = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' });

function demo(name: string) {
  const root = required('[data-demo="' + name + '"]');
  return {
    root,
    find: <T extends HTMLElement = HTMLElement>(selector: string) => {
      const node = root.querySelector<T>(selector);
      if (!node) throw new Error('The ' + name + ' demo has no ' + selector + '.');
      return node;
    },
  };
}

// Each demo runs once without sound when it scrolls into view. A click takes over.
const touched = new WeakSet<Element>();
const previews = new Map<Element, () => void>();
const observer = new IntersectionObserver(
  (entries) => {
    for (const { isIntersecting, target } of entries) {
      if (!isIntersecting) continue;
      observer.unobserve(target);
      window.setTimeout(() => {
        if (!touched.has(target) && !still.matches) previews.get(target)?.();
      }, 350);
    }
  },
  { threshold: 0.75 },
);
function preview(root: HTMLElement, run: () => void) {
  root.addEventListener('click', () => touched.add(root), { capture: true });
  previews.set(root, run);
  observer.observe(root);
}

function choices(group: HTMLElement, select: (button: HTMLButtonElement) => void) {
  const buttons = [...group.querySelectorAll('button')];
  const show = (button: HTMLButtonElement) => {
    for (const item of buttons) item.setAttribute('aria-pressed', String(item === button));
    select(button);
  };
  for (const button of buttons) {
    button.addEventListener('click', () => {
      if (button.getAttribute('aria-pressed') === 'true') return;
      play('tap');
      show(button);
    });
  }
  segments(group);
  return (value: string) => show(buttons.find((item) => item.value === value)!);
}

function count(node: HTMLElement, to: number, format: (value: number) => string) {
  const from = Number(node.dataset.value ?? to);
  node.dataset.value = String(to);
  if (still.matches || from === to) {
    node.textContent = format(to);
    return;
  }
  const start = performance.now();
  requestAnimationFrame(function step(now) {
    if (node.dataset.value !== String(to)) return;
    const progress = Math.min(1, Math.max(0, now - start) / 420);
    node.textContent = format(from + (to - from) * (1 - (1 - progress) ** 4));
    if (progress < 1) requestAnimationFrame(step);
  });
}

function credit() {
  const { root, find } = demo('credit');
  const select = choices(find('.segments'), (button) => {
    root.dataset.credit = button.value;
  });
  preview(root, () => select('first'));
}

function tiers() {
  const { root, find } = demo('tiers');
  const total = find('output');
  const steps = [...root.querySelectorAll('.step')];
  const label = find('button span');
  let sales = 1;
  function show(next: number) {
    sales = next;
    total.textContent = String(sales);
    label.textContent = sales >= 13 ? 'Start again' : 'Add sales';
    steps.forEach((step, index) => step.classList.toggle('reached', sales >= [1, 6, 13][index]));
  }
  find('button').addEventListener('click', () => {
    const next = { 1: 6, 6: 13 }[sales] ?? 1;
    play(next === 1 ? 'tap' : 'coin');
    show(next);
  });
  preview(root, () => show(6));
}

function refund() {
  const { root, find } = demo('refund');
  const button = find<HTMLButtonElement>('button');
  const order = find('.order');
  const earned = find('.earned');
  order.dataset.value = '200';
  earned.dataset.value = '40';
  const show = (refunded: boolean) => {
    root.toggleAttribute('data-refunded', refunded);
    button.textContent = refunded ? 'Undo refund' : 'Refund $50';
    count(order, refunded ? 150 : 200, usd.format);
    count(earned, refunded ? 30 : 40, usd.format);
  };
  button.addEventListener('click', () => {
    play('tap');
    show(!root.hasAttribute('data-refunded'));
  });
  preview(root, () => show(true));
}

function hold() {
  const { root, find } = demo('hold');
  const days = [...root.querySelectorAll('.days span')];
  const state = find('.state');
  const button = find<HTMLButtonElement>('button');
  async function pass(audible: boolean) {
    button.disabled = true;
    for (const [index, day] of days.entries()) {
      day.classList.add('done');
      if (audible) tick(index / days.length);
      if (!still.matches) await wait(38);
    }
    state.textContent = 'Ready to pay';
    button.textContent = 'Start again';
    button.disabled = false;
    if (audible) play('done');
  }
  button.addEventListener('click', () => {
    if (days[0].classList.contains('done')) {
      for (const day of days) day.classList.remove('done');
      state.textContent = 'On hold for 30 days';
      button.textContent = 'Skip 30 days';
      play('tap');
    } else void pass(true);
  });
  preview(root, () => void pass(false));
}

function links() {
  const { root, find } = demo('links');
  const channel = find('.link strong');
  const clicks = find('[data-count="clicks"]');
  const sales = find('[data-count="sales"]');
  clicks.dataset.value = '84';
  sales.dataset.value = '9';
  const whole = (value: number) => String(Math.round(value));
  const select = choices(find('.segments'), (button) => {
    channel.textContent = button.value;
    count(clicks, Number(button.dataset.clicks), whole);
    count(sales, Number(button.dataset.sales), whole);
  });
  preview(root, () => select('podcast'));
}

function agent() {
  const { root, find } = demo('agent');
  const answer = find('.answer');
  const button = find<HTMLButtonElement>('button');
  const words = answer.textContent!.trim().split(/\s+/);
  async function reply(audible: boolean) {
    button.disabled = true;
    // Hide words in place, so the text keeps its lines while it appears.
    const parts = words.map((word) => {
      const part = document.createElement('span');
      part.textContent = word + ' ';
      part.style.visibility = 'hidden';
      return part;
    });
    answer.replaceChildren(...parts);
    if (!still.matches) await wait(450);
    for (const [index, part] of parts.entries()) {
      part.style.visibility = '';
      if (audible && index % 2 === 0) tick(0.35);
      if (!still.matches) await wait(55);
    }
    button.disabled = false;
  }
  button.addEventListener('click', () => {
    play('tap');
    void reply(true);
  });
  preview(root, () => void reply(false));
}

credit();
tiers();
refund();
hold();
links();
agent();
