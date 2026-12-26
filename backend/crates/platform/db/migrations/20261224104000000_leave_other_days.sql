-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Records one question about other days beside a leave request that waits; an older binary neither reads nor writes it, and every write it makes still satisfies the checks.
-- contract-of: 0166
SET LOCAL lock_timeout = '2s';

-- An approver may ask once, while the request waits, whether another day would do. The request keeps waiting
-- as it is: the applicant answers by keeping their days or by moving, which withdraws it and files the new
-- days. The release before neither reads nor writes any of this.
ALTER TABLE public.leave_requests
    ADD COLUMN other_days_asked_by UUID,
    ADD COLUMN other_days_asked_at TIMESTAMPTZ,
    ADD COLUMN other_days_start DATE,
    ADD COLUMN other_days_end DATE,
    ADD COLUMN other_days_message TEXT,
    ADD COLUMN other_days_kept_at TIMESTAMPTZ,
    ADD COLUMN moved_from UUID,
    ADD CONSTRAINT leave_requests_other_days CHECK (
        (other_days_asked_by IS NULL) = (other_days_asked_at IS NULL)
        AND (other_days_start IS NULL) = (other_days_end IS NULL)
        AND (other_days_start IS NULL OR other_days_start <= other_days_end)
        AND (other_days_message IS NULL OR char_length(other_days_message) <= 500)
        AND (other_days_asked_at IS NOT NULL
             OR (other_days_start IS NULL AND other_days_message IS NULL AND other_days_kept_at IS NULL))
        AND moved_from IS DISTINCT FROM id) NOT VALID,
    ADD CONSTRAINT leave_requests_moved_from_tenant
        FOREIGN KEY (moved_from, org_id) REFERENCES public.leave_requests(id, org_id) NOT VALID;
CREATE UNIQUE INDEX leave_requests_moved_from_once ON public.leave_requests(moved_from) WHERE moved_from IS NOT NULL;
COMMENT ON COLUMN public.leave_requests.other_days_asked_by IS 'pd:personal — account that asked for another day; row identifies subject employee';
COMMENT ON COLUMN public.leave_requests.other_days_asked_at IS 'pd:personal — when another day was asked for; row identifies subject employee';
COMMENT ON COLUMN public.leave_requests.other_days_start IS 'pd:personal — first day the approver suggested; row identifies subject employee';
COMMENT ON COLUMN public.leave_requests.other_days_end IS 'pd:personal — last day the approver suggested; row identifies subject employee';
COMMENT ON COLUMN public.leave_requests.other_days_message IS 'pd:personal — message from the approver to the applicant; row identifies subject employee';
COMMENT ON COLUMN public.leave_requests.other_days_kept_at IS 'pd:personal — when the applicant kept their days; row identifies subject employee';
COMMENT ON COLUMN public.leave_requests.moved_from IS 'pd:none — the withdrawn request these days replace';

-- Raises what filing p_start to p_end in the place of a request would be refused for, and says nothing
-- otherwise. A balance nobody entered refuses nothing here, as in filing.
CREATE FUNCTION leave_api.check_other_days(
    p_org_id UUID, p_request_id UUID, p_start DATE, p_end DATE, p_charge_micros BIGINT
) RETURNS void LANGUAGE plpgsql STABLE SECURITY DEFINER
    SET search_path TO 'pg_catalog' SET row_security TO 'on' AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
    v_branch UUID;
    v_left NUMERIC;
BEGIN
    SELECT * INTO v_request FROM public.leave_requests lr WHERE lr.org_id = p_org_id AND lr.id = p_request_id;
    IF NOT FOUND THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_decide.not_found';
    END IF;
    IF p_start = v_request.start_date AND p_end = v_request.end_date THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_other_days.same';
    END IF;
    SELECT e.home_branch_id, e.leave_remaining INTO v_branch, v_left
      FROM public.employees e WHERE e.org_id = p_org_id AND e.id = v_request.subject_employee_id;
    IF EXISTS (
        SELECT 1 FROM public.leave_requests lr
         WHERE lr.org_id = p_org_id AND lr.id <> p_request_id
           AND lr.subject_employee_id = v_request.subject_employee_id
           AND lr.status IN ('pending', 'approved')
           AND lr.start_date <= p_end AND lr.end_date >= p_start
           AND NOT (v_request.leave_type = 'half_day' AND lr.leave_type = 'half_day'
                    AND lr.partial_day_period IS DISTINCT FROM v_request.partial_day_period)
    ) THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_create.overlapping_request';
    END IF;
    IF public.leave_period_closed(p_org_id, v_request.subject_employee_id,
                                  COALESCE(v_branch, v_request.branch_id), p_start, p_end) THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_create.period_closed';
    END IF;
    IF v_left * 1000000 < p_charge_micros THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_decide.insufficient_balance';
    END IF;
