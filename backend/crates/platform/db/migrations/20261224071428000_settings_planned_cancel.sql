-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Register the taking back of a planned change in the existing realtime topic map; nothing the release before uses is removed.
-- A change of a setting that has not started yet can be taken back; one that has started stays as it was written.
-- The erasure of a person may remove the values set for them, started or not.
-- The release before does not take changes back and reads the table as before.
SET LOCAL lock_timeout = '2s';

CREATE OR REPLACE FUNCTION tenant_setting_overrides_append_only()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE'
       AND (OLD.effective_from > clock_timestamp()
            OR console_person_erasing()
            OR current_setting('app.platform_force_remove_org', true) = 'on') THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION
        'tenant_setting_overrides is append-only: % is forbidden (row id=%)',
        TG_OP, OLD.id
        USING ERRCODE = '55000';
END;
$$;

GRANT DELETE ON TABLE tenant_setting_overrides TO console_rt;

-- Open pages re-read the settings when a planned change is taken back, as they do when one is made.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id)
VALUES ('tenant_setting_override', 'settings.override_cancel', 'tenant_settings', false)
ON CONFLICT DO NOTHING;

COMMENT ON TABLE tenant_setting_overrides IS 'Effective-dated tenant overrides of code-defined settings; append-only once a row has started';
