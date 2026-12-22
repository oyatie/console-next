-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- Where an emergency contact came from, and when the employee confirmed it. A roster import
-- records a contact the employee has not confirmed (source IMPORT, contact_notified false);
-- the employee's own save confirms it. Both columns are nullable with no backfill: a binary
-- from before this release inserts without them, and its rows read as before.
ALTER TABLE employee_emergency_contacts
    ADD COLUMN source TEXT NULL CHECK (source IS NULL OR (source IN ('IMPORT', 'HR', 'EMPLOYEE')));
ALTER TABLE employee_emergency_contacts
    ADD COLUMN confirmed_at TIMESTAMPTZ NULL CHECK (confirmed_at IS NULL OR (contact_notified));

COMMENT ON COLUMN employee_emergency_contacts.source IS
    'pd:none — who recorded the contact: IMPORT (a roster, unconfirmed), HR or EMPLOYEE; NULL = before sources were kept';
COMMENT ON COLUMN employee_emergency_contacts.confirmed_at IS
    'pd:personal — when the employee confirmed the contact and that it was told; NULL = not confirmed by the employee';