END;
$$;

-- Asks, for somebody who may decide the request. It decides nothing.
CREATE FUNCTION leave_api.ask_other_days(
    p_org_id UUID, p_request_id UUID, p_asker UUID, p_expected_version BIGINT, p_start DATE, p_end DATE,
    p_charge_micros BIGINT, p_message TEXT, p_trace_id TEXT, p_span_id TEXT
) RETURNS BIGINT LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog' SET row_security TO 'on' AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
    v_today DATE := (pg_catalog.now() AT TIME ZONE 'Asia/Seoul')::DATE;
BEGIN
    -- assert_context sets the tenant it is given, so the caller's own is compared first.
    IF p_org_id::TEXT IS DISTINCT FROM pg_catalog.current_setting('app.current_org', true) THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_decide.not_found';
    END IF;
    PERFORM leave_api.assert_context(p_org_id, p_asker, p_trace_id, p_span_id);
    SELECT * INTO v_request FROM public.leave_requests lr
     WHERE lr.org_id = p_org_id AND lr.id = p_request_id FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_decide.not_found';
    END IF;
    PERFORM leave_api.assert_manager(p_org_id, p_asker, v_request.branch_id);
    PERFORM public.console_require_independent_people(
        p_org_id, v_request.requester_user_id, p_asker, 'leave', 'leave_decide.requester_forbidden');
    IF v_request.status <> 'pending' OR v_request.request_version IS DISTINCT FROM p_expected_version THEN
        RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'leave_decide.concurrent_modification';
    END IF;
    IF v_request.other_days_asked_at IS NOT NULL THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_other_days.already_asked';
    END IF;
    IF v_request.start_date < v_today THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_other_days.first_day_passed';
    END IF;
    IF NOT public.leave_applicant_can_answer(p_org_id, p_request_id) THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_other_days.nobody_to_answer';
    END IF;
    IF p_start IS NOT NULL THEN
        IF p_start < v_today THEN
            RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_other_days.past';
        END IF;
        PERFORM leave_api.check_other_days(p_org_id, p_request_id, p_start, p_end, p_charge_micros);
    END IF;
    UPDATE public.leave_requests
       SET other_days_asked_by = p_asker, other_days_asked_at = pg_catalog.statement_timestamp(),
           other_days_start = p_start, other_days_end = p_end,
           other_days_message = NULLIF(pg_catalog.btrim(p_message), ''),
           request_version = v_request.request_version + 1
     WHERE org_id = p_org_id AND id = p_request_id;
    INSERT INTO public.audit_events
        (actor, action, target_type, target_id, branch_id, before_snap, after_snap,
         trace_id, span_id, occurred_at, org_id)
    VALUES
        (p_asker, 'leave_request.other_days_ask', 'leave_request', p_request_id::TEXT, v_request.branch_id,
         pg_catalog.jsonb_build_object('start_date', v_request.start_date, 'end_date', v_request.end_date,
             'request_version', v_request.request_version),
         pg_catalog.jsonb_build_object('suggested_start_date', p_start, 'suggested_end_date', p_end,
             'request_version', v_request.request_version + 1),
         p_trace_id, p_span_id, pg_catalog.statement_timestamp(), p_org_id);
    RETURN v_request.request_version + 1;
END;
$$;

-- Whether whoever asked for the leave can still sign in for the person it is for.
CREATE FUNCTION public.leave_applicant_can_answer(p_org UUID, p_request UUID) RETURNS boolean
    LANGUAGE sql STABLE SET search_path = pg_catalog, pg_temp AS $$
    SELECT EXISTS (
        SELECT 1 FROM public.leave_requests r
          JOIN public.users u ON u.org_id = r.org_id AND u.id = r.requester_user_id
           AND u.employee_id = r.subject_employee_id AND u.is_active
          JOIN public.employees e ON e.org_id = r.org_id AND e.id = r.subject_employee_id
           AND e.employment_status = 'ACTIVE'
         WHERE r.org_id = p_org AND r.id = p_request)
