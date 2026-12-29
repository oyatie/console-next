-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

GRANT EXECUTE ON FUNCTION public.period_lock_effective(public.period_locks) TO console_leave_definer;
GRANT SELECT ON public.employee_pay_group_assignments, public.pay_groups TO console_leave_definer;

-- The pay groups that pay a person for a day: a group of the legal entity they are placed in that day pays
-- them when it is the only one there, or when they are in it that day.
CREATE FUNCTION public.employee_pay_groups_on(p_org UUID, p_employee UUID, p_day DATE)
RETURNS SETOF uuid LANGUAGE sql STABLE SET search_path = pg_catalog, pg_temp AS $$
    SELECT g.id FROM public.pay_groups g
      JOIN public.employment_assignments a ON a.org_id = g.org_id AND a.legal_entity_id = g.legal_entity_id
     WHERE a.org_id = p_org AND a.employee_id = p_employee AND a.superseded_at IS NULL
       AND a.valid_from <= p_day AND (a.valid_to IS NULL OR a.valid_to > p_day)
       AND (NOT EXISTS (SELECT 1 FROM public.pay_groups other WHERE other.org_id = g.org_id
                          AND other.legal_entity_id = g.legal_entity_id AND other.id <> g.id)
            OR EXISTS (SELECT 1 FROM public.employee_pay_group_assignments p
                        WHERE p.org_id = g.org_id AND p.employee_id = a.employee_id AND p.pay_group_id = g.id
                          AND p.superseded_at IS NULL AND p.effective_from <= p_day
                          AND (p.effective_to_exclusive IS NULL OR p.effective_to_exclusive > p_day)))
$$;
GRANT EXECUTE ON FUNCTION public.employee_pay_groups_on(UUID, UUID, DATE) TO console_rt, console_leave_definer;

-- The branch whose attendance close covers a person's day: where they were placed that day, as for the
-- attendance record itself; p_branch stands in for a day with no placement.
CREATE FUNCTION public.leave_day_branch(p_org UUID, p_employee UUID, p_branch UUID, p_day DATE)
RETURNS uuid LANGUAGE sql STABLE SET search_path = pg_catalog, pg_temp AS $$
    SELECT COALESCE((
        SELECT w.default_branch_id FROM public.employment_assignments a
          JOIN public.workplaces w ON w.org_id = a.org_id AND w.id = a.workplace_id
         WHERE a.org_id = p_org AND a.employee_id = p_employee AND a.superseded_at IS NULL
           AND a.valid_from <= p_day AND (a.valid_to IS NULL OR a.valid_to > p_day)
         LIMIT 1), p_branch)
$$;
GRANT EXECUTE ON FUNCTION public.leave_day_branch(UUID, UUID, UUID, DATE) TO console_rt, console_leave_definer;

