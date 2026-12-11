-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A rotation derives its successor from a server-held key, the spent token and this seed, so a replay of
-- the spent token inside the reuse grace is answered with that same successor. Only the latest spent token
-- keeps one.
ALTER TABLE auth_refresh_tokens ADD COLUMN successor_seed BYTEA;

COMMENT ON COLUMN auth_refresh_tokens.successor_seed IS 'pd:none — random seed of the successor token; derives nothing without the server-held successor key, which never reaches the database';
