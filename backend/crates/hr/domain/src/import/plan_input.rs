//! Workbook source values and explicit review decisions.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::OnFile;
use crate::import::cells::parse_import_date;
use crate::import::exit_day::ExitCell;

/// One candidate row as the workbook gave it (cells trimmed, empty = None).
#[derive(Clone, Default)]
pub struct ImportRow {
    pub source_key: String,
    pub sheet: String,
    pub row: i32,
    pub name: String,
    /// Identity key under the roster database collation.
    pub name_key: String,
    pub company: String,
    pub company_brn: Option<String>,
    pub employee_number: Option<String>,
    pub hire_date: Option<String>,
    pub exit_date: Option<String>,
    /// The row's filled exit cells, which the exit date is read from.
    pub exit_cells: Vec<ExitCell>,
    /// Why they do not say one day.
    pub exit_unread: Option<&'static str>,
    pub birth_date: Option<String>,
    pub org_unit: Option<String>,
    pub job: Option<String>,
    pub position: Option<String>,
    pub workplace: Option<String>,
    pub worksite_name: Option<String>,
    pub worksite_address: Option<String>,
    /// Employment type as the file wrote it (a code or a label the operator maps).
    pub employment_type: Option<String>,
    /// IMPORT-2: employment status, leave start date and leave type as the file wrote them.
    pub status: Option<String>,
    pub leave_start_date: Option<String>,
    pub leave_type: Option<String>,
    /// Expected return date (required for childcare leave and maternity leave).
    pub leave_return_date: Option<String>,
    /// IMPORT-2: the legacy v1 keyed hash of the row's resident registration number (never
    /// the number).
    pub rrn_hmac: Option<Vec<u8>>,
    /// Tenant-bound v2+ blind index of the row's resident registration number.
    pub rrn_hmac_v2: Option<Vec<u8>>,
    /// All tenant-bound v2+ blind-index candidates for multi-version keyring rotation.
    pub rrn_hmac_v2_candidates: Vec<Vec<u8>>,
    /// W12: the row has a mobile phone (the number stays in the stored row).
    pub has_phone: bool,
    /// r3:hire-16: `MALE` / `FEMALE` from the sex column or the resident
    /// registration number.
    pub sex: Option<String>,
    /// r3:hire-16: contract end date and probation end date as the file wrote them.
    pub contract_end_date: Option<String>,
    pub probation_end_date: Option<String>,
    /// Explicit identity type (`RRN`, `ARC`, `DOMESTIC_RESIDENCE`, `NOT_ISSUED`).
    pub id_type: Option<String>,
    /// Inferred identity class (`RRN` or `ARC`) from the sealed registration number's 7th digit.
    pub inferred_id_type: Option<String>,
    /// The birth date the row's registration number says. It fills an empty one and never tells people apart: many a
    /// birthday on file differs from the one in the number.
    pub number_birth_date: Option<time::Date>,
    /// Whether this row supplied a registration number cell.
    pub has_rrn: bool,
    /// Parse or Mod-11 validation failure detected when scanning the RRN cell.
    pub rrn_validation_error: Option<String>,
    /// The workplace comes from the sheet's label above its header (one place for
    /// the whole sheet): departments are matched in that workplace only.
    pub file_place: bool,
    /// Roster facts the row gives (nationality, residence status, first hire date and
    /// the like), by correction field, each already read into its stored form.
    pub facts: BTreeMap<String, String>,
    /// Fact targets whose cell could not be read: left off the person, named in the plan.
    pub facts_unread: Vec<String>,
    /// The staged facts the row gives (home address, personal email, note), by name: their
    /// values stay in the stage and never reach the planner.
    pub staged_facts: Vec<String>,
    /// What the operator chose for the row's department and workplace texts in an earlier import:
    /// it tells a recorded person's own place from another one, and places nobody.
    pub chosen_unit: Option<Uuid>,
    pub chosen_workplace: Option<Uuid>,
}

impl std::fmt::Debug for ImportRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportRow")
            .field("source_key", &self.source_key)
            .field("sheet", &self.sheet)
            .field("row", &self.row)
            .field("name", &self.name)
            .field("company", &self.company)
            .field("employee_number", &self.employee_number)
            .field(
                "rrn_hmac",
                &self
                    .rrn_hmac
                    .as_ref()
                    .map(|h| format!("[redacted; {} bytes]", h.len())),
            )
            .field(
                "rrn_hmac_v2",
                &self
                    .rrn_hmac_v2
                    .as_ref()
                    .map(|h| format!("[redacted; {} bytes]", h.len())),
            )
            .field(
                "rrn_hmac_v2_candidates",
                &format_args!(
                    "[redacted; {} candidates]",
                    self.rrn_hmac_v2_candidates.len()
                ),
            )
            .field("has_phone", &self.has_phone)
            .field("file_place", &self.file_place)
            .finish_non_exhaustive()
    }
}

