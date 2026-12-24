-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- A request fingerprint is HMAC-SHA-256 under a server-held keyring; the version beside it names the key.
-- NULL marks an unkeyed digest an older binary wrote: compared only inside its replay window, never written again.
SET LOCAL lock_timeout = '2s';
ALTER TABLE command_outcomes ADD COLUMN request_fingerprint_key SMALLINT;
ALTER TABLE api_idempotency_keys ADD COLUMN request_fingerprint_key SMALLINT;
COMMENT ON COLUMN command_outcomes.request_fingerprint IS 'pd:none — keyed digest of the canonical request; an unkeyed SHA-256 where request_fingerprint_key is NULL';
COMMENT ON COLUMN command_outcomes.request_fingerprint_key IS 'pd:none — keyring version of request_fingerprint; NULL for an unkeyed digest';
COMMENT ON COLUMN api_idempotency_keys.request_fingerprint IS 'pd:none — keyed digest of the canonical request; an unkeyed SHA-256 where request_fingerprint_key is NULL';
COMMENT ON COLUMN api_idempotency_keys.request_fingerprint_key IS 'pd:none — keyring version of request_fingerprint; NULL for an unkeyed digest';
