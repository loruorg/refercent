import { plans } from './plans';

// Commissions follow from sales at this rate. Dub limits payouts where the others limit sales.
export const commission = 0.2;
export const range = { min: 1000, max: 50000, step: 1000, start: 20000 };

interface Service {
  id: string;
  name: string;
  limits: 'sales' | 'payouts';
  // Each step is [monthly limit in USD, monthly price in USD].
  steps: [number, number][];
  payoutFee: number;
}

export const services: Service[] = [
  {
    id: 'refercent',
    name: 'Refercent',
    limits: 'sales',
    steps: [[Infinity, plans[0].price]],
    payoutFee: 0,
  },
  {
    id: 'rewardful',
    name: 'Rewardful',
    limits: 'sales',
    steps: [
      [7500, 49],
      [15000, 99],
      [30000, 149],
      [75000, 299],
    ],
    payoutFee: 0,
  },
  {
    id: 'firstpromoter',
    name: 'FirstPromoter',
    limits: 'sales',
    steps: [
      [5000, 49],
      [15000, 99],
    ],
    payoutFee: 0,
  },
  {
    id: 'tolt',
    name: 'Tolt',
    limits: 'sales',
    steps: [
      [20000, 99],
      [50000, 199],
    ],
    payoutFee: 0.02,
  },
  {
    id: 'dub',
    name: 'Dub Partners',
    limits: 'payouts',
    steps: [
      [2500, 90],
      [15000, 300],
    ],
    payoutFee: 0.05,
  },
];

// Null means that the vendor asks you to contact sales at this volume.
export function monthlyCost({ limits, steps, payoutFee }: Service, sales: number) {
  const payouts = sales * commission;
  const volume = limits === 'sales' ? sales : payouts;
  const step = steps.find(([limit]) => volume <= limit);
  return step ? step[1] + payouts * payoutFee : null;
}

export const highestCost = Math.max(
  ...services.map((service) => monthlyCost(service, range.max) ?? 0),
);
