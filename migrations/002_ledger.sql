ALTER TABLE partners ADD UNIQUE (workspace_id,program_id,id);

CREATE TABLE clicks (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    program_id uuid NOT NULL,
    partner_id uuid NOT NULL,
    visitor_id uuid NOT NULL,
    sub_id text NOT NULL,
    bot boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    minute bigint NOT NULL DEFAULT floor(extract(epoch FROM now()) / 60),
    FOREIGN KEY (workspace_id,program_id,partner_id) REFERENCES partners(workspace_id,program_id,id),
    UNIQUE (partner_id,visitor_id,sub_id,bot,minute),
    UNIQUE (workspace_id,program_id,partner_id,id)
);
CREATE INDEX clicks_visitor ON clicks(workspace_id,program_id,visitor_id,created_at);
CREATE INDEX clicks_timeline ON clicks(workspace_id,created_at);
CREATE INDEX clicks_partner ON clicks(partner_id,created_at);

CREATE TABLE customers (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    program_id uuid NOT NULL,
    partner_id uuid NOT NULL,
    click_id uuid,
    provider text NOT NULL CHECK (provider IN ('manual','stripe','turmite')),
    customer_key bytea NOT NULL,
    is_lead boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    first_sale_at timestamptz,
    FOREIGN KEY (workspace_id,program_id,partner_id) REFERENCES partners(workspace_id,program_id,id),
    FOREIGN KEY (workspace_id,program_id,partner_id,click_id) REFERENCES clicks(workspace_id,program_id,partner_id,id),
    UNIQUE (workspace_id,provider,customer_key),
    UNIQUE (workspace_id,program_id,partner_id,id)
);
CREATE INDEX customers_timeline ON customers(workspace_id,created_at) WHERE is_lead;
CREATE INDEX customers_partner ON customers(partner_id,created_at);

CREATE TABLE conversions (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    program_id uuid NOT NULL,
    partner_id uuid NOT NULL,
    click_id uuid,
    customer_id uuid,
    provider text NOT NULL CHECK (provider IN ('manual','stripe','turmite')),
    order_id text NOT NULL,
    amount bigint NOT NULL CHECK (amount > 0),
    currency text NOT NULL CHECK (length(currency)=3),
    refunded bigint NOT NULL DEFAULT 0 CHECK (refunded BETWEEN 0 AND amount),
    dispute text CHECK (dispute IN ('open','won','lost')),
    original_commission bigint NOT NULL CHECK (original_commission >= 0),
    review text NOT NULL CHECK (review IN ('pending','approved','rejected','paid')),
    attribution jsonb NOT NULL,
    hold_until timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (workspace_id,program_id,partner_id) REFERENCES partners(workspace_id,program_id,id),
    FOREIGN KEY (workspace_id,program_id,partner_id,click_id) REFERENCES clicks(workspace_id,program_id,partner_id,id),
    FOREIGN KEY (workspace_id,program_id,partner_id,customer_id) REFERENCES customers(workspace_id,program_id,partner_id,id),
    UNIQUE (workspace_id,provider,order_id),
    UNIQUE (workspace_id,partner_id,id)
);
CREATE INDEX conversions_timeline ON conversions(workspace_id,created_at);
CREATE INDEX conversions_partner ON conversions(partner_id,created_at);
CREATE INDEX conversions_program ON conversions(program_id,created_at);

CREATE TABLE payouts (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    program_id uuid NOT NULL,
    partner_id uuid NOT NULL,
    amount bigint NOT NULL CHECK (amount > 0),
    currency text NOT NULL,
    reference text NOT NULL,
    actor_id uuid NOT NULL REFERENCES users,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (workspace_id,program_id,partner_id) REFERENCES partners(workspace_id,program_id,id),
    UNIQUE (workspace_id,partner_id,reference),
    UNIQUE (workspace_id,partner_id,id)
);
CREATE INDEX payouts_timeline ON payouts(workspace_id,created_at);
CREATE INDEX payouts_partner ON payouts(partner_id,created_at);

CREATE TABLE ledger_entries (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    partner_id uuid NOT NULL,
    conversion_id uuid NOT NULL,
    payout_id uuid,
    actor_id uuid REFERENCES users,
    action text NOT NULL CHECK (action IN ('accrue','approve','reject','refund','open','won','lost','payout')),
    delta bigint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((action='payout') = (payout_id IS NOT NULL)),
    FOREIGN KEY (workspace_id,partner_id,conversion_id) REFERENCES conversions(workspace_id,partner_id,id),
    FOREIGN KEY (workspace_id,partner_id,payout_id) REFERENCES payouts(workspace_id,partner_id,id)
);
CREATE INDEX entries_conversion ON ledger_entries(conversion_id,created_at);
CREATE INDEX entries_payout ON ledger_entries(payout_id) WHERE payout_id IS NOT NULL;

-- Refunds change earnings. Payments change only the open balance.
CREATE VIEW ledger_commissions AS
SELECT c.*, e.commission, e.balance,
       CASE WHEN c.review='rejected' THEN 'rejected'
            WHEN e.commission=0 THEN 'reversed' ELSE c.review END AS status,
       CASE WHEN c.review='paid' OR (c.review='approved' AND c.hold_until<=now()
                  AND c.dispute IS DISTINCT FROM 'open') THEN e.balance ELSE 0 END AS payable
FROM conversions c
CROSS JOIN LATERAL (
    SELECT coalesce(sum(delta) FILTER (WHERE action<>'payout'),0)::bigint AS commission,
           coalesce(sum(delta),0)::bigint AS balance
    FROM ledger_entries l WHERE l.conversion_id=c.id
) e;

CREATE VIEW ledger_balances AS
SELECT p.workspace_id,p.program_id,p.id AS partner_id,p.name,p.code,p.payout_method,g.currency,
       g.min_payout AS minimum,p.status AS partner_status,
       coalesce(sum(c.commission) FILTER (WHERE c.status='pending'),0)::bigint AS pending,
       coalesce(sum(c.commission) FILTER (WHERE c.status='approved'),0)::bigint AS approved,
       coalesce(sum(c.commission) FILTER (WHERE c.status='approved' AND c.payable=0),0)::bigint AS held,
       coalesce(sum(c.payable),0)::bigint AS payable,
       coalesce(sum(c.commission-c.balance),0)::bigint AS paid
FROM partners p
JOIN programs g ON (g.workspace_id,g.id)=(p.workspace_id,p.program_id)
LEFT JOIN ledger_commissions c ON (c.workspace_id,c.partner_id)=(p.workspace_id,p.id)
GROUP BY p.id,g.id;
