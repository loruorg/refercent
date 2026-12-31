CREATE INDEX public_programs ON programs (lower(name), slug) WHERE public AND active;

CREATE TABLE partner_invitations (
    partner_id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    email text NOT NULL,
    digest bytea NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (workspace_id, partner_id) REFERENCES partners(workspace_id, id) ON DELETE CASCADE
);

-- An agreement must record the text that the partner saw before later edits.
CREATE TABLE partner_agreements (
    partner_id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    terms text NOT NULL,
    accepted_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (workspace_id, partner_id) REFERENCES partners(workspace_id, id) ON DELETE CASCADE
);

CREATE TABLE creatives (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    program_id uuid NOT NULL,
    title text NOT NULL,
    url text NOT NULL,
    description text NOT NULL,
    FOREIGN KEY (workspace_id, program_id) REFERENCES programs(workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX creative_program ON creatives (workspace_id, program_id);
