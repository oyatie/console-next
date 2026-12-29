//! BW-10 the import plan: what one candidate row of a run will do, decided
//! from the row, the people on file and the operator's decisions. Identity is
//! the employee number (or an alias), then the resident registration number
//! keyed hash (decisions #25); a row matching neither waits for the operator
//! when it resembles people on file. Pure: the adapter loads the facts and
//! stores the plan.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
#[path = "plan_input.rs"]
mod input;
pub use input::{Decisions, Exclusion, IdentityPick, ImportRow};
use time::Date;
use uuid::Uuid;

use super::numbering::Numbering;

/// The legal entity text of a person whose legal entity nobody decided yet
/// (r3:hire-01): an import never guesses one, and the unplaced queue shows them
/// as "legal entity undetermined".
pub const ENTITY_UNDECIDED: &str = "법인 미정";

/// A person on file, as the plan compares them (merged-away rows excluded).
#[derive(Clone, Default)]
pub struct OnFile {
    pub id: Uuid,
    pub employee_number: Option<String>,
    pub name: String,
    /// Identity key under the roster database collation.
    pub name_key: String,
    pub status: String,
    pub company: String,
    /// Where they are placed today (or first, before their hire date).
    pub workplace_id: Option<Uuid>,
    /// Whether any assignment is on record, one that has yet to start included.
    pub assigned: bool,
    /// Every name their workplace has borne, and their department: an older file may still say one.
    pub workplace_names: Vec<String>,
    pub unit_names: Vec<String>,
    pub birth_date: Option<Date>,
    /// The first day of every employment period (registration, ONBOARD, REHIRE).
    pub period_starts: Vec<Date>,
    pub exit_date: Option<Date>,
    pub org_unit: Option<String>,
    pub org_unit_id: Option<Uuid>,
    /// The department and workplace an earlier file named that bound none, kept for the unplaced queue.
    pub unresolved_org_unit: Option<String>,
    pub unresolved_workplace: Option<String>,
    pub job: Option<String>,
    pub position: Option<String>,
    pub worksite_name: Option<String>,
    pub worksite_address: Option<String>,
    /// The employment profile's employment type; `None`: not recorded, or no profile yet.
    pub employment_type: Option<String>,
    pub contract_start_date: Option<String>,
    pub contract_end_date: Option<String>,
    pub probation_end_date: Option<String>,
    /// The probation was confirmed as ended: its date is no longer changed.
    pub probation_confirmed: bool,
    /// The person's latest leave of absence.
    pub leave: Option<LeaveOnFile>,
    /// The head's `updated_at` (RFC 3339): apply refuses if it moved.
    pub observed: String,
    /// IMPORT-2: the legacy v1 keyed hash of the stored resident registration number, if any.
    pub rrn_hmac: Option<Vec<u8>>,
    /// Tenant-bound v2+ blind index of the stored resident registration number, if any.
    pub rrn_hmac_v2: Option<Vec<u8>>,
    /// IMPORT-2: earlier employee numbers that still find this person.
    pub aliases: Vec<String>,
    /// Current persisted identity type (`RRN`, `ARC`, `DOMESTIC_RESIDENCE`, `NOT_ISSUED`).
    pub id_type: Option<String>,
    /// The roster facts recorded for the person, by correction field, in stored form.
    pub facts: BTreeMap<String, String>,
}

/// A recorded leave of absence, as an updated sheet is compared with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaveOnFile {
    pub start_date: String,
    pub leave_type: Option<String>,
    pub expected_return_date: Option<String>,
}

impl std::fmt::Debug for OnFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnFile")
            .field("id", &self.id)
            .field("employee_number", &self.employee_number)
            .field("name", &self.name)
            .field("status", &self.status)
            .field("company", &self.company)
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
            .field("aliases", &self.aliases)
            .finish_non_exhaustive()
    }
}

/// The group answers a run takes (`Decisions::group_answers`).
pub const GROUP_ANSWERS: [(&str, &[&str]); 2] = [
    ("workplace_conflict", &["follow_unit", "follow_workplace"]),
    ("status_conflict", &["pre_hire"]),
];

