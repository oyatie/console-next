//! Setup-phase department batches (MR-12, decisions #18 and #20): create,
//! rename, move and dissolve departments in one transaction, each change
//! pinned to the version the client read, every batch undoable until go-live.
//!
//! There is one department kind: the level is never asked. A department
//! created with a `workplace_id` sits directly in that workplace; with a
//! parent (an existing unit, or the `ref` of a unit created earlier in the same
//! batch) it sits under that department or workplace unit.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Where a created or moved department goes: exactly one of the three.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgParent {
    /// Directly in this workplace (its own unit).
    pub workplace_id: Option<Uuid>,
    /// Under this existing unit (a department, or a workplace's own unit).
    pub parent_org_unit_id: Option<Uuid>,
    /// Under the unit created earlier in this batch with this `ref`.
    pub parent_ref: Option<String>,
}

/// One change in a batch. Fields are optional on the wire so a missing one
/// is a 422 with a field pointer (`ops[2].expected_version`), not a parse error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrgSetupOp {
    Create {
        /// A client label later ops of the same batch can name as `parent_ref`.
        #[serde(rename = "ref")]
        client_ref: Option<String>,
        name: Option<String>,
        #[serde(flatten)]
        parent: OrgParent,
        /// Department code (G5): `[A-Za-z0-9_-]` ≤ 20, unique among active departments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        /// Department head (D19): someone who has not left; may sit outside the unit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        head_employee_id: Option<Uuid>,
    },
    Rename {
        org_unit_id: Option<Uuid>,
        expected_version: Option<i32>,
        name: Option<String>,
    },
    Move {
        org_unit_id: Option<Uuid>,
        expected_version: Option<i32>,
        #[serde(flatten)]
        parent: OrgParent,
    },
    /// Dissolve the department and the departments under it. Refused while
    /// anyone who has not left is placed in any of them.
    Dissolve {
        org_unit_id: Option<Uuid>,
        expected_version: Option<i32>,
    },
    /// Department code and department head (G5, D19), both the full new
    /// values (`null` clears). The attribute keys are the ones the org change's
    /// `SET_ORG_UNIT_DETAILS` writes, so one read serves both phases.
    SetDetails {
        org_unit_id: Option<Uuid>,
        expected_version: Option<i32>,
        code: Option<String>,
        head_employee_id: Option<Uuid>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgSetupBatch {
    pub ops: Vec<OrgSetupOp>,
    /// The day every change of the batch takes effect; today when absent.
    /// Never after today, never before the record it stands on.
    #[serde(default, with = "crate::iso_date::option")]
    pub effective_date: Option<time::Date>,
}

/// One unit a batch (or its undo) changed, and the version it left it at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgSetupUnit {
    pub op_index: usize,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub client_ref: Option<String>,
    pub org_unit_id: Uuid,
    pub version: i64,
}

/// What a batch did: the receipt its "Undo" names.
#[derive(Debug, Clone, Serialize)]
pub struct OrgSetupReceipt {
    pub batch_id: Uuid,
    pub change_mode: String,
    pub units: Vec<OrgSetupUnit>,
}

/// What undoing a batch would do to people: how many it places elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UndoRehearsal {
    pub people: i64,
}

/// A row of "Setup phase records" for departments: one batch or undo.
#[derive(Debug, Clone, Serialize)]
pub struct OrgSetupBatchView {
    pub id: Uuid,
    /// `APPLY` or `UNDO`.
    pub kind: String,
    pub undoes: Option<Uuid>,
    pub undone_by: Option<Uuid>,
    /// An APPLY not yet undone, while the tenant is in setup.
    pub undoable: bool,
    /// What stands in the way of this undo: `WORKPLACES` | `DEPARTMENTS` | `LATER_CHANGE` | `PARENT` |
    /// `PEOPLE` | `RECORDS`, or `OTHER` for what the reader may not see.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo_blocked_by: Option<String>,
    /// The batch whose undo clears the way, when one surely does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo_first: Option<Uuid>,
    pub units: Vec<OrgSetupUnit>,
    pub actor_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_names: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_mode: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: time::OffsetDateTime,
}

#[cfg(test)]
mod dated_tests {
    use super::OrgSetupBatch;

    #[test]
    fn a_batch_reads_its_date_and_needs_none() -> Result<(), serde_json::Error> {
        let dated: OrgSetupBatch =
            serde_json::from_str(r#"{"ops":[],"effective_date":"2021-03-02"}"#)?;
        assert_eq!(
            dated.effective_date,
            Some(time::macros::date!(2021 - 03 - 02))
        );
        let undated: OrgSetupBatch = serde_json::from_str(r#"{"ops":[]}"#)?;
        assert_eq!(undated.effective_date, None);
        let two_digit = r#"{"ops":[],"effective_date":"21.03.02"}"#;
        assert!(serde_json::from_str::<OrgSetupBatch>(two_digit).is_err());
        Ok(())
    }
}
