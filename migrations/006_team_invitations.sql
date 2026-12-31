CREATE TABLE team_invitations (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    email text NOT NULL,
    role text NOT NULL CHECK (role IN ('admin','finance','viewer')),
    digest bytea NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL,
    UNIQUE (workspace_id,email)
);
