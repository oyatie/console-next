-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — bind standalone vault originals to storage service receipts.
-- contract-of: 0195
-- Rollback: disable standalone intake. Previously registered original copies retain their custody history.
SET LOCAL lock_timeout = '2s';
-- Persist the immutable intent before either S3 PUT so partially written
-- documents and timestamp tokens still participate in governed tenant erasure.
-- console-gate: audited-table docs_retained_uploads
CREATE TABLE docs_retained_uploads (
    org_id uuid NOT NULL REFERENCES organizations(id),
    object_id uuid NOT NULL,
    actor_id uuid NOT NULL,
    request_sha256 text NOT NULL CHECK (request_sha256 ~ '^[0-9a-f]{64}$'),
    bucket text NOT NULL CHECK (length(bucket) BETWEEN 1 AND 120),
    retain_until timestamptz NOT NULL,
    UNIQUE(org_id,object_id,bucket),
    PRIMARY KEY(org_id,object_id),
    FOREIGN KEY(actor_id,org_id) REFERENCES users(id,org_id)
);
ALTER TABLE docs_retained_uploads ENABLE ROW LEVEL SECURITY;
ALTER TABLE docs_retained_uploads FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON docs_retained_uploads
    USING (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid);
REVOKE ALL ON docs_retained_uploads FROM PUBLIC,console_rt;
GRANT SELECT ON docs_retained_uploads TO console_rt;
CREATE TRIGGER docs_retained_uploads_append_only BEFORE UPDATE OR DELETE ON docs_retained_uploads
    FOR EACH ROW EXECUTE FUNCTION docs_evidence_append_only_guard();
COMMENT ON COLUMN docs_retained_uploads.org_id IS 'pd:none — tenant partition';
COMMENT ON COLUMN docs_retained_uploads.object_id IS 'pd:none — reserved document identifier and bounded key namespace';
COMMENT ON COLUMN docs_retained_uploads.actor_id IS 'pd:personal — evidence intake operator';
COMMENT ON COLUMN docs_retained_uploads.request_sha256 IS 'pd:none — upload integrity digest';
COMMENT ON COLUMN docs_retained_uploads.bucket IS 'pd:none — the configured retention bucket at reservation time';
COMMENT ON COLUMN docs_retained_uploads.retain_until IS 'pd:none — requested compliance deadline';

-- console-gate: audited-table docs_retained_originals
CREATE TABLE docs_retained_originals (
    org_id uuid NOT NULL REFERENCES organizations(id),
    object_id uuid NOT NULL,
    actor_id uuid NOT NULL,
    request_sha256 text NOT NULL CHECK (request_sha256 ~ '^[0-9a-f]{64}$'),
    bucket text NOT NULL CHECK (length(bucket) BETWEEN 1 AND 120),
    original_key text NOT NULL CHECK (length(original_key) BETWEEN 1 AND 300),
    original_version text NOT NULL CHECK (length(original_version) BETWEEN 1 AND 200 AND original_version <> 'null'),
    original_sha256 text NOT NULL CHECK (original_sha256 ~ '^[0-9a-f]{64}$'),
    original_size bigint NOT NULL CHECK (original_size > 0),
    token_key text NOT NULL CHECK (length(token_key) BETWEEN 1 AND 300),
    token_version text NOT NULL CHECK (length(token_version) BETWEEN 1 AND 200 AND token_version <> 'null'),
    token_sha256 text NOT NULL CHECK (token_sha256 ~ '^[0-9a-f]{64}$'),
    retain_until timestamptz NOT NULL,
    tsa_generated_at timestamptz NOT NULL,
    tsa_serial text NOT NULL CHECK (length(tsa_serial) BETWEEN 1 AND 200),
    tsa_anchors_sha256 text NOT NULL CHECK (tsa_anchors_sha256 ~ '^[0-9a-f]{64}$'),
    verified_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (org_id,object_id),
    FOREIGN KEY(actor_id,org_id) REFERENCES users(id,org_id),
    FOREIGN KEY(org_id,object_id,bucket) REFERENCES docs_retained_uploads(org_id,object_id,bucket),
    CHECK (retain_until > verified_at)
);
ALTER TABLE docs_retained_originals ENABLE ROW LEVEL SECURITY;
ALTER TABLE docs_retained_originals FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON docs_retained_originals
    USING (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid);
CREATE TRIGGER docs_retained_originals_append_only BEFORE UPDATE OR DELETE ON docs_retained_originals
    FOR EACH ROW EXECUTE FUNCTION docs_evidence_append_only_guard();
REVOKE ALL ON docs_retained_originals FROM PUBLIC, console_rt;
GRANT SELECT ON docs_retained_originals TO console_rt;
-- Provisioning the independent attestor enables intake on existing installations.
-- Until provisioned, no API runtime credential can write storage receipts.
DO $$ BEGIN
    IF to_regrole('console_evidence_attestor') IS NOT NULL THEN
        GRANT SELECT, INSERT ON docs_retained_originals,docs_retained_uploads TO console_evidence_attestor;
    END IF;