-- Whether a payroll lock or an attendance close covers any day of a person's leave, up to their last day
-- of work. An unlocked window reopens the attendance months under it. `public` is on the path because
-- period_lock_effective names its table without a schema.
CREATE FUNCTION public.leave_period_closed(
    p_org UUID, p_employee UUID, p_branch UUID, p_start DATE, p_end DATE
) RETURNS boolean LANGUAGE sql STABLE SET search_path = pg_catalog, public, pg_temp AS $$
    WITH leave AS (
        SELECT LEAST(p_end, (SELECT e.exit_on FROM public.employees e
                              WHERE e.org_id = p_org AND e.id = p_employee)) AS last
    )
    SELECT EXISTS (
        SELECT 1 FROM public.period_locks pl, leave
         WHERE pl.org_id = p_org AND pl.domain = 'payroll'
           AND pl.period_start <= leave.last AND pl.period_end >= p_start
           AND public.period_lock_effective(pl)
           AND (pl.pay_group_id IS NULL OR EXISTS (
               SELECT 1 FROM generate_series(GREATEST(p_start, pl.period_start),
                          LEAST(leave.last, pl.period_end), INTERVAL '1 day') day
                WHERE pl.pay_group_id IN (SELECT public.employee_pay_groups_on(p_org, p_employee, day::date))))
    ) OR EXISTS (
        SELECT 1 FROM public.attendance_month_closes c, leave
         WHERE c.org_id = p_org
           AND c.month <= leave.last AND (c.month + INTERVAL '1 month')::date > p_start
           AND (c.branch_id IS NULL OR EXISTS (
               SELECT 1 FROM generate_series(GREATEST(p_start, c.month),
                          LEAST(leave.last, (c.month + INTERVAL '1 month - 1 day')::date), INTERVAL '1 day') day
                WHERE c.branch_id = public.leave_day_branch(p_org, p_employee, p_branch, day::date)))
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

-- The governed exception on which the only person who can decide leave approved their own.
ALTER TABLE public.leave_requests ADD COLUMN sole_holder_exception_id UUID;
COMMENT ON COLUMN public.leave_requests.sole_holder_exception_id IS
    'pd:none — governed sole-holder exception that let the applicant approve their own leave';
GRANT SELECT (id, org_id, rule_code, subject_type, subject_id, requested_by, fallback_kind, consumed_at)
    ON public.governed_exceptions TO console_leave_definer;

-- Whether p_exception is the spent sole-holder exception p_decider recorded for this very request.
CREATE FUNCTION public.leave_sole_holder_receipt(
    p_org UUID, p_request UUID, p_decider UUID, p_exception UUID
) RETURNS boolean LANGUAGE sql STABLE SET search_path = pg_catalog, pg_temp AS $$
    SELECT EXISTS (
        SELECT 1 FROM public.governed_exceptions e
         WHERE e.org_id = p_org AND e.id = p_exception
           AND e.rule_code = 'LEAVE_SOLE_HOLDER' AND e.subject_type = 'LEAVE_REQUEST'
           AND e.subject_id = p_request AND e.requested_by = p_decider
           AND e.fallback_kind = 'SOLE_HOLDER' AND e.consumed_at IS NOT NULL)
$$;
GRANT EXECUTE ON FUNCTION public.leave_sole_holder_receipt(UUID, UUID, UUID, UUID)
    TO console_rt, console_leave_definer;

-- A request filed before its work schedule existed carries no charge, and one filed before the schedule
-- or a holiday changed carries an old one. The server sets app.leave_charge_origin for the one
-- transaction in which it records the charge the schedule gives now: nobody judged it, so it names no
-- resolver and the person who approves may be alone.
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
    IF v_request.requester_user_id = p_resolver
       AND NOT (v_computed AND public.leave_sole_holder_receipt(p_org_id, p_request_id, p_resolver,
                    NULLIF(pg_catalog.current_setting('app.leave_sole_holder_exception', true), '')::UUID)) THEN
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

-- A request for more days than are left, or for days that cost nothing any more, may be rejected or
-- returned, so it does not stay open for good; the leave a person has is still never refused. What nobody
-- can approve as it stands for another reason, a closed period, days without a schedule or a balance nobody
-- entered, can only be returned. The only holder of the decision approves their own leave on their spent
-- exception.
CREATE OR REPLACE FUNCTION leave_api.decide_request(p_org_id uuid, p_request_id uuid, p_decider uuid, p_expected_version bigint, p_decision text, p_comment text, p_trace_id text, p_span_id text)
 RETURNS TABLE(request_id uuid, request_version bigint, charge_version bigint, outcome text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO 'pg_catalog'
 SET row_security TO 'on'
AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
    v_resolution public.leave_charge_resolutions%ROWTYPE;
    v_new_version BIGINT;
    v_new_status TEXT;
    v_ledger_before JSONB;
    v_ledger_after JSONB;
    v_work_date DATE;
    v_headcount INT;
    v_already_out INT;
    v_minimum_on_duty INT := 1;
    v_projected BIGINT;
    v_grounds TEXT;
    v_evidence JSONB;
    v_exercises INT;
    v_leave_year INT;
    v_exception UUID := NULLIF(pg_catalog.current_setting('app.leave_sole_holder_exception', true), '')::UUID;
BEGIN
    PERFORM leave_api.assert_context(p_org_id,p_decider,p_trace_id,p_span_id);
    IF p_decision NOT IN ('approve','time_change','reject','return')
       OR (p_decision = 'time_change' AND NULLIF(pg_catalog.btrim(p_comment),'') IS NULL)
       OR (p_comment IS NOT NULL AND char_length(pg_catalog.btrim(p_comment)) > 500) THEN
        RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='leave_decide.invalid_decision';
    END IF;
    SELECT * INTO v_request FROM public.leave_requests lr
     WHERE lr.org_id=p_org_id AND lr.id=p_request_id FOR UPDATE;
    IF NOT FOUND THEN RAISE EXCEPTION USING ERRCODE='P0001', MESSAGE='leave_decide.not_found'; END IF;
    PERFORM leave_api.assert_manager(p_org_id,p_decider,v_request.branch_id);
    IF v_request.status <> 'pending' THEN
        RAISE EXCEPTION USING ERRCODE='P0001', MESSAGE='leave_decide.not_pending';
    END IF;
    IF p_expected_version IS NOT NULL
       AND v_request.request_version <> p_expected_version THEN
        RAISE EXCEPTION USING ERRCODE='40001', MESSAGE='leave_decide.concurrent_modification';
    END IF;
    IF NOT (p_decision='approve'
            AND public.leave_sole_holder_receipt(p_org_id,p_request_id,p_decider,v_exception)) THEN
        v_exception := NULL;
    END IF;
    IF v_request.requester_user_id=p_decider AND v_exception IS NULL THEN
        RAISE EXCEPTION USING ERRCODE='42501', MESSAGE='leave_decide.requester_forbidden';
    END IF;

    IF p_decision='approve' THEN
        IF v_request.current_charge_resolution_id IS NOT NULL THEN
            PERFORM pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(v_request.current_charge_resolution_id::TEXT, 166));
            SELECT * INTO v_resolution FROM public.leave_charge_resolutions r
             WHERE r.org_id=p_org_id AND r.id=v_request.current_charge_resolution_id
               AND r.request_id=p_request_id;
        END IF;
        IF v_request.charge_state <> 'resolved' OR NOT FOUND
           OR v_resolution.home_branch_id IS DISTINCT FROM v_request.branch_id
           OR v_resolution.charge_units IS DISTINCT FROM v_request.charge_units
           OR v_resolution.charge_version IS DISTINCT FROM v_request.charge_version THEN
            INSERT INTO public.audit_events
                (actor,action,target_type,target_id,branch_id,before_snap,after_snap,
                 trace_id,span_id,occurred_at,org_id)
            VALUES
                (p_decider,'leave_request.approval_blocked','leave_request',p_request_id::TEXT,
                 v_request.branch_id,
                 pg_catalog.jsonb_build_object('status',v_request.status,
                    'charge_state',v_request.charge_state,
                    'request_version',v_request.request_version,
                    'charge_version',v_request.charge_version),
                 pg_catalog.jsonb_build_object('outcome','blocked_no_mutation'),
                 p_trace_id,p_span_id,pg_catalog.statement_timestamp(),p_org_id);
            RETURN QUERY SELECT p_request_id,v_request.request_version,
                v_request.charge_version,'charge_review_required'::TEXT;
            RETURN;
        END IF;
        IF v_resolution.resolved_by=p_decider THEN
            RAISE EXCEPTION USING ERRCODE='42501', MESSAGE='leave_decide.resolver_forbidden';
        END IF;
        FOR v_work_date IN
            SELECT work_date::DATE
              FROM pg_catalog.generate_series(v_request.start_date, v_request.end_date, INTERVAL '1 day') AS work_date
             ORDER BY work_date
        LOOP
            PERFORM public.console_employee_day_eligibility_lock(
                v_request.org_id, v_request.subject_employee_id, v_work_date
            );
        END LOOP;
        SELECT pg_catalog.jsonb_build_object('leave_used',e.leave_used,
                   'leave_remaining',e.leave_remaining)
          INTO v_ledger_before
          FROM public.employees e
         WHERE e.org_id=p_org_id AND e.id=v_request.subject_employee_id
         FOR NO KEY UPDATE;
        IF NOT FOUND THEN
            RAISE EXCEPTION USING ERRCODE='P0001', MESSAGE='leave_decide.employee_not_found';
        END IF;
        IF v_ledger_before->>'leave_remaining' IS NULL THEN
            RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='leave_decide.balance_unknown';
        END IF;
        UPDATE public.employees e
           SET leave_used=COALESCE(e.leave_used,0)+v_resolution.charge_units,
               leave_remaining=e.leave_remaining-v_resolution.charge_units,
               updated_at=pg_catalog.now()
         WHERE e.org_id=p_org_id AND e.id=v_request.subject_employee_id
           AND e.leave_remaining>=v_resolution.charge_units
        RETURNING pg_catalog.jsonb_build_object('leave_used',e.leave_used,
                    'leave_remaining',e.leave_remaining) INTO v_ledger_after;
        IF NOT FOUND THEN
            RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='leave_decide.insufficient_balance';
        END IF;
    ELSIF p_decision='time_change' THEN
        -- Decided from who is on duty (domain::judge_time_change_eligibility).
        -- Headcount is ACTIVE roster only — EXITED rows retaining home_branch_id
        -- must not inflate coverage and refuse a real shortfall.
        SELECT count(*)::INT INTO v_headcount
          FROM public.employees e
         WHERE e.org_id = p_org_id
           AND e.home_branch_id = v_request.branch_id
           AND e.employment_status = 'ACTIVE';
        SELECT count(DISTINCT lr.subject_employee_id)::INT INTO v_already_out
          FROM public.leave_requests lr
         WHERE lr.org_id = p_org_id
           AND lr.branch_id = v_request.branch_id
           AND lr.status = 'approved'
           AND lr.subject_employee_id IS DISTINCT FROM v_request.subject_employee_id
           AND lr.start_date <= v_request.end_date
           AND lr.end_date >= v_request.start_date;
        v_projected := v_headcount::BIGINT - v_already_out::BIGINT - 1;
        v_evidence := pg_catalog.jsonb_build_object(
            'headcount', v_headcount,
            'already_out', v_already_out,
            'minimum_on_duty', v_minimum_on_duty,
            'projected_available', v_projected
        );
        IF v_headcount = 0 OR v_projected >= v_minimum_on_duty THEN
            RAISE EXCEPTION USING ERRCODE='22023',
                MESSAGE='leave_decide.time_change_ineligible';
        END IF;
        v_grounds := 'branch_coverage_shortfall';
    ELSE
        -- kr_labor_guardrails_guard says when it is admitted; the record keeps the figures it goes by.
        SELECT pg_catalog.jsonb_build_object('leave_used',e.leave_used,'leave_remaining',e.leave_remaining,
                   'charge_units',CASE pg_catalog.current_setting('app.leave_charge_origin', true)
                                       WHEN 'no_workday' THEN 0 WHEN 'unknown' THEN NULL
                                       ELSE v_request.charge_units END,
                   'period_closed',public.leave_period_closed(p_org_id, e.id, v_request.branch_id,
                                       v_request.start_date, v_request.end_date))
          INTO v_ledger_before
          FROM public.employees e
         WHERE e.org_id=p_org_id AND e.id=v_request.subject_employee_id;
    END IF;

    v_new_version := v_request.request_version + 1;
    IF v_new_version <= v_request.request_version THEN
        RAISE EXCEPTION USING ERRCODE='22003', MESSAGE='leave_decide.version_exhausted';
    END IF;
    v_new_status := CASE p_decision WHEN 'approve' THEN 'approved' WHEN 'reject' THEN 'rejected'
                         WHEN 'return' THEN 'returned' ELSE 'time_change_consult' END;
    UPDATE public.leave_requests
       SET status=v_new_status, decided_by=p_decider, decided_at=pg_catalog.statement_timestamp(),
           decision_comment=NULLIF(pg_catalog.btrim(p_comment),''),
           charge_state=CASE WHEN p_decision='approve' THEN charge_state ELSE 'not_required' END,
           charge_review_reasons=CASE WHEN p_decision='approve' THEN charge_review_reasons ELSE ARRAY[]::TEXT[] END,
           charge_units=CASE WHEN p_decision='approve' THEN charge_units ELSE NULL END,
           current_charge_resolution_id=CASE WHEN p_decision='approve' THEN current_charge_resolution_id ELSE NULL END,
           time_change_grounds=CASE WHEN p_decision='time_change' THEN v_grounds ELSE NULL END,
           time_change_evidence=CASE WHEN p_decision='time_change' THEN v_evidence ELSE NULL END,
           sole_holder_exception_id=v_exception,
           request_version=v_new_version
     WHERE org_id=p_org_id AND id=p_request_id;
    INSERT INTO public.audit_events
        (actor,action,target_type,target_id,branch_id,before_snap,after_snap,
         trace_id,span_id,occurred_at,org_id)
    VALUES
        (p_decider,'leave_request.decide','leave_request',p_request_id::TEXT,
         v_request.branch_id,
         pg_catalog.jsonb_build_object('status',v_request.status,
             'charge_state',v_request.charge_state,
             'request_version',v_request.request_version,
             'charge_version',v_request.charge_version,
             'ledger',v_ledger_before),
         pg_catalog.jsonb_build_object('status',v_new_status,'decision',p_decision,
             'request_version',v_new_version,
             'charge_version',v_request.charge_version,'ledger',v_ledger_after,
             'time_change_grounds',v_grounds,
             'time_change_evidence',v_evidence)
             || CASE WHEN v_exception IS NULL THEN '{}'::JSONB
                     ELSE pg_catalog.jsonb_build_object('sole_holder_exception_id',v_exception) END,
         p_trace_id,p_span_id,pg_catalog.statement_timestamp(),p_org_id);

    IF p_decision = 'time_change' THEN
        v_leave_year := pg_catalog.date_part('year', v_request.start_date)::INT;
        SELECT count(*)::INT INTO v_exercises
          FROM public.leave_requests lr
         WHERE lr.org_id = p_org_id
           AND lr.subject_employee_id = v_request.subject_employee_id
           AND lr.status = 'time_change_consult'
           AND pg_catalog.date_part('year', lr.start_date)::INT = v_leave_year;
        IF v_exercises >= 2 THEN
            INSERT INTO public.audit_events
                (actor,action,target_type,target_id,branch_id,before_snap,after_snap,
                 trace_id,span_id,occurred_at,org_id)
            VALUES
                (p_decider,'leave_request.time_change_repeat_audit','leave_request',
                 p_request_id::TEXT, v_request.branch_id,
                 pg_catalog.jsonb_build_object('leave_year', v_leave_year),
                 pg_catalog.jsonb_build_object(
                    'subject_employee_id', v_request.subject_employee_id,
                    'leave_year', v_leave_year,
                    'exercises_in_leave_year', v_exercises,
                    'audit_flag', true,
                    'grounds', v_grounds
                 ),
                 p_trace_id,p_span_id,pg_catalog.statement_timestamp(),p_org_id);
        END IF;
    END IF;

    RETURN QUERY SELECT p_request_id,v_new_version,v_request.charge_version,'decided'::TEXT;
END;
$$;

-- Leave a person has is not refused. Days beyond their balance are not leave they have, and neither are
-- days nobody works any more. What nothing can approve as it stands is returned: leave in a closed period,
-- on days whose cost nobody knows, or of a person whose balance nobody entered. Only the leave commands can
-- say what the days cost now (app.leave_charge_origin).
CREATE OR REPLACE FUNCTION leave_api.kr_labor_guardrails_guard() RETURNS trigger
    LANGUAGE plpgsql SET search_path TO 'pg_catalog' AS $$
DECLARE
    v_origin TEXT := CASE WHEN current_user = 'console_leave_definer'
                          THEN pg_catalog.current_setting('app.leave_charge_origin', true) END;
    v_left NUMERIC;
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.reason IS NOT NULL THEN
            RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'leave_write.kr_annual_no_reason';
        END IF;
        IF NEW.status IN ('returned', 'rejected') THEN
            RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'leave_write.kr_no_refusal';
        END IF;
    ELSIF TG_OP = 'UPDATE' THEN
        IF NEW.reason IS NOT NULL AND NEW.reason IS DISTINCT FROM OLD.reason THEN
            RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'leave_write.kr_annual_no_reason';
        END IF;
        IF NEW.status IN ('returned', 'rejected') AND NEW.status IS DISTINCT FROM OLD.status THEN
            SELECT e.leave_remaining INTO v_left FROM public.employees e
             WHERE e.org_id = NEW.org_id AND e.id = NEW.subject_employee_id;
            IF NOT COALESCE((OLD.charge_state = 'resolved' AND v_left < OLD.charge_units)
                    OR v_origin = 'no_workday', false)
               AND NOT (NEW.status = 'returned' AND (v_left IS NULL OR COALESCE(v_origin = 'unknown', false)
                    OR public.leave_period_closed(NEW.org_id, NEW.subject_employee_id, NEW.branch_id,
                                                  NEW.start_date, NEW.end_date))) THEN
                RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'leave_write.kr_no_refusal';
            END IF;
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

-- Two people decide leave, or its only holder alone on the exception they recorded for it.
CREATE OR REPLACE FUNCTION leave_api.person_sod_guard() RETURNS trigger
    LANGUAGE plpgsql SET search_path TO 'pg_catalog' AS $$
BEGIN
    IF NEW.sole_holder_exception_id IS NOT NULL THEN
        IF NOT public.leave_sole_holder_receipt(NEW.org_id, NEW.id, NEW.decided_by, NEW.sole_holder_exception_id) THEN
            RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'leave_decide.requester_forbidden';
        END IF;
    ELSIF NEW.decided_by IS NOT NULL THEN
        PERFORM public.console_require_independent_people(NEW.org_id,NEW.requester_user_id,NEW.decided_by,'leave','leave_decide.requester_forbidden');
    END IF;
    RETURN NEW;
END;
$$;