$$;
REVOKE ALL ON FUNCTION public.leave_applicant_can_answer(UUID, UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.leave_applicant_can_answer(UUID, UUID) TO console_rt, console_leave_definer;

-- The applicant's own request while an approver's question about it is open.
CREATE FUNCTION leave_api.open_question(p_org_id UUID, p_request_id UUID, p_requester UUID)
RETURNS public.leave_requests LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog' SET row_security TO 'on' AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
BEGIN
    SELECT * INTO v_request FROM public.leave_requests lr
     WHERE lr.org_id = p_org_id AND lr.id = p_request_id AND lr.requester_user_id = p_requester
       FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_withdraw.not_found';
    END IF;
    IF v_request.status <> 'pending' OR v_request.other_days_asked_at IS NULL
       OR v_request.other_days_kept_at IS NOT NULL THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_other_days.ended';
    END IF;
    RETURN v_request;
END;
$$;

-- The applicant keeps their days: the request waits on, and nobody asks again.
CREATE FUNCTION leave_api.keep_days(
    p_org_id UUID, p_request_id UUID, p_requester UUID, p_trace_id TEXT, p_span_id TEXT
) RETURNS BIGINT LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog' SET row_security TO 'on' AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
BEGIN
    IF p_org_id::TEXT IS DISTINCT FROM pg_catalog.current_setting('app.current_org', true) THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_withdraw.not_found';
    END IF;
    PERFORM leave_api.assert_context(p_org_id, p_requester, p_trace_id, p_span_id);
    v_request := leave_api.open_question(p_org_id, p_request_id, p_requester);
    UPDATE public.leave_requests
       SET other_days_kept_at = pg_catalog.statement_timestamp(),
           request_version = v_request.request_version + 1
     WHERE org_id = p_org_id AND id = p_request_id;
    INSERT INTO public.audit_events
        (actor, action, target_type, target_id, branch_id, before_snap, after_snap,
         trace_id, span_id, occurred_at, org_id)
    VALUES
        (p_requester, 'leave_request.other_days_keep', 'leave_request', p_request_id::TEXT, v_request.branch_id,
         pg_catalog.jsonb_build_object('request_version', v_request.request_version),
         pg_catalog.jsonb_build_object('start_date', v_request.start_date, 'end_date', v_request.end_date,
             'request_version', v_request.request_version + 1),
         p_trace_id, p_span_id, pg_catalog.statement_timestamp(), p_org_id);
    RETURN v_request.request_version + 1;
END;
$$;

-- The applicant moves: the request is taken back and the new days are filed, both or neither. Filed under
-- p_submission_key as any other request, so a repeat finds the one it made. The locks are those of filing,
-- in its order, then the person before the request as an approval takes them.
CREATE FUNCTION leave_api.move_request(
    p_org_id UUID, p_request_id UUID, p_new_id UUID, p_requester UUID, p_start DATE, p_end DATE,
    p_review_reasons TEXT[], p_evidence_home_branch_id UUID, p_date_charges JSONB, p_calendar_revision_ref JSONB,
    p_policy_revision_ref JSONB, p_supporting_source_refs JSONB, p_charge_micros BIGINT,
    p_submission_key UUID, p_trace_id TEXT, p_span_id TEXT
) RETURNS UUID LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog' SET row_security TO 'on' AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
    v_new UUID;
    v_subject UUID;
    v_repeat BOOLEAN;
BEGIN
    IF p_org_id::TEXT IS DISTINCT FROM pg_catalog.current_setting('app.current_org', true) THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_withdraw.not_found';
    END IF;
    PERFORM leave_api.assert_context(p_org_id, p_requester, p_trace_id, p_span_id);
    PERFORM pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(
        p_org_id::TEXT || ':' || p_requester::TEXT || ':' || p_submission_key::TEXT, 166));
    PERFORM pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(p_requester::TEXT, 166));
    PERFORM leave_api.lock_request_person(p_org_id, p_request_id);
    v_repeat := EXISTS (
        SELECT 1 FROM public.leave_requests lr
         WHERE lr.org_id = p_org_id AND lr.requester_user_id = p_requester
           AND lr.submission_key = p_submission_key AND lr.moved_from = p_request_id);
    IF v_repeat THEN
        SELECT * INTO v_request FROM public.leave_requests lr
         WHERE lr.org_id = p_org_id AND lr.id = p_request_id;
    ELSE
        v_request := leave_api.open_question(p_org_id, p_request_id, p_requester);
        PERFORM leave_api.check_other_days(p_org_id, p_request_id, p_start, p_end, p_charge_micros);
        PERFORM leave_api.withdraw_request(p_org_id, p_request_id, p_requester, p_trace_id, p_span_id);
    END IF;
    SELECT c.request_id, c.subject_employee_id INTO v_new, v_subject
      FROM leave_api.create_request(p_org_id, p_new_id, p_requester, v_request.leave_type, p_start, p_end,
           v_request.partial_day_period, p_review_reasons, p_evidence_home_branch_id, p_date_charges,
           p_calendar_revision_ref, p_policy_revision_ref, p_supporting_source_refs, p_submission_key,
           p_trace_id, p_span_id) c;
    IF v_repeat THEN
        RETURN v_new;
    END IF;
    -- The account may have been linked to another record since; the question was about this one's leave.
    IF v_subject IS DISTINCT FROM v_request.subject_employee_id THEN
        RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'leave_create.self_employee_required';
    END IF;
    -- A key that already filed something else names no new request to link.
    IF v_new <> p_new_id THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_create.idempotency_conflict';
    END IF;
    UPDATE public.leave_requests SET moved_from = p_request_id WHERE org_id = p_org_id AND id = v_new;
    INSERT INTO public.audit_events
        (actor, action, target_type, target_id, branch_id, before_snap, after_snap,
         trace_id, span_id, occurred_at, org_id)
    VALUES
        (p_requester, 'leave_request.move', 'leave_request', p_request_id::TEXT, v_request.branch_id,
         pg_catalog.jsonb_build_object('start_date', v_request.start_date, 'end_date', v_request.end_date),
         pg_catalog.jsonb_build_object('start_date', p_start, 'end_date', p_end, 'moved_to', v_new),
         p_trace_id, p_span_id, pg_catalog.statement_timestamp(), p_org_id);
    RETURN v_new;