END $$;
CREATE FUNCTION docs_bind_retained_original() RETURNS trigger
LANGUAGE plpgsql SET search_path=pg_catalog,public AS $$
BEGIN
    IF NEW.copy_kind='ORIGINAL' AND NEW.source_evidence_media_id IS NULL AND NEW.storage_provider='worm-s3' THEN
        SELECT r.verified_at INTO NEW.verified_at FROM public.docs_retained_originals r
        WHERE (r.org_id,r.object_id,r.actor_id)=(NEW.org_id,NEW.evidence_object_id,NEW.created_by)
          AND r.bucket=NEW.storage_key_ref AND r.original_key=NEW.storage_object_id
          AND r.original_version=NEW.storage_version_id AND r.original_size=NEW.size_bytes
          AND r.original_sha256=NEW.digest_sha256 AND r.retain_until>clock_timestamp();
        IF NEW.verified_at IS NOT NULL THEN NEW.worm_status:='VERIFIED'; END IF;
    END IF;
    RETURN NEW;
END $$;
-- The existing media binding runs first and clears unauthenticated status assertions.
CREATE TRIGGER docs_evidence_copies_retained_original BEFORE INSERT ON docs_evidence_copies
    FOR EACH ROW EXECUTE FUNCTION docs_bind_retained_original();
REVOKE ALL ON FUNCTION docs_bind_retained_original() FROM PUBLIC;
COMMENT ON COLUMN docs_retained_originals.org_id IS 'pd:none — tenant partition';
COMMENT ON COLUMN docs_retained_originals.object_id IS 'pd:none — registered evidence identifier';
COMMENT ON COLUMN docs_retained_originals.actor_id IS 'pd:personal — evidence intake operator';
COMMENT ON COLUMN docs_retained_originals.request_sha256 IS 'pd:none — command integrity digest';
COMMENT ON COLUMN docs_retained_originals.bucket IS 'pd:none — retention bucket';
COMMENT ON COLUMN docs_retained_originals.original_key IS 'pd:none — content-addressed document key';
COMMENT ON COLUMN docs_retained_originals.original_version IS 'pd:none — immutable document version';
COMMENT ON COLUMN docs_retained_originals.original_sha256 IS 'pd:none — original integrity digest';
COMMENT ON COLUMN docs_retained_originals.original_size IS 'pd:none — retained byte length';
COMMENT ON COLUMN docs_retained_originals.token_key IS 'pd:none — content-addressed timestamp key';
COMMENT ON COLUMN docs_retained_originals.token_version IS 'pd:none — immutable timestamp version';
COMMENT ON COLUMN docs_retained_originals.token_sha256 IS 'pd:none — signed timestamp integrity digest';
COMMENT ON COLUMN docs_retained_originals.retain_until IS 'pd:none — confirmed compliance retention deadline';
COMMENT ON COLUMN docs_retained_originals.verified_at IS 'pd:none — observation time';
COMMENT ON COLUMN docs_retained_originals.tsa_generated_at IS 'pd:none — timestamp generation time from the signed token';
COMMENT ON COLUMN docs_retained_originals.tsa_serial IS 'pd:none — timestamp authority serial from the signed token';
COMMENT ON COLUMN docs_retained_originals.tsa_anchors_sha256 IS 'pd:none — fingerprint of the deployment trust bundle used for verification';

CREATE FUNCTION docs_bind_retained_timestamp() RETURNS trigger
LANGUAGE plpgsql SET search_path=pg_catalog,public AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM public.docs_retained_originals r
               WHERE (r.org_id,r.object_id)=(NEW.org_id,NEW.evidence_object_id))
       AND NEW.status='VERIFIED' AND NOT EXISTS (
        SELECT 1 FROM public.docs_retained_originals r JOIN public.docs_evidence_copies c
            ON (c.org_id,c.evidence_object_id,c.id)=(r.org_id,r.object_id,NEW.copy_id)
        WHERE (r.org_id,r.object_id,r.actor_id)=(NEW.org_id,NEW.evidence_object_id,NEW.created_by)
          AND c.copy_kind='ORIGINAL' AND c.worm_status='VERIFIED' AND c.digest_sha256=r.original_sha256
          AND NEW.message_imprint_sha256=r.original_sha256 AND NEW.token_digest_sha256=r.token_sha256
          AND NEW.token_storage_provider='worm-s3' AND NEW.token_storage_key_ref=r.bucket
          AND NEW.token_storage_object_id=r.token_key AND NEW.token_storage_version_id=r.token_version
          AND NEW.generated_at=r.tsa_generated_at AND NEW.serial_number=r.tsa_serial
    ) THEN
        RAISE EXCEPTION 'verified timestamp must match the registered storage and trust receipt' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER docs_tsa_bind_retained_version BEFORE INSERT ON docs_evidence_tsa_proofs
    FOR EACH ROW EXECUTE FUNCTION docs_bind_retained_timestamp();
REVOKE ALL ON FUNCTION docs_bind_retained_timestamp() FROM PUBLIC;
