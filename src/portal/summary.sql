WITH partner AS (
    SELECT p.workspace_id,p.program_id,p.id,p.status,p.code,p.coupon,
           p.payout_method,p.payout_address,g.name,g.website,g.currency,g.terms,
           g.active AND p.workspace_id=ANY($6) AS active,
           g.hold_days,g.cookie_days,g.attribution,g.min_order,
           g.min_payout,g.recurrence_months,
           coalesce(p.commission_bps,g.commission_bps) AS commission_bps,
           CASE WHEN p.commission_bps IS NULL AND g.flat_amount=0 THEN g.tiers ELSE '[]'::jsonb END AS tiers,
           CASE WHEN p.commission_bps IS NULL THEN g.flat_amount ELSE 0 END AS flat_amount
    FROM partners p JOIN programs g ON (g.workspace_id,g.id)=(p.workspace_id,p.program_id)
    WHERE p.user_id=$1 AND p.id=$2
), visits AS (
    SELECT c.id,c.sub_id,c.visitor_id FROM clicks c JOIN partner p
      ON (c.workspace_id,c.partner_id)=(p.workspace_id,p.id)
    WHERE NOT c.bot
), sales AS (
    SELECT c.id,c.created_at,c.amount,c.refunded,c.currency,c.commission,c.status,
           c.hold_until,c.dispute,coalesce(v.sub_id,'') AS sub_id
    FROM ledger_commissions c JOIN partner p ON (c.workspace_id,c.partner_id)=(p.workspace_id,p.id)
    LEFT JOIN visits v ON v.id=c.click_id
), channels AS (
    SELECT coalesce(a.sub_id,b.sub_id) AS sub_id,coalesce(a.clicks,0) AS clicks,
           coalesce(b.sales,0) AS sales,coalesce(b.commission,0) AS commission
    FROM (SELECT sub_id,count(*) AS clicks FROM visits GROUP BY sub_id) a
    FULL JOIN (SELECT sub_id,count(*) AS sales,sum(commission) AS commission
               FROM sales GROUP BY sub_id) b USING (sub_id)
)
SELECT jsonb_build_object(
    'partner', to_jsonb(p) - 'workspace_id' - 'program_id',
    'balance', jsonb_build_object('pending',b.pending,'held',b.held,'payable',b.payable,'paid',b.paid),
    'traffic', jsonb_build_object(
        'clicks', (SELECT count(*) FROM visits),
        'visitors', (SELECT count(DISTINCT visitor_id) FROM visits),
        'leads', (SELECT count(*) FROM customers c
                  WHERE c.workspace_id=p.workspace_id AND c.partner_id=p.id AND c.is_lead),
        'sales', (SELECT count(*) FROM sales)
    ),
    'channels', ARRAY(SELECT to_jsonb(ch) FROM channels ch
                      ORDER BY commission DESC,clicks DESC,sub_id LIMIT 21 OFFSET $3),
    'commissions', ARRAY(SELECT to_jsonb(s) FROM sales s ORDER BY s.id DESC LIMIT 21 OFFSET $4),
    'payouts', ARRAY(SELECT jsonb_build_object('id',o.id,'amount',o.amount,'currency',o.currency,'created_at',o.created_at)
                     FROM payouts o WHERE o.workspace_id=p.workspace_id AND o.partner_id=p.id
                     ORDER BY o.id DESC LIMIT 21 OFFSET $5),
    'creatives', ARRAY(SELECT jsonb_build_object('title',a.title,'url',a.url,'description',a.description)
                       FROM creatives a WHERE a.workspace_id=p.workspace_id AND a.program_id=p.program_id
                          AND p.active AND p.status='approved' ORDER BY a.id DESC)
)
FROM partner p JOIN ledger_balances b ON (b.workspace_id,b.partner_id)=(p.workspace_id,p.id)