/// The changes that show a [`FirstPlace`]: an assignment and its head, not corrected fields.
pub const PLACE_FIELDS: [&str; 3] = ["company", "workplace", "org_unit"];

/// One field the row changes (`from` is the value on file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldChange {
    pub field: &'static str,
    pub from: Option<String>,
    pub to: String,
}

/// A roster fact the row records: a new person's first value (`from` none) or
/// an existing person's changed one. Written through the correction ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FactChange {
    pub field: String,
    pub from: Option<String>,
    pub to: String,
}

/// A difference import never writes for an existing person, with where it
/// is done instead: `lifecycle_transfer` (personnel order), `placement` (the queue of
/// people with no workplace), `lifecycle` (contract renewal), `leave` (leave of absence),
/// `correction`, `exit_case` (exit processing), `rehire` (rehire); `worksite_address`: a file that
/// gives the address with it; `former`: nowhere, the record of someone who left stays as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Deferred {
    pub field: &'static str,
    pub from: Option<String>,
    pub to: Option<String>,
    pub route: &'static str,
}

/// A person a row without an employee number may be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub status: String,
    /// `rrn`, `name_birth_date` or `name_only`.
    pub basis: &'static str,
    /// IMPORT-2 (namesakes): what tells namesakes apart, never a name suffix.
    pub company: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_unit: Option<String>,
    /// `1990-01-**`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub birth_date_masked: Option<String>,
}

/// IMPORT-2 (decisions #26): a leave of absence the file records for a new
/// person, applied as a setup fact from its start date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetupLeave {
    pub start_date: String,
    pub leave_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_return_date: Option<String>,
}

/// The values a new person is created with (dates `YYYY-MM-DD`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewPerson {
    /// `None`: the next tenant number is assigned at apply.
    pub employee_number: Option<String>,
    pub status: &'static str,
    /// `None`: the file gave no hire date; the person comes in flagged `missing_hire_date`.
    pub hire_date: Option<String>,
    pub exit_date: Option<String>,
    pub birth_date: Option<String>,
    pub org_unit: Option<String>,
    pub org_unit_id: Option<Uuid>,
    /// First load of a former employee (Labor Standards Act §42 retention): the
    /// migration mark.
    pub migrated_former: bool,
    /// MR-7: the workplace the person is placed at from the hire date (its legal
    /// entity follows); `None`: unplaced.
    pub workplace_id: Option<Uuid>,
    /// MR-7: the employment profile's employment type; `None`: no profile yet.
    pub employment_type: Option<String>,
    /// A unit name that resolved to no unit: kept as the person's source
    /// value ("unplaced · source department").
    pub unresolved_org_unit: Option<String>,
    /// The departments the file's department cell names, outermost first (one for a
    /// plain name), for the setup that creates the ones the console lacks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub org_unit_path: Vec<String>,
    /// IMPORT-2: where the employee number came from (`file`, `rule`, `manual`);
    /// `None` with no number: "no employee number assigned".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number_source: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leave: Option<SetupLeave>,
    /// W03: why a current person comes in unplaced: `unit_unknown`,
    /// `unit_ambiguous`, `unit_left_unplaced` (the operator's `null`),
    /// `workplace_unknown` (a bound unit under no open workplace), `no_place` (no
    /// department and no workplace text that binds); `None`: placed, or a former
    /// employee.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unplaced_reason: Option<&'static str>,
    /// r3:hire-16: the worker register facts a new person's first records take:
    /// sex, and the employment profile's contract end date and probation end date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probation_end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id_type: Option<String>,
    /// Non-blocking data-health / review flags carried by this planned row (e.g. `missing_hire_date`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data_health_flags: Vec<&'static str>,
}

/// The first place of a person on file nobody had placed, written as a new person's is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirstPlace {
    /// Placed here (its legal entity follows) from `hire_date`; `None`: from the day of the apply.
    pub workplace_id: Uuid,
    pub hire_date: Option<String>,
    /// The department they join; `None`: the file names none, or they are in one already.
    pub org_unit_id: Option<Uuid>,
    pub org_unit: Option<String>,
    /// The departments the cell names, outermost first, for the setup that creates them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub org_unit_path: Vec<String>,
    /// The file's department that bound none, and why, as for a new person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unresolved_org_unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unplaced_reason: Option<&'static str>,
    /// Nobody had decided their legal entity: it becomes the workplace's.
    pub first_entity: bool,
    /// What the place found, for the undo of the run: the department they were in, and the
    /// earlier file's department text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_unit_id_before: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unresolved_before: Option<String>,
}

