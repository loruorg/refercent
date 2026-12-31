import { percent } from './programs';
import { money, words } from './ui';

export interface Rule {
  commission_bps: number;
  qualifying_sales?: number | null;
  tier_sales?: number | null;
  flat_amount: number;
  hold_days: number;
  min_order: number;
  recurrence_months: number | null;
}

export interface Attribution {
  source: string;
  sub_id: string | null;
  reason: string;
  click_id: string | null;
  candidates: { click_id: string; code: string; created_at: string; reason: string }[];
  rule: Rule;
}

const label = (labels: Record<string, string>) => (key: string) => labels[key] ?? words(key);

export const provider = label({ stripe: 'Stripe', turmite: 'Turmite', manual: 'Manual' });

export const source = label({
  first: 'First click',
  last: 'Last click',
  code: 'Partner code',
  coupon: 'Coupon',
  customer: 'Earlier referral of this customer',
});

export const click = label({
  selected: 'Credited',
  superseded: 'Not credited',
  bot: 'Bot',
  expired: 'Expired',
  paused: 'Program paused',
  inactive: 'Partner inactive',
});

export const entryAction = label({
  accrue: 'Commission earned',
  approve: 'Approved',
  reject: 'Rejected',
  refund: 'Refund',
  open: 'Dispute opened',
  won: 'Dispute won',
  lost: 'Dispute lost',
  payout: 'Paid',
});

export const activity = label({
  'commission.approve': 'Commission approved',
  'commission.reject': 'Commission rejected',
  'commission.refund': 'Refund recorded',
  'payout.record': 'Payout recorded',
  'partner.payout_details': 'Partner changed payout details',
  'partner.claimed': 'Partner accepted the invitation',
  'member.saved': 'Member role changed',
});

export function eligiblePayments({ recurrence_months: months }: Rule) {
  if (months === null) return 'All payments';
  if (months === 0) return 'First payment';
  return months === 1 ? 'First month' : 'First ' + months + ' months';
}

export function reason({ reason, rule }: Attribution, amount: number, currency: string) {
  const share = percent(rule.commission_bps) + ' of ' + money(amount, currency);
  switch (reason) {
    case 'percentage':
      return share + '.';
    case 'tier': {
      const target = rule.tier_sales === 1 ? '1 sale' : rule.tier_sales + ' sales';
      return share + '. The partner had passed the target of ' + target + '.';
    }
    case 'flat':
      return 'The program pays a fixed amount for each sale.';
    case 'self_referral':
      return 'No commission. The buyer has the same email address as the partner.';
    case 'below_minimum':
      return (
        'No commission. The order is below the minimum of ' + money(rule.min_order, currency) + '.'
      );
    case 'recurrence_ended':
      return 'No commission. The program no longer pays for renewals of this customer.';
    case 'zero_commission':
      return 'No commission. The rate gives an amount of zero.';
    default:
      return words(reason);
  }
}
