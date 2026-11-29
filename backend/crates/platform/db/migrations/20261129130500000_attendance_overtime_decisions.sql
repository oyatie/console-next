-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Validate signed decision receipts while preserving existing approval inserts.
-- contract-of: 20261110043000000
-- Rollback: retain the additive evidence columns and continue using the previous reader.
SET LOCAL lock_timeout = '2s';

ALTER TABLE attendance_overtime_approvals
    ADD COLUMN decision_kind TEXT NOT NULL DEFAULT 'PRIOR_APPROVED',
    ADD COLUMN decision_reason TEXT,
    ADD COLUMN non_work JSONB,
    ADD COLUMN idempotency_key TEXT,
    ADD COLUMN request_fingerprint TEXT,
    ADD CONSTRAINT attendance_overtime_decision_kind_check
        CHECK (decision_kind IN ('PRIOR_APPROVED','PRIOR_REJECTED','POST_APPROVED','NOT_WORK')),
    ADD CONSTRAINT attendance_overtime_non_work_check CHECK (
        CASE WHEN decision_kind='NOT_WORK' AND cancels_id IS NULL THEN
            non_work IS NOT NULL AND jsonb_typeof(non_work)='object'
            AND non_work ?& ARRAY['entry_id','reason_code','evidence_ref','written_notice_on']
            AND (non_work->>'entry_id')::uuid IS NOT NULL
            AND coalesce(non_work->>'reason_code','') IN ('PERSONAL_PRESENCE','SHIFT_WAIT_NO_WORK','OTHER')
            AND coalesce(length(btrim(non_work->>'evidence_ref')),0) BETWEEN 1 AND 500
            AND coalesce((non_work->>'written_notice_on')::date BETWEEN work_date AND (recorded_at AT TIME ZONE 'Asia/Seoul')::date,false)
        ELSE non_work IS NULL END),
    ADD CONSTRAINT attendance_overtime_decision_receipt_check CHECK (
        (idempotency_key IS NULL AND request_fingerprint IS NULL AND decision_kind = 'PRIOR_APPROVED')
        OR (idempotency_key IS NOT NULL AND char_length(idempotency_key) BETWEEN 16 AND 200
            AND request_fingerprint IS NOT NULL AND request_fingerprint ~ '^[a-f0-9]{64}$'
            AND decision_reason IS NOT NULL AND char_length(btrim(decision_reason)) BETWEEN 1 AND 2000));
CREATE UNIQUE INDEX attendance_overtime_decision_replay_idx ON attendance_overtime_approvals(org_id,idempotency_key)
    WHERE idempotency_key IS NOT NULL;
COMMENT ON COLUMN attendance_overtime_approvals.decision_kind IS 'pd:personal — before-work approval or rejection, or after-work approval';
COMMENT ON COLUMN attendance_overtime_approvals.decision_reason IS 'pd:personal — recorded explanation of the decision or reversal';
COMMENT ON COLUMN attendance_overtime_approvals.idempotency_key IS 'pd:none — retry identifier';
COMMENT ON COLUMN attendance_overtime_approvals.request_fingerprint IS 'pd:none — replay integrity digest';
COMMENT ON COLUMN attendance_overtime_approvals.non_work IS 'pd:personal — linked attendance entry, disposition grounds, evidence reference and date of written worker notice';
