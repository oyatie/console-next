// SPDX-License-Identifier: LicenseRef-Proprietary
//! Pure inverse import plan and rollback admission.

use serde::Serialize;
use serde::ser::{SerializeStruct, Serializer};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Basis {
    Direct,
    StepUp,
    SecondPerson,
}

/// A routed request is timed at filing, including when it is decided later.
pub fn basis(
    setup: bool,
    applied_at: OffsetDateTime,
    filed_at: OffsetDateTime,
    window_days: i64,
    routed: bool,
) -> Result<Basis, &'static str> {
    if setup {
        Ok(Basis::Direct)
    } else if filed_at >= applied_at + Duration::days(window_days) {
        Err("import_rollback_window_closed")
    } else if routed {
        Ok(Basis::SecondPerson)
    } else {
        Ok(Basis::StepUp)
    }
}

pub fn check_run(status: &str, ledger_complete: bool, pending: bool) -> Result<(), &'static str> {
    match status {
        "ROLLED_BACK" => Err("import_run_already_rolled_back"),
        "APPLIED" if !ledger_complete => Err("import_run_predates_ledger"),
        "APPLIED" if pending => Err("import_rollback_pending"),
        "APPLIED" => Ok(()),
        _ => Err("import_run_not_applied"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockerKind {
    WorkRecord,
    ChangedSince,
    LaterRun,
    AccountLinked,
}

/// Record provenance comes from the effect ledger, never dates or comments.
#[derive(Debug, Default)]
pub struct Dependencies {
    /// `None` is a record that no import run wrote.
    pub work_record_runs: Vec<Option<Uuid>>,
    /// The run gave this person on file their place: later work stands on it as on a registration.
    pub placed: bool,
    pub changed_since: bool,
    pub later_run: bool,
    pub account_linked: bool,
}

impl Dependencies {
    #[must_use]
    pub fn kinds(&self, run: Uuid, inserted: bool) -> Vec<BlockerKind> {
        [
            (
                (inserted || self.placed)
                    && self
                        .work_record_runs
                        .iter()
                        .any(|source| *source != Some(run)),
                BlockerKind::WorkRecord,
            ),
            (self.changed_since, BlockerKind::ChangedSince),
            (self.later_run, BlockerKind::LaterRun),
            (inserted && self.account_linked, BlockerKind::AccountLinked),
        ]
        .into_iter()
        .filter_map(|(blocked, kind)| blocked.then_some(kind))
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct InverseField {
    pub field: String,
    pub current: Option<String>,
    pub before: Option<String>,
}

/// A value the reveal governs, and the free-text note, is served, and digested, as its
/// mask; the rollback restores the value itself.
impl Serialize for InverseField {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let reveal = crate::profile::mask::RevealField::from_column(&self.field);
        let note = matches!(self.field.as_str(), "register_note" | "emergency_contacts");
        let shown = |value: &Option<String>| match (value, reveal) {
            (Some(value), Some(reveal)) => Some(reveal.masked(value)),
            (Some(_), None) if note => Some(super::facts::STAGED_MASK.to_owned()),
            (value, _) => value.clone(),
        };
        let mut out = serializer.serialize_struct("InverseField", 3)?;
        out.serialize_field("field", &self.field)?;
        out.serialize_field("current", &shown(&self.current))?;
        out.serialize_field("before", &shown(&self.before))?;
        out.end()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct InverseRow {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub inserted: bool,
    pub fields: Vec<InverseField>,
    pub effects: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Blocker {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    /// Filled once every blocker is known.
    pub employee_name: Option<String>,
    pub kind: BlockerKind,
    pub field: Option<String>,
    pub record: String,
    pub since: String,
}

/// Field changes already explain why this person's rollback is blocked.
pub fn remove_redundant_changed_since(blockers: &mut Vec<Blocker>) {
    let field_changes: std::collections::BTreeSet<_> = blockers
        .iter()
        .filter(|b| b.kind == BlockerKind::ChangedSince && b.field.is_some())
        .map(|b| b.employee_id)
        .collect();
    blockers.retain(|b| {
        b.kind != BlockerKind::ChangedSince
            || b.field.is_some()
            || !field_changes.contains(&b.employee_id)
    });
}

/// Canonical plan order makes the digest independent of SQL result order.
pub fn preview_digest(
    rows: &[InverseRow],
    blockers: &[Blocker],
) -> Result<String, serde_json::Error> {
    let mut rows = rows.to_vec();
    for row in &mut rows {
        row.fields.sort();
        row.effects.sort();
    }
    rows.sort();
    let mut blockers = blockers.to_vec();
    blockers.sort();
    let bytes = serde_json::to_vec(&(rows, blockers))?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
#[path = "rollback_tests.rs"]
mod tests;
