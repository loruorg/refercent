WITH scope AS (
    SELECT g.id, g.currency
    FROM programs g WHERE g.workspace_id=$1
      AND ($2::uuid IS NULL OR g.id=$2)
      AND ($3::uuid IS NULL OR EXISTS (
        SELECT FROM partners p WHERE p.workspace_id=$1 AND p.id=$3 AND p.program_id=g.id
      ))
), settings AS (
    SELECT coalesce($4::text, min(currency), 'USD') AS currency,
           coalesce(array_agg(DISTINCT currency ORDER BY currency),'{}') AS currencies,
           (now() AT TIME ZONE 'UTC')::date - ($5::integer - 1) AS start_day
    FROM scope
), selected AS (
    SELECT p.id,p.name,p.code,p.program_id
    FROM partners p JOIN scope s ON s.id=p.program_id
    JOIN settings t ON t.currency=s.currency
    WHERE p.workspace_id=$1 AND ($3 IS NULL OR p.id=$3)
), activity AS (
    SELECT c.created_at,c.partner_id,c.visitor_id,1 AS clicks,0 AS leads,0 AS sales,
           0::bigint AS revenue,0::bigint AS commission,0::bigint AS pending,
           0::bigint AS approved,0::bigint AS paid,0::bigint AS refunds
    FROM clicks c WHERE c.workspace_id=$1 AND NOT c.bot
    UNION ALL
    SELECT c.created_at,c.partner_id,NULL,0,1,0,0,0,0,0,0,0
    FROM customers c WHERE c.workspace_id=$1 AND c.is_lead
    UNION ALL
    SELECT c.created_at,c.partner_id,NULL,0,0,1,c.amount-c.refunded,c.commission,
           CASE WHEN c.status='pending' THEN c.commission ELSE 0 END,
           CASE WHEN c.status='approved' THEN c.commission ELSE 0 END,0,c.refunded
    FROM ledger_commissions c WHERE c.workspace_id=$1
    UNION ALL
    SELECT p.created_at,p.partner_id,NULL,0,0,0,0,0,0,0,p.amount,0
    FROM payouts p WHERE p.workspace_id=$1
), summary AS (
    SELECT (a.created_at AT TIME ZONE 'UTC')::date AS day,a.partner_id,
           coalesce(sum(clicks),0) AS clicks,count(DISTINCT a.visitor_id) AS visitors,
           coalesce(sum(leads),0) AS leads,coalesce(sum(sales),0) AS sales,
           coalesce(sum(revenue),0) AS revenue,coalesce(sum(commission),0) AS commission,
           coalesce(sum(pending),0) AS pending,coalesce(sum(approved),0) AS approved,
           coalesce(sum(paid),0) AS paid,coalesce(sum(refunds),0) AS refunds
    FROM activity a JOIN selected p ON p.id=a.partner_id
    WHERE a.created_at >= (SELECT start_day::timestamp AT TIME ZONE 'UTC' FROM settings)
    GROUP BY GROUPING SETS ((),(day),(a.partner_id))
)
SELECT jsonb_build_object(
    'currency',t.currency,'currencies',t.currencies,
    'totals',(SELECT to_jsonb(s)-'day'-'partner_id' FROM summary s WHERE s.partner_id IS NULL AND s.day IS NULL),
    'daily',ARRAY(
        SELECT jsonb_build_object('day',t.start_day+i,'clicks',coalesce(s.clicks,0),
            'leads',coalesce(s.leads,0),'sales',coalesce(s.sales,0),
            'revenue',coalesce(s.revenue,0),'commission',coalesce(s.commission,0))
        FROM generate_series(0,$5-1) i LEFT JOIN summary s ON s.day=t.start_day+i ORDER BY i
    ),
    'partners',ARRAY(
        SELECT to_jsonb(s)-'day' || jsonb_build_object('name',p.name,'code',p.code,'program_id',p.program_id)
        FROM summary s JOIN selected p ON p.id=s.partner_id
        ORDER BY s.revenue DESC,s.clicks DESC,p.id LIMIT 100
    )
) FROM settings t
