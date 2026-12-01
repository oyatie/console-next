-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Release an equipment slot when its inspection is cancelled.
-- contract-of: 0018
SET LOCAL lock_timeout = '2s';

CREATE UNIQUE INDEX inspection_reserved_slot ON regular_inspection_schedules
    (branch_id, equipment_id, due_date, cycle) WHERE status <> 'CANCELLED';

DO $$
DECLARE original_slot_constraint name;
BEGIN
    SELECT conname INTO STRICT original_slot_constraint FROM pg_constraint
    WHERE conrelid = 'regular_inspection_schedules'::regclass AND contype = 'u'
      AND pg_get_constraintdef(oid) = 'UNIQUE (branch_id, equipment_id, due_date, cycle)';
    EXECUTE format('ALTER TABLE regular_inspection_schedules DROP CONSTRAINT %I', original_slot_constraint);
END $$;
