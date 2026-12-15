-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- Whether designating this holder added SUPER_ADMIN to the account, so release takes back only
-- that role and never one the account held before. Older writers leave it false, which keeps the
-- role on release as they did.
SET LOCAL lock_timeout = '2s';
ALTER TABLE ops_account_holders
    ADD COLUMN added_super_admin BOOLEAN NOT NULL DEFAULT false;
COMMENT ON COLUMN ops_account_holders.added_super_admin IS
    'pd:none — the designation added SUPER_ADMIN to the account; release removes it again';
