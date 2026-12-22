-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- Resolved approver account ids are personal data, as assigned_user_id is.
-- pd-upgrade: org_change_approval_steps.eligible_user_ids none -> personal
COMMENT ON COLUMN org_change_approval_steps.eligible_user_ids IS
    'pd:personal — optional resolved set of eligible approver user ids for co-head consensus steps';
