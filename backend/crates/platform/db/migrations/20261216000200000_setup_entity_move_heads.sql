-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
--
-- Rollback rehearsal (an older release on this schema): its binary never changes an employment head's legal
-- entity outside the needs_confirmation rule, which is unchanged, so it runs as before.
-- Rollback: restore employment_heads_guard() as 0313 wrote it (drop the rule 5 branch).
SET LOCAL lock_timeout = '2s';

-- Rule 5: while the tenant sets up, a legal entity's removal that moves its people to another one re-points their open
-- employments there; before go-live that is a correction of where they were employed, not a group transfer.
-- A closed employment and any employment after go-live keep their legal entity.
CREATE OR REPLACE FUNCTION employment_heads_guard()
 RETURNS trigger
 LANGUAGE plpgsql
AS $function$
DECLARE
    v_old  JSONB := to_jsonb(OLD);
    v_new  JSONB := to_jsonb(NEW);
    v_key  TEXT;
    v_flag TEXT;
BEGIN
    FOR v_key IN
        SELECT n.key FROM jsonb_each(v_new) n WHERE n.value IS DISTINCT FROM v_old -> n.key
    LOOP
        IF v_key IN ('valid_to', 'exit_date', 'exit_reason_code') THEN
            IF v_old ->> v_key IS NULL THEN
                CONTINUE;                                   -- rule 3: set once
            ELSIF v_key = 'valid_to' AND OLD.exit_date IS NULL AND NEW.exit_date IS NOT NULL THEN
                CONTINUE;                                   -- rule 3: aligned with the first exit_date
            ELSIF NEW.valid_to IS NULL AND NEW.exit_date IS NULL AND NEW.exit_reason_code IS NULL THEN
                v_flag := current_setting('app.employment_reopen', true);
                IF v_flag ~ '^[0-9a-fA-F-]{36}$' AND EXISTS (
                    SELECT 1 FROM governed_exceptions g
                    WHERE g.id = v_flag::uuid AND g.org_id = NEW.org_id
                      AND g.rule_code = 'EXIT_REVERSAL' AND g.consumed_at IS NOT NULL
                ) THEN
                    CONTINUE;                               -- rule 3: governed reopen
                END IF;
                RAISE EXCEPTION 'employment_head_reopen_refused: reopening employment % needs a consumed EXIT_REVERSAL exception', OLD.id
                    USING ERRCODE = '55000';
            END IF;
        ELSIF v_key IN ('employee_id', 'legal_entity_id', 'hire_date', 'service_start_date',
                        'severance_start_date', 'continuity', 'continuity_dimensions',
                        'predecessor_employment_id', 'cause') THEN
            IF v_old ->> v_key IS NULL THEN
                CONTINUE;                                   -- rule 1
            ELSIF OLD.needs_confirmation
                  AND v_key IN ('hire_date', 'legal_entity_id', 'service_start_date', 'severance_start_date')
                  AND v_new ->> v_key IS NOT NULL THEN
                CONTINUE;                                   -- rule 2
            ELSIF v_key = 'legal_entity_id' AND v_new ->> v_key IS NOT NULL
                  AND OLD.valid_to IS NULL AND NEW.valid_to IS NULL
                  AND EXISTS (SELECT 1 FROM tenant_phase p WHERE p.org_id = NEW.org_id AND p.phase = 'SETUP') THEN
                CONTINUE;                                   -- rule 5
            END IF;
        ELSIF v_key = 'needs_confirmation' THEN
            IF NOT NEW.needs_confirmation OR OLD.hire_date IS NULL THEN
                CONTINUE;                                   -- rule 2
            END IF;
        END IF;
        RAISE EXCEPTION 'employment_head_immutable: employment_heads.% cannot change on %', v_key, OLD.id
            USING ERRCODE = '55000';                        -- rule 4
    END LOOP;
    RETURN NEW;
END $function$;