/// The per-row result of the dry run. `outcome` is one of `insert`, `update`,
/// `unchanged`, `excluded`, `refused`, `unresolved_identity`; apply runs only
/// when every row is one of the first four. An unknown unit is no longer a
/// question that blocks apply: the person comes in unplaced (MR-7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedRow {
    pub source_key: String,
    pub sheet: String,
    pub row: i32,
    pub name: String,
    pub outcome: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
    /// `update`: the head `updated_at` the plan saw.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diff: Vec<FieldChange>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deferred: Vec<Deferred>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_person: Option<NewPerson>,
    /// `update`: the place written with the row's `company`, `workplace` and `org_unit` changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_place: Option<FirstPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal_code: Option<&'static str>,
    /// `refused`: which cell (e.g. `hire_date` for `invalid_date`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal_field: Option<&'static str>,
    /// `end_before_contract_start`: the contract start on record, which no screen shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal_recorded: Option<String>,
    /// The file's unit name that bound no unit (the person is unplaced).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_name: Option<String>,
    /// The file's workplace text that named no workplace (MR-7).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workplace_name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Candidate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusion_code: Option<String>,
    /// IMPORT-2: how the person on file was found (`employee_number`,
    /// `alias`, `rrn`, `pick`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_by: Option<&'static str>,
    /// `insert` / `update`: the roster facts this row records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<FactChange>,
    /// Fact targets whose cell could not be read; nothing is recorded for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts_unread: Vec<String>,
    /// `insert` / `update`: the staged facts this row records (home address, personal
    /// email, note, and the mobile phone of a person on file), by name alone; the settle
    /// takes the values from the stage. `rrn`: the first registration number recorded for
    /// a person on file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staged_facts: Vec<String>,
    /// Staged facts the person's record already holds and the uploader cannot read, and the
    /// uploader's own mobile phone: kept and named in the review.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staged_kept: Vec<String>,
    /// The file's exit cells of a row that is held, or of which one is not taken over.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_cells: Vec<super::exit_day::ExitCell>,
}

impl PlannedRow {
    /// Whether apply may proceed past this row.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        matches!(self.outcome, "insert" | "update" | "unchanged" | "excluded")
    }
}

/// The tenant-level facts every row is planned against.
#[derive(Debug, Clone)]
pub struct PlanFacts<'a> {
    pub company_workplaces: &'a BTreeMap<String, Vec<Uuid>>,
    pub people: &'a [OnFile],
    /// Unit name → ids of the ACTIVE units with that name.
    pub units: &'a BTreeMap<String, Vec<Uuid>>,
    /// Department path → ids of the ACTIVE units it leads to: each chain of two or more
    /// departments, outermost first and joined with ` > `, that ends at a unit.
    pub unit_paths: &'a BTreeMap<String, Vec<Uuid>>,
    /// Unit id → the open workplace it sits in (itself or an ancestor).
    pub unit_workplaces: &'a BTreeMap<Uuid, Uuid>,
    /// Open workplace id → the name of its legal entity, where that is confirmed.
    pub entity_names: &'a BTreeMap<Uuid, String>,
    /// Workplace name → ids of the open workplaces with that name.
    pub workplaces: &'a BTreeMap<String, Vec<Uuid>>,
    pub today: Date,
    /// No payroll period is approved yet, so former employees may still be
    /// loaded as EXITED (W-05).
    pub former_load_open: bool,
    /// IMPORT-2: the numbering rules and the numbers in use.
    pub numbering: &'a Numbering,
    /// The tenant has not gone live: a value the file leaves out or nobody mapped is flagged
    /// for backfill and the person comes in, where after go-live it is asked first.
    pub setup: bool,
    /// The departments this setup run plans, not on file: a company-level department is
    /// judged against what is on file only, so a row reads it the same in both passes.
    pub planned_units: Option<&'a BTreeSet<Uuid>>,
}
