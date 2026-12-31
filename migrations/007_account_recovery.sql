ALTER TABLE users ADD COLUMN recovery_hash bytea;
ALTER TABLE users ADD COLUMN failures integer NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN first_failure timestamptz;
