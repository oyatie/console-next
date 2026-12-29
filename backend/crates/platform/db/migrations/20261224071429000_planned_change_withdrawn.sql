-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- A change of a company, a certificate or a workplace can be taken back until its day comes. Its row stays for the
-- history, marked with the time; every other column of it, and every row whose day has come, stays as it was written.
SET LOCAL lock_timeout = '2s';

ALTER TABLE legal_entity_revisions ADD COLUMN withdrawn_at TIMESTAMPTZ NULL;
ALTER TABLE business_registration_revisions ADD COLUMN withdrawn_at TIMESTAMPTZ NULL;
ALTER TABLE workplace_revisions ADD COLUMN withdrawn_at TIMESTAMPTZ NULL;
COMMENT ON COLUMN legal_entity_revisions.withdrawn_at IS 'pd:none — when a planned change was taken back before its day';
COMMENT ON COLUMN business_registration_revisions.withdrawn_at IS 'pd:none — when a planned change was taken back before its day';
COMMENT ON COLUMN workplace_revisions.withdrawn_at IS 'pd:none — when a planned change was taken back before its day';

CREATE OR REPLACE FUNCTION entity_record_append_only() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' AND current_setting('app.platform_force_remove_org', true) = 'on' THEN
        RETURN OLD;
    END IF;
    -- Of the tables under this guard, only the three above have the column.
    IF TG_OP = 'UPDATE' AND to_jsonb(OLD) -> 'withdrawn_at' = 'null'::jsonb
       AND (to_jsonb(OLD) ->> 'effective_from')::date > entity_today()
       AND to_jsonb(NEW) - 'withdrawn_at' = to_jsonb(OLD) - 'withdrawn_at' THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'append-only entity record % forbids %', TG_TABLE_NAME, TG_OP;
END $$;

GRANT UPDATE (withdrawn_at) ON legal_entity_revisions TO console_rt;
GRANT UPDATE (withdrawn_at) ON business_registration_revisions TO console_rt;
GRANT UPDATE (withdrawn_at) ON workplace_revisions TO console_rt;
