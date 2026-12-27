-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — let a certificate's business line hold only one of its two names while the certificate is incomplete.
-- contract-of: 0257
SET LOCAL lock_timeout = '2s';

-- A certificate typed in part is kept (needs_confirmation), so a line may still miss its sector or its item: the missing
-- one is blank, never both. Every existing row stays valid, a complete certificate is still refused with a blank one, and
-- a binary that predates this reads a blank as a blank name.
-- Rollback: void the certificates awaiting confirmation that hold such a line, then restore the two checks (NOT VALID).
ALTER TABLE business_registration_business_types
    DROP CONSTRAINT business_registration_business_types_sector_as_printed_check,
    DROP CONSTRAINT business_registration_business_types_item_as_printed_check,
    ADD CONSTRAINT business_registration_business_types_named CHECK (
        char_length(btrim(sector_as_printed)) <= 100 AND char_length(btrim(item_as_printed)) <= 200
        AND btrim(sector_as_printed || item_as_printed) <> '');
