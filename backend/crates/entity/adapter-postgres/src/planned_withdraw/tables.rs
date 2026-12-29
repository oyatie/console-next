// SPDX-License-Identifier: LicenseRef-Proprietary
//! Where a record's dated revisions live.

use crate::history::Record;

/// A record's head and revisions, and the rows each revision holds beside its own.
pub(super) struct Tables {
    pub target: &'static str,
    pub missing: &'static str,
    pub head: &'static str,
    pub revisions: &'static str,
    pub key: &'static str,
    pub parts: &'static [(&'static str, &'static str)],
}

pub(super) const fn tables(record: Record) -> Tables {
    match record {
        Record::Entity => Tables {
            target: "legal_entity",
            missing: "legal_entity_not_found",
            head: "legal_entities",
            revisions: "legal_entity_revisions",
            key: "legal_entity_id",
            parts: &[
                ("legal_entity_representatives", "seq, name"),
                ("legal_entity_directors", "seq, role, name, appointed_on"),
            ],
        },
        Record::Registration => Tables {
            target: "business_registration",
            missing: "registration_not_found",
            head: "business_registrations",
            revisions: "business_registration_revisions",
            key: "registration_id",
            parts: &[
                (
                    "business_registration_business_types",
                    "seq, is_main, sector_as_printed, item_as_printed, nts_code, ksic_code, ksic_label, ksic_version",
                ),
                ("business_registration_co_owners", "seq, name"),
            ],
        },
        Record::Workplace => Tables {
            target: "workplace",
            missing: "workplace_not_found",
            head: "workplaces",
            revisions: "workplace_revisions",
            key: "workplace_id",
            parts: &[],
        },
    }
}
