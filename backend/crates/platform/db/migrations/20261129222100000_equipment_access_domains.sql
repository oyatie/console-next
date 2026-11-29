-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Offer scoped asset, cost, and independent rental lifecycle grants.
-- contract-of: 20261129155000000
SET LOCAL lock_timeout = '2s';
ALTER TABLE access_role_lines DROP CONSTRAINT access_role_lines_domain_check;
ALTER TABLE access_role_lines ADD CONSTRAINT access_role_lines_domain_check CHECK (domain IN ('org','hr_basic','appointment','exit','attendance','pay','bank','evaluation','discipline','sensitive','documents','notice','access','audit','settings','exceptions','retention','tenant','support_access','todo_request','consulting','consulting_actions','inspection_scheduling','inspection_rounds','equipment_register','equipment_import','equipment_ledger','equipment_quotes','rental_observation','rental_registration','rental_quoting','rental_approval','rental_delivery','rental_inspection','rental_assessment','rental_disposition')) NOT VALID;
ALTER TABLE access_role_lines VALIDATE CONSTRAINT access_role_lines_domain_check;
