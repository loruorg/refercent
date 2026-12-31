CREATE TABLE billing_orders (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces,
    provider text NOT NULL CHECK (provider IN ('stripe','turmite')),
    plan text NOT NULL,
    amount bigint NOT NULL CHECK (amount > 0),
    days integer NOT NULL CHECK (days BETWEEN 30 AND 360),
    max_programs integer NOT NULL CHECK (max_programs > 0),
    stripe_price text,
    checkout_id text,
    sealed_url bytea,
    checkout_expires timestamptz NOT NULL,
    stripe_customer text,
    stripe_subscription text UNIQUE,
    canceled_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((provider = 'stripe') = (stripe_price IS NOT NULL)),
    CHECK (stripe_subscription IS NULL OR (provider = 'stripe' AND stripe_customer IS NOT NULL)),
    UNIQUE (provider,checkout_id),
    UNIQUE (provider,id)
);
CREATE INDEX billing_workspace ON billing_orders(workspace_id, created_at DESC);

CREATE TABLE billing_receipts (
    id uuid PRIMARY KEY,
    order_id uuid NOT NULL,
    provider text NOT NULL,
    invoice_id text NOT NULL,
    payment_id text,
    plan text NOT NULL,
    max_programs integer NOT NULL CHECK (max_programs > 0),
    amount bigint NOT NULL CHECK (amount > 0),
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL CHECK (ends_at > starts_at),
    FOREIGN KEY (provider,order_id) REFERENCES billing_orders(provider,id),
    UNIQUE (provider,invoice_id),
    UNIQUE (provider,payment_id)
);
CREATE INDEX billing_receipts_by_order ON billing_receipts(order_id);
CREATE UNIQUE INDEX billing_prepaid_order ON billing_receipts(order_id) WHERE provider = 'turmite';

-- Refunds and card payment references can arrive before the invoice.
CREATE TABLE billing_card_payments (
    id uuid PRIMARY KEY,
    invoice_id text NOT NULL,
    payment_id text NOT NULL UNIQUE
);
CREATE INDEX billing_card_invoice ON billing_card_payments(invoice_id);
CREATE TABLE billing_refunds (
    id uuid PRIMARY KEY,
    provider text NOT NULL CHECK (provider IN ('stripe','turmite')),
    payment_id text NOT NULL,
    amount bigint NOT NULL CHECK (amount > 0),
    UNIQUE (provider,payment_id)
);
