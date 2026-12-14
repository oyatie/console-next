-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- migration-backfill: Backfill statutory track and leave period end on existing leave_promotions rows from their delivered inbox notices.
SET LOCAL lock_timeout = '2s';

ALTER TABLE leave_promotions
    ADD COLUMN track TEXT CHECK (track IS NULL OR (track IN ('annual', 'first_year_early', 'first_year_late')));
ALTER TABLE leave_promotions
    ADD COLUMN leave_period_end DATE;

COMMENT ON COLUMN leave_promotions.track IS
    'pd:none — statutory annual-leave promotion track under Labor Standards Act Article 61';
COMMENT ON COLUMN leave_promotions.leave_period_end IS
    'pd:none — last day of the annual-leave use period under Labor Standards Act Article 60(7)';

UPDATE leave_promotions
SET track = COALESCE(
        CASE
            WHEN d.source_id LIKE '%-first_year_early-%' THEN 'first_year_early'
            WHEN d.source_id LIKE '%-first_year_late-%' THEN 'first_year_late'
            ELSE NULL
        END,
        'annual'
    ),
    leave_period_end = COALESCE(
        CASE
            WHEN d.payload->>'leave_period_end' ~ '^\d{4}-\d{2}-\d{2}$'
                THEN (d.payload->>'leave_period_end')::date
            ELSE NULL
        END,
        make_date(EXTRACT(YEAR FROM (leave_promotions.created_at AT TIME ZONE 'Asia/Seoul'))::int, 12, 31)
    )
FROM inbox_docs d
WHERE d.id = leave_promotions.inbox_doc_id
  AND d.org_id = leave_promotions.org_id
  AND (leave_promotions.track IS NULL OR leave_promotions.leave_period_end IS NULL);
