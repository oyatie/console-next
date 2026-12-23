-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Widens the leave request checks for a withdrawn request and for a decision that carries a recorded sole-holder exception; every write an older binary makes still satisfies them.
-- contract-of: 0166
SET LOCAL lock_timeout = '2s';

-- Nobody decides a withdrawn request, so it names no decider and charges nothing.
ALTER TABLE leave_requests
    DROP CONSTRAINT leave_requests_status_check,
    DROP CONSTRAINT leave_requests_pending_iff_undecided,
    DROP CONSTRAINT leave_requests_status_charge_state,
    DROP CONSTRAINT leave_requests_sod,
    ADD CONSTRAINT leave_requests_status_check
        CHECK (status IN ('pending', 'approved', 'time_change_consult', 'returned', 'rejected', 'withdrawn')),
    ADD CONSTRAINT leave_requests_pending_iff_undecided
        CHECK ((status IN ('pending', 'withdrawn')) = (decided_by IS NULL)),
    ADD CONSTRAINT leave_requests_status_charge_state CHECK (
        (status = 'pending' AND charge_state IN ('review_required', 'resolved'))
        OR (status = 'approved' AND charge_state IN ('resolved', 'legacy_unverified'))
        OR (status IN ('time_change_consult', 'returned', 'rejected', 'withdrawn') AND charge_state = 'not_required')),
    ADD CONSTRAINT leave_requests_sod
        CHECK (decided_by IS NULL OR decided_by <> requester_user_id OR sole_holder_exception_id IS NOT NULL),
    ADD CONSTRAINT leave_requests_sole_holder_exception_tenant
        FOREIGN KEY (sole_holder_exception_id, org_id) REFERENCES governed_exceptions(id, org_id) ON DELETE RESTRICT;
CREATE UNIQUE INDEX leave_requests_sole_holder_exception_once ON leave_requests(sole_holder_exception_id)
    WHERE sole_holder_exception_id IS NOT NULL;

-- The exception names the leave request it was recorded for.
ALTER TABLE governed_exceptions
    DROP CONSTRAINT governed_exceptions_subject_type_check,
    ADD CONSTRAINT governed_exceptions_subject_type_check CHECK (subject_type IN (
        'EMPLOYMENT_EVENT', 'ATTENDANCE_RECORD', 'ORG_CHANGE', 'EXIT_CASE', 'EMPLOYEE', 'USER_ACCOUNT',
        'PAYROLL_RUN', 'ORGANIZATION', 'LEGAL_ENTITY', 'BUSINESS_REGISTRATION', 'PERIOD_LOCK',
        'LIFECYCLE_CASE_ITEM', 'LEAVE_REQUEST'));

-- An approval changes the person's balance, so it locks the person before the attendance months and the
-- payroll key it takes next: the order every change of a person takes.
CREATE FUNCTION leave_api.lock_request_person(p_org_id UUID, p_request_id UUID) RETURNS void
    LANGUAGE plpgsql SECURITY DEFINER SET search_path TO 'pg_catalog' SET row_security TO 'on' AS $$
BEGIN
    PERFORM 1 FROM public.leave_requests lr
       JOIN public.employees e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id
      WHERE lr.org_id = p_org_id AND lr.id = p_request_id
        FOR NO KEY UPDATE OF e;
