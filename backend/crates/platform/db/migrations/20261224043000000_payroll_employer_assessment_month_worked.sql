-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- migration-backfill: An employer premium already declared is held by the month its run's base period ends in, no longer by the month the run is named after; N-1 asks for a new declaration where the two differ.
SET LOCAL lock_timeout = '2s';

-- A group that pays last month's work held each premium one month late. Left there, the first
-- run declared under the new month is refused, since the finished run before it holds that
-- month and can no longer be declared again. The held months are taken off first and set again
-- after, so that the runs of consecutive months do not collide on the way.
-- The declared receipts keep the month they were declared with.
UPDATE payroll_draft_lines
   SET employer_assessment_month = NULL
  FROM payroll_draft_runs r
 WHERE (r.org_id, r.id) = (payroll_draft_lines.org_id, payroll_draft_lines.run_id)
   AND calculation_status <> 'VOID'
   AND employer_assessment_month <> date_trunc('month', r.period_end)::date;

-- Two runs that paid the same month's work under two names: the first keeps the month.
UPDATE payroll_draft_lines
   SET employer_assessment_month = claim.month
  FROM (
    SELECT DISTINCT ON (l.org_id, l.employee_id, l.employer_assessment_entity_id,
                        l.employer_assessment_workplace_id, worked.month)
           l.id, worked.month
      FROM payroll_draft_lines l
      JOIN payroll_draft_runs r ON (r.org_id, r.id) = (l.org_id, l.run_id)
     CROSS JOIN LATERAL (SELECT date_trunc('month', r.period_end)::date AS month) worked
     WHERE l.employer_assessment_month IS NULL
       AND l.employer_assessment_entity_id IS NOT NULL
       AND l.calculation_status <> 'VOID'
       AND NOT EXISTS (
           SELECT 1 FROM payroll_draft_lines held
            WHERE (held.org_id, held.employee_id, held.employer_assessment_entity_id,
                   held.employer_assessment_workplace_id, held.employer_assessment_month)
                = (l.org_id, l.employee_id, l.employer_assessment_entity_id,
                   l.employer_assessment_workplace_id, worked.month)
              AND held.calculation_status <> 'VOID')
     ORDER BY l.org_id, l.employee_id, l.employer_assessment_entity_id,
              l.employer_assessment_workplace_id, worked.month, r.created_at, l.id
  ) claim
 WHERE payroll_draft_lines.id = claim.id;
