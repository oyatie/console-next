-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Offer separate Consulting view and management role lines without granting access.
-- contract-of: 20261113070000000
SET LOCAL lock_timeout = '2s';
ALTER TABLE access_role_lines DROP CONSTRAINT access_role_lines_domain_check;
ALTER TABLE access_role_lines ADD CONSTRAINT access_role_lines_domain_check CHECK (domain IN ('org','hr_basic','appointment','exit','attendance','pay','bank','evaluation','discipline','sensitive','documents','notice','access','audit','settings','exceptions','retention','tenant','support_access','todo_request','consulting','consulting_actions')) NOT VALID;
ALTER TABLE access_role_lines VALIDATE CONSTRAINT access_role_lines_domain_check;
