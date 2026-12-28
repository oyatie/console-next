-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A first sign-in code that lives for days opens only together with the person's birth date.
ALTER TABLE auth_bootstrap_credentials ADD COLUMN birth_date_tries SMALLINT
    CHECK (birth_date_tries IS NULL OR (birth_date_tries BETWEEN 0 AND 5));
COMMENT ON COLUMN auth_bootstrap_credentials.birth_date_tries IS
    'pd:none — wrong birth dates this code still takes; NULL asks for none';

-- One handed out ahead of the first working day opens nothing before it.
ALTER TABLE auth_bootstrap_credentials ADD COLUMN starts_at TIMESTAMPTZ;
COMMENT ON COLUMN auth_bootstrap_credentials.starts_at IS
    'pd:none — when the code begins to open the account; NULL: from its issue on';
