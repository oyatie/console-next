-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- True on the one kind of code that may add a passkey beside an existing one: its owner made it after asserting a
-- passkey. Every other code, also one the previous release wrote, holds nothing here and gets no such right.
ALTER TABLE auth_bootstrap_credentials ADD COLUMN adds_passkey BOOLEAN;
COMMENT ON COLUMN auth_bootstrap_credentials.adds_passkey IS 'pd:none — whether the code registers one passkey beside the existing ones';
