ALTER TABLE programs
    ADD COLUMN tiers jsonb NOT NULL DEFAULT '[]',
    ADD CONSTRAINT valid_tier_program CHECK (
        jsonb_typeof(tiers)='array'
        AND (tiers='[]'::jsonb OR (flat_amount=0 AND commission_bps>0))
    );

-- The next sale sees the current count. Refunds and reviews leave past rates intact.
CREATE INDEX qualifying_partner_sales ON conversions(workspace_id,program_id,partner_id)
    WHERE review <> 'rejected' AND original_commission > 0 AND refunded < amount
      AND dispute IS DISTINCT FROM 'open';