impl ImportRow {
    /// The key two rows of one file share when they carry one registration number
    /// (one run seals every row with the same key version).
    #[must_use]
    pub fn identity_hash(&self) -> Option<&[u8]> {
        self.rrn_hmac_v2.as_deref().or(self.rrn_hmac.as_deref())
    }

    /// All tenant-bound v2+ blind-index hashes carried by this row.
    pub fn v2_hashes(&self) -> impl Iterator<Item = &[u8]> {
        self.rrn_hmac_v2
            .as_deref()
            .into_iter()
            .chain(self.rrn_hmac_v2_candidates.iter().map(Vec::as_slice))
    }

    /// The file's birth date is not the one the row's registration number says.
    #[must_use]
    pub fn birth_dates_differ(&self) -> bool {
        let file = self.birth_date.as_deref().and_then(parse_import_date);
        (file.zip(self.number_birth_date)).is_some_and(|(file, number)| file != number)
    }

    /// Compare RRN blind indexes between `self` and `person`: prefers v2+ when both
    /// carry v2, otherwise falls back to v1 during N-1 rollout/backfill.
    #[must_use]
    pub fn matches_person_rrn(&self, person: &OnFile) -> Option<bool> {
        let has_row_v2 = self.rrn_hmac_v2.is_some() || !self.rrn_hmac_v2_candidates.is_empty();
        if has_row_v2 && let Some(person_v2) = person.rrn_hmac_v2.as_deref() {
            return Some(self.v2_hashes().any(|candidate| candidate == person_v2));
        }
        if let (Some(row_v1), Some(person_v1)) =
            (self.rrn_hmac.as_deref(), person.rrn_hmac.as_deref())
        {
            return Some(row_v1 == person_v1);
        }
        None
    }
}

/// The operator's choice for a row without an employee number that resembles
/// people on file: one of them (`employee_id`), or a new person (`null`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityPick {
    pub employee_id: Option<Uuid>,
}

/// A row left out of the import (BW-07 domain `import_exclude`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exclusion {
    pub reason_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What the operator decided on the dry run; stored with the run, so the
/// apply re-plans with exactly these.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decisions {
    /// Imported company alias → a certificate-confirmed entity's primary workplace, or unresolved.
    #[serde(default)]
    pub company_map: BTreeMap<String, Option<Uuid>>,
    /// A department text's answer key ([`crate::import::names::answer_key`]: the text, within
    /// its legal entity and workplace when the row names them) → an ACTIVE unit id, or
    /// `null`: unplaced (no unit). An unknown name the operator did not answer is unplaced too.
    #[serde(default)]
    pub unit_map: BTreeMap<String, Option<Uuid>>,
    /// A workplace text's answer key ([`crate::import::names::answer_key`]: the text, within
    /// its legal entity when the row names one) → an open workplace id, or `null`: not a
    /// workplace (a site name), so it places nobody.
    #[serde(default)]
    pub workplace_map: BTreeMap<String, Option<Uuid>>,
    /// Employment type text in the file → an employment type code, or `null`:
    /// leave it empty ("information not entered"). The codes themselves map
    /// without an answer.
    #[serde(default)]
    pub employment_type_map: BTreeMap<String, Option<String>>,
    /// `source_key` → the person a row without an employee number is.
    #[serde(default)]
    pub identity: BTreeMap<String, IdentityPick>,
    /// `source_key` → why the row is left out.
    #[serde(default)]
    pub exclusions: BTreeMap<String, Exclusion>,
    /// IMPORT-2: employment status text → status code (`ACTIVE`, `ON_LEAVE`, ...).
    #[serde(default)]
    pub status_map: BTreeMap<String, String>,
    /// IMPORT-2: leave type text (`""` when the cell is empty) → leave type.
    #[serde(default)]
    pub leave_type_map: BTreeMap<String, String>,
    /// IMPORT-2: `source_key` → the employee number the operator gives a row
    /// without one.
    #[serde(default)]
    pub employee_numbers: BTreeMap<String, String>,
    /// W05: `reason` or `reason:field` → why every such row is left out
    /// (`plan_group`). A row's own `exclusions` entry wins.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub group_exclusions: BTreeMap<String, Exclusion>,
    /// r3:hire-19: one answer for a conflict pattern, never row by row —
    /// `workplace_conflict` → `follow_unit` (the department's workplace) or
    /// `follow_workplace` (the work location, the department left unplaced);
    /// `status_conflict` → `pre_hire` (employed with a future hire date comes
    /// in as pending hire).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub group_answers: BTreeMap<String, String>,
    /// `source_key` -> inline cell repairs (`field` -> repaired value) applied on dry run.
    /// `exit_date:<column>` answers one exit cell of the row: a date, or `not_exit`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cells: BTreeMap<String, BTreeMap<String, String>>,
}
