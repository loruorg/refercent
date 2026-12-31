export type Role = 'owner' | 'admin' | 'finance' | 'viewer';
export interface Identity {
  id: string;
  name: string;
  email: string;
  workspace_id: string;
  workspace_name: string;
  role: Role;
  workspaces: { id: string; name: string; role: Role }[];
}

export interface Tier {
  sales: number;
  commission_bps: number;
}

export interface Program {
  id: string;
  name: string;
  slug: string;
  website: string;
  description: string;
  terms: string;
  currency: string;
  commission_bps: number;
  tiers: Tier[];
  flat_amount: number;
  cookie_days: number;
  hold_days: number;
  min_payout: number;
  min_order: number;
  recurrence_months: number | null;
  attribution: 'first' | 'last';
  public: boolean;
  auto_approve: boolean;
  active: boolean;
}

export interface Partner {
  id: string;
  program_id: string;
  user_id: string | null;
  name: string;
  email?: string;
  code: string;
  coupon: string | null;
  status: 'pending' | 'approved' | 'rejected' | 'suspended';
  commission_bps: number | null;
  payout_method: string;
  payout_address?: string;
  notes?: string;
  application?: string;
  created_at: string;
}

export interface Billing {
  hosted: boolean;
  plans: { id: string; name: string; amount: number; days: number; max_programs: number }[];
  providers: string[];
  plan: string | null;
  provider: string | null;
  expires_at: string | null;
  portal: boolean;
}

export interface View {
  user: Identity;
  programs: Program[];
  selected?: Program;
  manage: boolean;
  finance: boolean;
  billing: Billing;
  requestedPlan: string | null;
  checkoutReturn: boolean;
  refresh: () => Promise<void>;
  select: (id: string) => void;
}

export function filtered(view: View, path: string, options: Record<string, string> = {}) {
  const params = new URLSearchParams(options);
  if (view.selected) params.set('program_id', view.selected.id);
  return '/api/' + path + (params.size ? '?' + params.toString() : '');
}

export function programName(view: View, id: string) {
  return view.programs.find((program) => program.id === id)?.name ?? 'Unknown program';
}
