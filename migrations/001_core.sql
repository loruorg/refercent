CREATE TABLE users (
    id uuid PRIMARY KEY,
    email text NOT NULL UNIQUE,
    password_hash text NOT NULL,
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE workspaces (
    id uuid PRIMARY KEY,
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE members (
    workspace_id uuid NOT NULL REFERENCES workspaces,
    user_id uuid NOT NULL REFERENCES users,
    role text NOT NULL CHECK (role IN ('owner','admin','finance','viewer')),
    PRIMARY KEY (workspace_id, user_id)
);
CREATE TABLE programs (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces,
    name text NOT NULL,
    slug text NOT NULL UNIQUE,
    website text NOT NULL,
    description text NOT NULL DEFAULT '',
    terms text NOT NULL DEFAULT '',
    currency text NOT NULL CHECK (length(currency) = 3),
    commission_bps integer NOT NULL CHECK (commission_bps BETWEEN 0 AND 10000),
    flat_amount bigint NOT NULL DEFAULT 0 CHECK (flat_amount >= 0),
    cookie_days integer NOT NULL DEFAULT 30 CHECK (cookie_days BETWEEN 1 AND 365),
    hold_days integer NOT NULL DEFAULT 30 CHECK (hold_days BETWEEN 0 AND 365),
    min_payout bigint NOT NULL DEFAULT 0 CHECK (min_payout >= 0),
    min_order bigint NOT NULL DEFAULT 0 CHECK (min_order >= 0),
    recurrence_months integer CHECK (recurrence_months BETWEEN 0 AND 1200),
    attribution text NOT NULL DEFAULT 'last' CHECK (attribution IN ('first','last')),
    public boolean NOT NULL DEFAULT false,
    auto_approve boolean NOT NULL DEFAULT false,
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (workspace_id,id)
);
CREATE TABLE partners (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    program_id uuid NOT NULL,
    user_id uuid REFERENCES users,
    name text NOT NULL,
    email text NOT NULL,
    code text NOT NULL UNIQUE,
    coupon text,
    status text NOT NULL CHECK (status IN ('pending','approved','rejected','suspended')),
    commission_bps integer CHECK (commission_bps BETWEEN 0 AND 10000),
    payout_method text NOT NULL DEFAULT 'manual',
    payout_address text NOT NULL DEFAULT '',
    notes text NOT NULL DEFAULT '',
    application text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (workspace_id,program_id) REFERENCES programs(workspace_id,id),
    UNIQUE (program_id,email),
    UNIQUE (program_id,coupon),
    UNIQUE (workspace_id,id)
);
CREATE INDEX partners_user ON partners (user_id);
CREATE UNIQUE INDEX partner_coupon ON partners(workspace_id,lower(coupon));
CREATE TABLE sessions (
    token_hash bytea PRIMARY KEY,
    user_id uuid NOT NULL,
    workspace_id uuid NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '30 days',
    FOREIGN KEY (workspace_id,user_id) REFERENCES members ON DELETE CASCADE
);
CREATE INDEX sessions_expiry ON sessions (expires_at);
CREATE TABLE api_keys (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    workspace_id uuid NOT NULL,
    name text NOT NULL,
    prefix text NOT NULL,
    token_hash bytea NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (workspace_id,user_id) REFERENCES members ON DELETE CASCADE
);
CREATE TABLE audit (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces,
    user_id uuid NOT NULL REFERENCES users,
    action text NOT NULL,
    entity_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX audit_workspace ON audit(workspace_id,created_at);