END;
$$;
ALTER FUNCTION leave_api.lock_request_person(UUID, UUID) OWNER TO console_leave_definer;
REVOKE ALL ON FUNCTION leave_api.lock_request_person(UUID, UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION leave_api.lock_request_person(UUID, UUID) TO console_leave_cmd;

-- The person who asked takes their own request back while nobody has decided it. A repeat changes nothing.
CREATE FUNCTION leave_api.withdraw_request(
    p_org_id UUID, p_request_id UUID, p_requester UUID, p_trace_id TEXT, p_span_id TEXT
) RETURNS BIGINT LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog' SET row_security TO 'on' AS $$
DECLARE
    v_request public.leave_requests%ROWTYPE;
BEGIN
    -- assert_context sets the tenant it is given, so the caller's own is compared first.
    IF p_org_id::TEXT IS DISTINCT FROM pg_catalog.current_setting('app.current_org', true) THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_withdraw.not_found';
    END IF;
    PERFORM leave_api.assert_context(p_org_id, p_requester, p_trace_id, p_span_id);
    SELECT * INTO v_request FROM public.leave_requests lr
     WHERE lr.org_id = p_org_id AND lr.id = p_request_id AND lr.requester_user_id = p_requester
       FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_withdraw.not_found';
    END IF;
    IF v_request.status = 'withdrawn' THEN
        RETURN v_request.request_version;
    END IF;
    IF v_request.status <> 'pending' THEN
        RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'leave_withdraw.already_decided';
    END IF;
    UPDATE public.leave_requests
       SET status = 'withdrawn', charge_state = 'not_required', charge_review_reasons = ARRAY[]::TEXT[],
           charge_units = NULL, current_charge_resolution_id = NULL,
           request_version = v_request.request_version + 1
     WHERE org_id = p_org_id AND id = p_request_id;
    INSERT INTO public.audit_events
        (actor, action, target_type, target_id, branch_id, before_snap, after_snap,
         trace_id, span_id, occurred_at, org_id)
    VALUES
        (p_requester, 'leave_request.withdraw', 'leave_request', p_request_id::TEXT, v_request.branch_id,
         pg_catalog.jsonb_build_object('status', v_request.status, 'charge_state', v_request.charge_state,
             'charge_units', v_request.charge_units, 'request_version', v_request.request_version),
         pg_catalog.jsonb_build_object('status', 'withdrawn', 'request_version', v_request.request_version + 1),
         p_trace_id, p_span_id, pg_catalog.statement_timestamp(), p_org_id);
    RETURN v_request.request_version + 1;
END;
$$;
ALTER FUNCTION leave_api.withdraw_request(UUID, UUID, UUID, TEXT, TEXT) OWNER TO console_leave_definer;
REVOKE ALL ON FUNCTION leave_api.withdraw_request(UUID, UUID, UUID, TEXT, TEXT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION leave_api.withdraw_request(UUID, UUID, UUID, TEXT, TEXT) TO console_leave_cmd;

GRANT SELECT (org_id, account_id, role_id, status, valid_from, valid_to) ON access_grants TO console_leave_definer;
GRANT SELECT (org_id, id, version, status) ON access_roles TO console_leave_definer;
GRANT SELECT (org_id, role_id, version, domain, levels) ON access_role_lines TO console_leave_definer;

-- The sole holder's exception, passkey assertion and approval commit together, so the runtime role that
-- records the first two calls the approval here. The function trusts none of its caller: it wants the
-- caller's own tenant, the decider's own spent exception for this very request, and a decider who is the
-- applicant, on whichever of their accounts, and decides leave there. p_charge is the charge the document showed, where the request does not carry it:
-- the charged days and the calendar, policy and source references.
CREATE FUNCTION hr_api.approve_leave_as_sole_holder(
    p_org_id UUID, p_request_id UUID, p_decider UUID, p_expected_version BIGINT, p_exception UUID,
    p_charge JSONB, p_trace_id TEXT, p_span_id TEXT
) RETURNS TEXT LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog' SET row_security TO 'on' AS $$
DECLARE
    v_version BIGINT := p_expected_version;
    v_outcome TEXT;
BEGIN
    -- shortcut: a grant counts whatever its scope, which only the server evaluates; compare the scope here
    -- once SQL can.
    IF p_org_id::TEXT IS DISTINCT FROM pg_catalog.current_setting('app.current_org', true)
       OR NOT public.leave_sole_holder_receipt(p_org_id, p_request_id, p_decider, p_exception)
       OR NOT EXISTS (
           SELECT 1 FROM public.leave_requests r
             JOIN public.users u ON u.org_id = r.org_id AND u.id = p_decider
            WHERE r.org_id = p_org_id AND r.id = p_request_id AND u.is_active
              AND (u.id = r.requester_user_id OR EXISTS (
                  SELECT 1 FROM public.console_decision_people(p_org_id, r.requester_user_id, u.id) people
                   WHERE people.maker_person = people.checker_person))
              AND ('SUPER_ADMIN' = ANY(u.roles)
                OR ('ADMIN' = ANY(u.roles) AND EXISTS (
                    SELECT 1 FROM public.user_branches ub
                     WHERE ub.org_id = r.org_id AND ub.user_id = u.id AND ub.branch_id = r.branch_id))
                OR EXISTS (
                    SELECT 1 FROM public.access_grants g
                      JOIN public.access_roles role ON role.org_id = g.org_id AND role.id = g.role_id
                      JOIN public.access_role_lines line ON line.org_id = role.org_id
                       AND line.role_id = role.id AND line.version = role.version
                     WHERE g.org_id = u.org_id AND g.account_id = u.id AND g.status = 'ACTIVE'
                       AND role.status = 'ACTIVE' AND g.valid_from <= pg_catalog.now()
                       AND (g.valid_to IS NULL OR g.valid_to > pg_catalog.now())
                       AND ((line.domain = 'leave' AND 'approve' = ANY(line.levels))
                         OR (line.domain = 'hr_basic' AND 'edit' = ANY(line.levels)))))) THEN
        RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'leave_decide.requester_forbidden';
    END IF;
    PERFORM pg_catalog.set_config('app.leave_sole_holder_exception', p_exception::TEXT, true);
    IF p_charge IS NOT NULL THEN
        PERFORM pg_catalog.set_config('app.leave_charge_origin', 'schedule', true);
        SELECT r.request_version INTO v_version
          FROM leave_api.resolve_charge(p_org_id, p_request_id, p_decider, v_version,
               p_charge->0, p_charge->1, p_charge->2, p_charge->3, p_trace_id, p_span_id) r;
    END IF;
    SELECT d.outcome INTO v_outcome
      FROM leave_api.decide_request(p_org_id, p_request_id, p_decider, v_version, 'approve', NULL,
           p_trace_id, p_span_id) d;
    RETURN v_outcome;
END;
$$;
ALTER FUNCTION hr_api.approve_leave_as_sole_holder(UUID, UUID, UUID, BIGINT, UUID, JSONB, TEXT, TEXT)
    OWNER TO console_leave_definer;
REVOKE ALL ON FUNCTION hr_api.approve_leave_as_sole_holder(UUID, UUID, UUID, BIGINT, UUID, JSONB, TEXT, TEXT)
    FROM PUBLIC, console_leave_cmd;
GRANT EXECUTE ON FUNCTION hr_api.approve_leave_as_sole_holder(UUID, UUID, UUID, BIGINT, UUID, JSONB, TEXT, TEXT)
    TO console_rt;
