-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A charged day arrives as `[year, day of the year]`. Read as text, PostgreSQL takes that only from day 100, so
-- leave from January to early April could not be filed. The stored form stays, for the release that reads it now.
-- The function is unchanged but for how it reads the charged days.
CREATE OR REPLACE FUNCTION leave_api.canonical_charge_snapshot(
    p_home_branch_id UUID,
    p_leave_type TEXT,
    p_partial_day_period TEXT,
    p_start_date DATE,
    p_end_date DATE,
    p_date_charges JSONB,
    p_calendar_revision_ref JSONB,
    p_policy_revision_ref JSONB,
    p_supporting_source_refs JSONB
) RETURNS TABLE(snapshot JSONB, charge_units NUMERIC(16,6), server_digest TEXT)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog SET row_security = on AS $$
DECLARE
    v_expected_days INTEGER;
    v_days DATE[];
    v_total NUMERIC(16,6);
    v_scheduled INTEGER;
    v_body JSONB;
BEGIN
    IF p_leave_type NOT IN ('annual', 'half_day')
       OR p_end_date < p_start_date
       OR (p_leave_type = 'half_day') IS DISTINCT FROM (p_partial_day_period IS NOT NULL)
       OR (p_partial_day_period IS NOT NULL AND p_partial_day_period NOT IN ('am', 'pm')) THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_charge.invalid_intent';
    END IF;
    IF pg_catalog.jsonb_typeof(p_date_charges) <> 'array'
       OR pg_catalog.jsonb_array_length(p_date_charges) = 0
       OR pg_catalog.jsonb_typeof(p_calendar_revision_ref) <> 'object'
       OR pg_catalog.jsonb_typeof(p_policy_revision_ref) <> 'object'
       OR pg_catalog.jsonb_typeof(p_supporting_source_refs) <> 'array' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_charge.invalid_evidence_shape';
    END IF;
    IF EXISTS (
        SELECT 1 FROM (VALUES (p_calendar_revision_ref), (p_policy_revision_ref)) r(doc)
        WHERE NULLIF(pg_catalog.btrim(doc->>'kind'), '') IS NULL
           OR NULLIF(pg_catalog.btrim(doc->>'reference'), '') IS NULL
           OR NULLIF(pg_catalog.btrim(doc->>'revision'), '') IS NULL
    ) OR EXISTS (
        SELECT 1 FROM pg_catalog.jsonb_array_elements(p_supporting_source_refs) x
        WHERE pg_catalog.jsonb_typeof(x) <> 'object'
           OR NULLIF(pg_catalog.btrim(x->>'kind'), '') IS NULL
           OR NULLIF(pg_catalog.btrim(x->>'reference'), '') IS NULL
           OR NULLIF(pg_catalog.btrim(x->>'revision'), '') IS NULL
    ) THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_charge.invalid_source_reference';
    END IF;

    v_expected_days := p_end_date - p_start_date + 1;
    SELECT pg_catalog.array_agg(DISTINCT CASE pg_catalog.jsonb_typeof(x->'date')
               WHEN 'array' THEN pg_catalog.make_date((x->'date'->>0)::INTEGER, 1, 1) + (x->'date'->>1)::INTEGER - 1
               ELSE (x->>'date')::DATE END)
      INTO v_days
      FROM pg_catalog.jsonb_array_elements(p_date_charges) x;
    IF pg_catalog.jsonb_array_length(p_date_charges) <> v_expected_days
       OR v_days IS DISTINCT FROM ARRAY(
           SELECT p_start_date + n FROM pg_catalog.generate_series(0, v_expected_days - 1) n ORDER BY n) THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_charge.incomplete_date_evidence';
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_catalog.jsonb_array_elements(p_date_charges) x
        WHERE pg_catalog.jsonb_typeof(x) <> 'object'
           OR x->>'kind' IS NOT NULL
           OR pg_catalog.jsonb_typeof(x->'obligation') <> 'object'
           OR (x->'obligation'->>'kind') NOT IN ('scheduled', 'not_scheduled')
           OR NULLIF(x->>'units', '') IS NULL
           OR (x->>'units') !~ '^[0-9]{1,3}(\.[0-9]{1,6})?$'
           OR (x->>'units')::NUMERIC < 0
           OR (x->>'units')::NUMERIC > 1
           OR ((x->'obligation'->>'kind') = 'scheduled'
               AND (COALESCE((x->'obligation'->>'minutes')::INTEGER, 0) <= 0
                    OR (x->>'units')::NUMERIC <= 0))
           OR ((x->'obligation'->>'kind') = 'not_scheduled'
               AND ((x->>'units')::NUMERIC <> 0
                    OR NULLIF(pg_catalog.btrim(x->'obligation'->>'basis'), '') IS NULL))
    ) THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_charge.invalid_date_evidence';
    END IF;

    SELECT COALESCE(pg_catalog.sum((x->>'units')::NUMERIC), 0),
           pg_catalog.count(*) FILTER (WHERE x->'obligation'->>'kind' = 'scheduled')
      INTO v_total, v_scheduled
      FROM pg_catalog.jsonb_array_elements(p_date_charges) x;
    IF v_total <= 0 OR v_total > 366 OR pg_catalog.scale(v_total) > 6 THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_charge.invalid_total';
    END IF;
    IF p_leave_type = 'annual' AND EXISTS (
        SELECT 1 FROM pg_catalog.jsonb_array_elements(p_date_charges) x
        WHERE x->'obligation'->>'kind' = 'scheduled' AND (x->>'units')::NUMERIC <> 1
    ) THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_charge.annual_units_must_be_one';
    END IF;
    IF p_leave_type = 'half_day'
       AND (p_start_date <> p_end_date OR v_scheduled <> 1 OR v_total >= 1) THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'leave_charge.invalid_half_day';
    END IF;

    v_body := pg_catalog.jsonb_build_object(
        'home_branch_id', p_home_branch_id,
        'leave_type', p_leave_type,
        'partial_day_period', p_partial_day_period,
        'calendar_revision_ref', p_calendar_revision_ref,
        'policy_revision_ref', p_policy_revision_ref,
        'supporting_source_refs', p_supporting_source_refs,
        'date_charges', p_date_charges,
        'total_units', pg_catalog.to_char(v_total, 'FM999999999999990.000000')
    );
    server_digest := pg_catalog.encode(public.digest(
        pg_catalog.convert_to(v_body::TEXT, 'UTF8'), 'sha256'), 'hex');
    snapshot := v_body || pg_catalog.jsonb_build_object('server_digest', server_digest);
    charge_units := v_total;
    RETURN NEXT;
END;
$$;