END;
$$;

ALTER FUNCTION leave_api.check_other_days(UUID, UUID, DATE, DATE, BIGINT) OWNER TO console_leave_definer;
ALTER FUNCTION leave_api.ask_other_days(UUID, UUID, UUID, BIGINT, DATE, DATE, BIGINT, TEXT, TEXT, TEXT)
    OWNER TO console_leave_definer;
ALTER FUNCTION leave_api.open_question(UUID, UUID, UUID) OWNER TO console_leave_definer;
ALTER FUNCTION leave_api.keep_days(UUID, UUID, UUID, TEXT, TEXT) OWNER TO console_leave_definer;
ALTER FUNCTION leave_api.move_request(UUID, UUID, UUID, UUID, DATE, DATE, TEXT[], UUID, JSONB, JSONB, JSONB, JSONB, BIGINT, UUID, TEXT, TEXT)
    OWNER TO console_leave_definer;
REVOKE ALL ON FUNCTION leave_api.check_other_days(UUID, UUID, DATE, DATE, BIGINT) FROM PUBLIC;
REVOKE ALL ON FUNCTION leave_api.ask_other_days(UUID, UUID, UUID, BIGINT, DATE, DATE, BIGINT, TEXT, TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION leave_api.open_question(UUID, UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION leave_api.keep_days(UUID, UUID, UUID, TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION leave_api.move_request(UUID, UUID, UUID, UUID, DATE, DATE, TEXT[], UUID, JSONB, JSONB, JSONB, JSONB, BIGINT, UUID, TEXT, TEXT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION leave_api.check_other_days(UUID, UUID, DATE, DATE, BIGINT) TO console_leave_cmd;
GRANT EXECUTE ON FUNCTION leave_api.ask_other_days(UUID, UUID, UUID, BIGINT, DATE, DATE, BIGINT, TEXT, TEXT, TEXT) TO console_leave_cmd;
GRANT EXECUTE ON FUNCTION leave_api.keep_days(UUID, UUID, UUID, TEXT, TEXT) TO console_leave_cmd;
GRANT EXECUTE ON FUNCTION leave_api.move_request(UUID, UUID, UUID, UUID, DATE, DATE, TEXT[], UUID, JSONB, JSONB, JSONB, JSONB, BIGINT, UUID, TEXT, TEXT) TO console_leave_cmd;

INSERT INTO public.realtime_topic_map (target_type, action, resource_type, carries_id) VALUES
    ('leave_request', 'leave_request.other_days_ask', 'leave_request', true),
    ('leave_request', 'leave_request.other_days_keep', 'leave_request', true),
    ('leave_request', 'leave_request.move', 'leave_request', true)
ON CONFLICT DO NOTHING;
