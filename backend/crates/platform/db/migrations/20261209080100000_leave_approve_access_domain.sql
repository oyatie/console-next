-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — register tenant-grantable leave approval domain, feature key, and notifications release module.
-- contract-of: 20261128063000000
SET LOCAL lock_timeout = '2s';

INSERT INTO feature_catalog (feature_key) VALUES ('leave_approve')
ON CONFLICT (feature_key) DO NOTHING;

ALTER TABLE access_role_lines DROP CONSTRAINT access_role_lines_domain_check;
ALTER TABLE access_role_lines ADD CONSTRAINT access_role_lines_domain_check CHECK (domain IN ('org','hr_basic','appointment','exit','attendance','leave','pay','bank','evaluation','discipline','sensitive','documents','notice','access','audit','integrity','settings','exceptions','retention','tenant','support_access','todo_request','consulting','consulting_actions','inspection_scheduling','inspection_rounds','equipment_register','equipment_import','equipment_ledger','equipment_quotes','rental_observation','rental_registration','rental_quoting','rental_approval','rental_delivery','rental_inspection','rental_assessment','rental_disposition','order_read','order_intake','order_assignment','order_work','order_target','order_review','plan_request','plan_review')) NOT VALID;
ALTER TABLE access_role_lines VALIDATE CONSTRAINT access_role_lines_domain_check;

INSERT INTO release_modules (module_key) VALUES ('notifications')
ON CONFLICT (module_key) DO NOTHING;
