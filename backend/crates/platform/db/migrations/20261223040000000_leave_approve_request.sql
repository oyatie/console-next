-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

GRANT EXECUTE ON FUNCTION public.period_lock_effective(public.period_locks) TO console_leave_definer;
GRANT SELECT ON public.employee_pay_group_assignments TO console_leave_definer;

-- Whether a payroll lock or an attendance close covers any day of a person's leave. An unlocked
-- window reopens the attendance months under it, as it does for the attendance record itself.
-- `public` is on the path because period_lock_effective names its table without a schema.
CREATE FUNCTION public.leave_period_closed(
    p_org UUID, p_employee UUID, p_branch UUID, p_start DATE, p_end DATE
) RETURNS boolean LANGUAGE sql STABLE SET search_path = pg_catalog, public, pg_temp AS $$
    SELECT EXISTS (
        SELECT 1 FROM public.period_locks pl
         WHERE pl.org_id = p_org AND pl.domain = 'payroll'
           AND pl.period_start <= p_end AND pl.period_end >= p_start
           AND public.period_lock_effective(pl)
           AND (pl.pay_group_id IS NULL OR EXISTS (
               SELECT 1 FROM public.employee_pay_group_assignments a
                WHERE a.org_id = p_org AND a.employee_id = p_employee AND a.superseded_at IS NULL
                  AND a.pay_group_id = pl.pay_group_id
                  AND a.effective_from <= pl.period_end
                  AND (a.effective_to_exclusive IS NULL OR a.effective_to_exclusive > pl.period_start)))
    ) OR EXISTS (
        SELECT 1 FROM public.attendance_month_closes c
         WHERE c.org_id = p_org AND (c.branch_id IS NULL OR c.branch_id = p_branch)
           AND c.month <= p_end AND (c.month + INTERVAL '1 month')::date > p_start
           AND NOT EXISTS (
               SELECT 1 FROM public.period_locks pl
                WHERE pl.org_id = p_org AND pl.domain = 'payroll' AND pl.pay_group_id IS NULL
                  AND pl.period_start <= c.month
                  AND pl.period_end >= (c.month + INTERVAL '1 month - 1 day')::date)
    )
$$;
REVOKE ALL ON FUNCTION public.leave_period_closed(UUID, UUID, UUID, DATE, DATE) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.leave_period_closed(UUID, UUID, UUID, DATE, DATE)
    TO console_rt, console_leave_definer;

-- Approves a pending request. A request filed before its work schedule existed carries no charge; the
-- charge the schedule now gives is recorded as computed, in the same transaction, so the person who
-- approves is not also the person who set the charge by hand.
CREATE FUNCTION leave_api.approve_request(
    p_org_id UUID, p_request_id UUID, p_decider UUID, p_expected_version BIGINT, p_comment TEXT,
    p_date_charges JSONB, p_calendar_revision_ref JSONB, p_policy_revision_ref JSONB,
    p_supporting_source_refs JSONB, p_trace_id TEXT, p_span_id TEXT
) RETURNS TABLE(request_id UUID, request_version BIGINT, charge_version BIGINT, outcome TEXT)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp SET row_security = on AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
    v_expected BIGINT := p_expected_version;
    v_snapshot JSONB;
    v_units NUMERIC(16,6);
    v_digest TEXT;
    v_resolution_id UUID := public.gen_random_uuid();
BEGIN
    PERFORM leave_api.assert_context(p_org_id, p_decider, p_trace_id, p_span_id);
    SELECT * INTO v_request FROM public.leave_requests lr
     WHERE lr.org_id = p_org_id AND lr.id = p_request_id FOR UPDATE;
    IF FOUND AND v_request.status = 'pending' THEN
        IF public.leave_period_closed(p_org_id, v_request.subject_employee_id, v_request.branch_id,
                                      v_request.start_date, v_request.end_date) THEN
            RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_decide.period_closed';
        END IF;
        IF p_date_charges IS NOT NULL AND v_request.charge_state <> 'resolved' THEN
            IF v_expected IS NOT NULL AND v_request.request_version <> v_expected THEN
                RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'leave_decide.concurrent_modification';
            END IF;
            SELECT c.snapshot, c.charge_units, c.server_digest INTO v_snapshot, v_units, v_digest
              FROM leave_api.canonical_charge_snapshot(v_request.branch_id, v_request.leave_type,
                   v_request.partial_day_period, v_request.start_date, v_request.end_date, p_date_charges,
                   p_calendar_revision_ref, p_policy_revision_ref, p_supporting_source_refs) c;
            INSERT INTO public.leave_charge_resolutions
                (id, org_id, request_id, charge_version, home_branch_id, charge_units, date_charges,
                 calendar_revision_ref, policy_revision_ref, supporting_source_refs, snapshot,
                 server_digest, resolution_origin, resolved_by, resolved_at)
            VALUES
                (v_resolution_id, p_org_id, p_request_id, v_request.charge_version + 1, v_request.branch_id,
                 v_units, p_date_charges, p_calendar_revision_ref, p_policy_revision_ref,
                 p_supporting_source_refs, v_snapshot, v_digest, 'automated', NULL,
                 pg_catalog.statement_timestamp());
            v_expected := v_request.request_version + 1;
            UPDATE public.leave_requests
               SET charge_state = 'resolved', charge_review_reasons = ARRAY[]::TEXT[], charge_units = v_units,
                   request_version = v_expected, charge_version = v_request.charge_version + 1,
                   current_charge_resolution_id = v_resolution_id
             WHERE org_id = p_org_id AND id = p_request_id;
            INSERT INTO public.audit_events
                (actor, action, target_type, target_id, branch_id, before_snap, after_snap,
                 trace_id, span_id, occurred_at, org_id)
            VALUES
                (p_decider, 'leave_request.charge_resolve', 'leave_request', p_request_id::TEXT,
                 v_request.branch_id,
                 pg_catalog.jsonb_build_object('charge_state', v_request.charge_state,
                     'request_version', v_request.request_version, 'charge_version', v_request.charge_version),
                 pg_catalog.jsonb_build_object('charge_state', 'resolved', 'resolution_origin', 'automated',
                     'request_version', v_expected, 'charge_version', v_request.charge_version + 1,
                     'charge_units', v_units, 'server_digest', v_digest),
                 p_trace_id, p_span_id, pg_catalog.statement_timestamp(), p_org_id);
        END IF;
    END IF;
    RETURN QUERY SELECT d.request_id, d.request_version, d.charge_version, d.outcome
      FROM leave_api.decide_request(p_org_id, p_request_id, p_decider, v_expected, 'approve', p_comment,
                                    p_trace_id, p_span_id) d;
END;
$$;
ALTER FUNCTION leave_api.approve_request(UUID, UUID, UUID, BIGINT, TEXT, JSONB, JSONB, JSONB, JSONB, TEXT, TEXT)
    OWNER TO console_leave_definer;
REVOKE ALL ON FUNCTION leave_api.approve_request(UUID, UUID, UUID, BIGINT, TEXT, JSONB, JSONB, JSONB, JSONB, TEXT, TEXT)
    FROM PUBLIC;
GRANT EXECUTE ON FUNCTION leave_api.approve_request(UUID, UUID, UUID, BIGINT, TEXT, JSONB, JSONB, JSONB, JSONB, TEXT, TEXT)
    TO console_leave_cmd;
