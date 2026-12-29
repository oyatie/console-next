// SPDX-License-Identifier: LicenseRef-Proprietary
use super::Record;

/// The ledgered changes of the record (MR-17 identifier corrections, MR-18
/// registration links): each row carries its own before and after.
pub(super) fn ledger(record: Record) -> String {
    let (cols, table, key) = match record {
        Record::Entity | Record::Registration => (
            "'identifier', 0, (c.created_at AT TIME ZONE 'Asia/Seoul')::date, c.created_at, c.change_mode, c.reason_code, \
             u.display_name, c.actor_id, jsonb_build_object(c.field, c.new_value), jsonb_build_object(c.field, c.old_value)",
            "entity_identifier_corrections",
            if matches!(record, Record::Entity) {
                "c.legal_entity_id = $1 AND c.registration_id IS NULL"
            } else {
                "c.registration_id = $1"
            },
        ),
        Record::Workplace => (
            "'registration', 0, c.effective_from, c.created_at, c.change_mode, c.reason_code, u.display_name, c.actor_id, \
             jsonb_build_object('registration_id', c.to_registration_id, 'sub_serial', c.to_sub_serial), \
             jsonb_build_object('registration_id', c.from_registration_id, 'sub_serial', c.from_sub_serial)",
            "workplace_registration_changes",
            "c.workplace_id = $1",
        ),
    };
    format!(
        "SELECT {cols} FROM {table} c LEFT JOIN person_accounts_current u ON u.id = c.actor_id WHERE {key}"
    )
}
