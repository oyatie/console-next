-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a reviewed terminal redaction remains read-only for previous-version support writers.
-- contract-of: 20261129235000000
SET LOCAL lock_timeout = '2s';

CREATE FUNCTION refuse_disposed_support_write() RETURNS trigger
LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE ticket uuid;
BEGIN
    IF TG_TABLE_NAME='support_tickets' THEN
        ticket:=NEW.id;
        IF (NEW.requester_name,NEW.requester_contact) IS DISTINCT FROM (OLD.requester_name,OLD.requester_contact)
            AND EXISTS(SELECT 1 FROM public.support_disposition_receipts r WHERE r.org_id=NEW.org_id
                AND r.ticket_id=ticket AND r.disposition='SUPPORT_REDACT_CONTACT') THEN
            RAISE EXCEPTION 'support requester contact has been disposed of' USING ERRCODE='55000';
        END IF;
    ELSE
        ticket:=NEW.ticket_id;
        -- Match the ordering of a lifecycle disposition before inspecting its receipt.
        PERFORM 1 FROM public.support_tickets WHERE org_id=NEW.org_id AND id=ticket FOR SHARE;
    END IF;
    IF EXISTS(SELECT 1 FROM public.support_disposition_receipts r
        WHERE r.org_id=NEW.org_id AND r.ticket_id=ticket AND r.disposition='SUPPORT_REDACT_CONTENT') THEN
        RAISE EXCEPTION 'support ticket content has been disposed of' USING ERRCODE='55000';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION refuse_disposed_support_write() FROM PUBLIC,console_rt;
CREATE TRIGGER reject_disposed_ticket_change BEFORE UPDATE ON support_tickets
    FOR EACH ROW EXECUTE FUNCTION refuse_disposed_support_write();
CREATE TRIGGER reject_disposed_comment_change BEFORE INSERT OR UPDATE ON support_ticket_comments
    FOR EACH ROW EXECUTE FUNCTION refuse_disposed_support_write();
CREATE TRIGGER reject_disposed_acceptance_change BEFORE INSERT OR UPDATE ON support_ticket_acceptances
    FOR EACH ROW EXECUTE FUNCTION refuse_disposed_support_write();
CREATE TRIGGER reject_disposed_classification_change BEFORE INSERT OR UPDATE ON support_ticket_classifications
    FOR EACH ROW EXECUTE FUNCTION refuse_disposed_support_write();
CREATE TRIGGER reject_disposed_correction_change BEFORE INSERT OR UPDATE ON support_comment_corrections
    FOR EACH ROW EXECUTE FUNCTION refuse_disposed_support_write();
