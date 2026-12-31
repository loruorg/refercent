CREATE TABLE connectors (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    provider text NOT NULL CHECK (provider IN ('stripe', 'turmite')),
    signing_secret bytea NOT NULL,
    last_event_at timestamptz,
    UNIQUE (workspace_id, provider)
);

CREATE TABLE webhook_receipts (
    workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    provider text NOT NULL CHECK (provider IN ('stripe', 'turmite')),
    delivery_id text NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, provider, delivery_id)
);

-- A first subscription invoice can be zero. Its referral still applies after the trial.
CREATE TABLE stripe_referrals (
    workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    subscription_id text NOT NULL,
    click_id uuid,
    code text,
    coupon text,
    PRIMARY KEY (workspace_id, subscription_id)
);

-- Refunds can precede both the sale and the event that links a payment to its invoice.
CREATE TABLE stripe_payments (
    workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    reference text NOT NULL,
    order_id text,
    refunded bigint NOT NULL DEFAULT 0 CHECK (refunded >= 0),
    PRIMARY KEY (workspace_id, reference)
);
CREATE INDEX stripe_payment_orders ON stripe_payments (workspace_id, order_id);

CREATE TABLE stripe_disputes (
    workspace_id uuid NOT NULL,
    dispute_id text NOT NULL,
    reference text NOT NULL,
    status text NOT NULL CHECK (status IN ('open', 'won', 'lost')),
    amount bigint NOT NULL CHECK (amount > 0),
    PRIMARY KEY (workspace_id, dispute_id),
    FOREIGN KEY (workspace_id, reference) REFERENCES stripe_payments ON DELETE CASCADE
);
CREATE INDEX stripe_dispute_payments ON stripe_disputes (workspace_id, reference);

CREATE TABLE turmite_orders (
    workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    order_id text NOT NULL,
    amount bigint NOT NULL CHECK (amount > 0),
    currency text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    click_id uuid,
    code text,
    coupon text,
    customer_id text,
    email text,
    payment_id bigint,
    PRIMARY KEY (workspace_id, order_id),
    UNIQUE (workspace_id, payment_id)
);

CREATE TABLE turmite_refunds (
    workspace_id uuid NOT NULL,
    order_id text NOT NULL,
    payment_id bigint NOT NULL,
    PRIMARY KEY (workspace_id, order_id, payment_id),
    FOREIGN KEY (workspace_id, order_id) REFERENCES turmite_orders ON DELETE CASCADE
);
