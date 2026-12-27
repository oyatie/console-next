-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A first sign-in code that lives for days opens only together with the person's birth date.
ALTER TABLE auth_bootstrap_credentials ADD COLUMN birth_date_tries SMALLINT NULL
    CONSTRAINT auth_bootstrap_birth_date_tries CHECK (birth_date_tries BETWEEN 0 AND 5);
COMMENT ON COLUMN auth_bootstrap_credentials.birth_date_tries IS
    'pd:none — wrong birth dates this code still takes; NULL asks for none';
