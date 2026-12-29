// SPDX-License-Identifier: LicenseRef-Proprietary
//! The first phase of the list: every run the reader may see, with what decides its box.

pub(super) const PHASE1_SCAN_SQL: &str = concat!(
    "\
SELECT r.id, r.status, r.submitted_by, r.pay_group_id, \
       COALESCE(r.submitted_at, r.created_at) AS sort_at, \
       (d.maker_person IS NOT NULL AND d.checker_person IS NOT NULL AND COALESCE(cur.bound, true)) AS bound, \
       COALESCE(d.maker_person = d.checker_person, false) AS same_submitter, \
       COALESCE(cur.repeated, false) AS current_round_repeated, \
       COALESCE(any_r.participant, false) AS any_round_participant, \
       pending_step.assigned_user_id AS current_assigned_id, \
       pending_step.eligible_user_ids AS current_eligible_ids, \
       pending_step.role_key AS current_role_key, \
       (SELECT g.legal_entity_id FROM pay_groups g \
         WHERE g.org_id = r.org_id AND g.id = r.pay_group_id) AS pay_group_entity_id \
FROM payroll_draft_runs r \
CROSS JOIN LATERAL public.console_decision_people($1, r.submitted_by, $2) d \
LEFT JOIN LATERAL ( \
  SELECT bool_and(h.maker_person IS NOT NULL AND h.checker_person IS NOT NULL) AS bound, \
         bool_or(s.decided_by = $2 OR h.maker_person = h.checker_person) AS repeated \
  FROM payroll_run_approval_steps s \
  CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $2) h \
  WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision <> 'PENDING' \
    AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM payroll_run_approval_steps m \
                   WHERE m.org_id = r.org_id AND m.run_id = r.id) \
) cur ON true \
LEFT JOIN LATERAL ( \
  SELECT s.assigned_user_id, s.eligible_user_ids, s.role_key \
  FROM payroll_run_approval_steps s \
  WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision = 'PENDING' \
    AND s.step_kind IN ('APPROVE', 'AGREE') \
    AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM payroll_run_approval_steps m \
                   WHERE m.org_id = r.org_id AND m.run_id = r.id) \
  ORDER BY s.step_order ASC LIMIT 1 \
) pending_step ON true \
LEFT JOIN LATERAL ( \
  SELECT bool_or(s.decided_by = $2 OR h.maker_person = h.checker_person) AS participant \
  FROM payroll_run_approval_steps s \
  CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $2) h \
  WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision <> 'PENDING' \
) any_r ON true \
WHERE r.org_id = $1 AND r.submitted_by IS NOT NULL \
  AND r.status IN ('SUBMITTED', 'APPROVED', 'REJECTED', 'DISBURSEMENT_SCHEDULED', 'PAID', 'ISSUED') \
  AND (r.pay_group_id IS NULL OR r.pay_group_id = ANY($5::uuid[])) \
  AND ($3::uuid IS NULL OR r.id = $3) \
  AND ($4::text IS NULL OR strpos(lower(r.source_label || ' ' || ",
    console_payroll_adapter_postgres::run_name!("r"),
    " || ' ' || coalesce(to_char(r.attribution_month,'YYYY-MM'), '') || ' ' || r.id::text), lower($4)) > 0) \
ORDER BY COALESCE(r.submitted_at, r.created_at) DESC, r.id DESC"
);
