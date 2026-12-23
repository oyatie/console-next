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
GRANT EXECUTE ON FUNCTION public.leave_period_closed(UUID, UUID, UUID, DATE, DATE)
    TO console_rt, console_leave_definer;

-- No request becomes approved for days inside a closed period, whichever command approves it.
CREATE OR REPLACE FUNCTION public.console_leave_request_eligibility_lock() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog'
    AS $$
DECLARE
    v_work_date DATE;
BEGIN
    IF OLD.status IS DISTINCT FROM NEW.status AND NEW.status = 'approved'
       AND public.leave_period_closed(NEW.org_id, NEW.subject_employee_id, NEW.branch_id,
                                      NEW.start_date, NEW.end_date) THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_decide.period_closed';
    END IF;
    IF OLD.status IS DISTINCT FROM NEW.status
       AND (OLD.status = 'approved' OR NEW.status = 'approved') THEN
        FOR v_work_date IN
            SELECT work_date::DATE
              FROM pg_catalog.generate_series(NEW.start_date, NEW.end_date, INTERVAL '1 day') AS work_date
             ORDER BY work_date
        LOOP
            PERFORM public.console_employee_day_eligibility_lock(
                NEW.org_id, NEW.subject_employee_id, v_work_date
            );
        END LOOP;
    END IF;
    RETURN NEW;
END;
$$;

-- A request filed before its work schedule existed carries no charge. The server sets
-- app.leave_charge_origin for the one transaction in which it records the charge the schedule now
-- gives: nobody judged it, so it names no resolver and the person who approves may be alone.
CREATE OR REPLACE FUNCTION leave_api.resolve_charge(p_org_id uuid, p_request_id uuid, p_resolver uuid, p_expected_version bigint, p_date_charges jsonb, p_calendar_revision_ref jsonb, p_policy_revision_ref jsonb, p_supporting_source_refs jsonb, p_trace_id text, p_span_id text) RETURNS TABLE(request_id uuid, request_version bigint, charge_version bigint, charge_micros bigint, server_digest text)
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog'
    SET row_security TO 'on'
    AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
    v_snapshot JSONB;
    v_units NUMERIC(16,6);
    v_digest TEXT;
    v_next_request BIGINT;
    v_next_charge BIGINT;
    v_resolution_id UUID := public.gen_random_uuid();
    v_computed BOOLEAN := COALESCE(pg_catalog.current_setting('app.leave_charge_origin', true), '') = 'schedule';
BEGIN
    PERFORM leave_api.assert_context(p_org_id, p_resolver, p_trace_id, p_span_id);
    SELECT * INTO v_request FROM public.leave_requests lr
     WHERE lr.org_id = p_org_id AND lr.id = p_request_id FOR UPDATE;
    IF NOT FOUND THEN RAISE EXCEPTION USING ERRCODE='P0001', MESSAGE='leave_resolve.not_found'; END IF;
    PERFORM leave_api.assert_manager(p_org_id, p_resolver, v_request.branch_id);
    IF v_request.status <> 'pending' THEN
        RAISE EXCEPTION USING ERRCODE='P0001', MESSAGE='leave_resolve.not_pending';
    END IF;
    IF v_request.request_version <> p_expected_version THEN
        RAISE EXCEPTION USING ERRCODE='40001', MESSAGE='leave_resolve.concurrent_modification';
    END IF;
    IF v_request.requester_user_id = p_resolver THEN
        RAISE EXCEPTION USING ERRCODE='42501', MESSAGE='leave_resolve.requester_forbidden';
    END IF;
    SELECT c.snapshot, c.charge_units, c.server_digest
      INTO v_snapshot, v_units, v_digest
      FROM leave_api.canonical_charge_snapshot(v_request.branch_id,
           v_request.leave_type, v_request.partial_day_period,
           v_request.start_date, v_request.end_date, p_date_charges,
           p_calendar_revision_ref, p_policy_revision_ref,
           p_supporting_source_refs) c;
    v_next_request := v_request.request_version + 1;
    v_next_charge := v_request.charge_version + 1;
    IF v_next_request <= v_request.request_version OR v_next_charge <= v_request.charge_version THEN
        RAISE EXCEPTION USING ERRCODE='22003', MESSAGE='leave_resolve.version_exhausted';
    END IF;
    INSERT INTO public.leave_charge_resolutions
        (id, org_id, request_id, charge_version, home_branch_id, charge_units,
         date_charges, calendar_revision_ref, policy_revision_ref,
         supporting_source_refs, snapshot, server_digest, resolution_origin,
         resolved_by, resolved_at)
    VALUES
        (v_resolution_id, p_org_id, p_request_id, v_next_charge, v_request.branch_id,
         v_units, p_date_charges, p_calendar_revision_ref, p_policy_revision_ref,
         p_supporting_source_refs, v_snapshot, v_digest,
         CASE WHEN v_computed THEN 'automated' ELSE 'manual' END,
         CASE WHEN v_computed THEN NULL ELSE p_resolver END, pg_catalog.statement_timestamp());
    UPDATE public.leave_requests
       SET charge_state='resolved', charge_review_reasons=ARRAY[]::TEXT[],
           charge_units=v_units, request_version=v_next_request,
           charge_version=v_next_charge,
           current_charge_resolution_id=v_resolution_id
     WHERE org_id=p_org_id AND id=p_request_id;
    INSERT INTO public.audit_events
        (actor, action, target_type, target_id, branch_id, before_snap, after_snap,
         trace_id, span_id, occurred_at, org_id)
    VALUES
        (p_resolver,'leave_request.charge_resolve','leave_request',p_request_id::TEXT,
         v_request.branch_id,
         pg_catalog.jsonb_build_object('charge_state',v_request.charge_state,
             'request_version',v_request.request_version,
             'charge_version',v_request.charge_version),
         pg_catalog.jsonb_build_object('charge_state','resolved',
             'request_version',v_next_request,'charge_version',v_next_charge,
             'charge_units',v_units,'server_digest',v_digest)
             || CASE WHEN v_computed THEN pg_catalog.jsonb_build_object('resolution_origin','automated')
                     ELSE '{}'::JSONB END,
         p_trace_id,p_span_id,pg_catalog.statement_timestamp(),p_org_id);
    RETURN QUERY SELECT p_request_id,v_next_request,v_next_charge,
        (v_units * 1000000)::BIGINT,v_digest;
END;
$$;
