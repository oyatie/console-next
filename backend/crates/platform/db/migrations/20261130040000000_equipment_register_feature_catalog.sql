-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — register the equipment register permission keys in existing reference data.
SET LOCAL lock_timeout = '2s';

INSERT INTO feature_catalog (feature_key) VALUES
    ('equipment_register_read'),
    ('equipment_register_edit'),
    ('equipment_register_import')
ON CONFLICT (feature_key) DO NOTHING;
