//! `GET /employees/export.csv?layout=register`: the filtered rows as a
//! worker register (SC-HRR-003; hr-reports-registers §1 L1–L4).
//!
//! Columns follow Labor Standards Act Enforcement Rule Annex Form No. 16
//! (amended 2024-07-29), which carries the Enforcement Decree §20 items:
//! 1 name · 2 sex · 3 date of birth · 4 address · 5 history · 6 kind of work
//! engaged in · 7 date of employment or employment renewal, contract period ·
//! 8 date of and reason for dismissal, exit or death · 9 other necessary
//! matters (Labor Standards Act §41①, Enforcement Decree §20, read 2026-10-03
//! from law.go.kr DRF: Labor Standards Act MST=290781, Enforcement Decree
//! MST=270551, Enforcement Rule MST=269393). Employee number, workplace and
//! affiliation lead each row so a workplace's register can be cut from the
//! file (§41① "for each workplace").
//!
//! An item not recorded is an empty cell, never a guess (HR-6: empty =
//! not entered). Sex, address, history, exit reason and other are the MR-23
//! register facts (`register_facts`); the exit reason is the code's label
//! (system or tenant). Labels only (Labor Standards Act §40): no internal
//! code, id or flag is written.

use sqlx::Row;
use time::Duration;

use crate::HrError;
use crate::directory::read_export::{csv_field, optional_row_text, push_csv_row};
use crate::register_facts::exit_reason::exit_reason_code_sql;
use console_hr_domain::profile::mask::RevealField;
use console_hr_domain::register::{CAREER_NONE, exit_reason_label, sex_label};
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_kernel_core::kr::PhoneE164;

/// Which columns an employee export writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportLayout {
    /// The directory columns (`employees-standard.csv`).
    Standard,
    /// The worker register columns, in Annex Form No. 16 order.
    Register,
}

const REGISTER_HEADER: &str = "사번,성명,성별,생년월일,주소,전화번호,사업장,소속,종사 업무,고용일,갱신일,계약기간,마지막 근무일,퇴직일,퇴직(해고) 사유,이력,그 밖에 필요한 사항\r\n";

/// The company or the workplace a file names: the assigned one's name nearest to `$day`, as the
/// screens show it, else the imported text.
#[macro_export]
#[doc(hidden)]
macro_rules! export_name_sql {
    (company, $day:literal) => {
        $crate::export_name_sql!("legal_entity", $day, "e.company")
    };
    (workplace, $day:literal) => {
        $crate::export_name_sql!("workplace", $day, "e.worksite_name")
    };
    ($of:literal, $day:literal, $imported:literal) => {
        concat!(
            "COALESCE((SELECT r.name FROM ",
            $of,
            "_revisions r WHERE r.org_id = e.org_id AND r.",
            $of,
            "_id = ea.",
            $of,
            "_id ORDER BY r.effective_from > ",
            $day,
            ", abs(r.effective_from - ",
            $day,
            "), r.version DESC LIMIT 1), ",
            $imported,
            ")"
        )
    };
}

/// The register's row source; the correlated reads use the list's `e`, `p`
/// and `ea`. The workplace is the assigned workplace's name today (E-S3a),
/// else the imported worksite text; `workplace_id=` cuts one workplace's
/// register.
pub(crate) const REGISTER_SELECT: &str = concat!(
    "SELECT e.employee_number, e.name, e.birth_date::TEXT AS birth_date, \
    CASE WHEN console_employee_facts(e.org_id,e.id) ? 'phone' THEN console_employee_facts(e.org_id,e.id)->>'phone' ELSE p.phone_e164 END AS phone_e164, \
    ",
    crate::export_name_sql!(workplace, "entity_today()"),
    " AS worksite_name, \
    e.org_unit, e.job, to_char(e.hire_on, 'YYYY-MM-DD') AS hire_date, \
    (SELECT max(r.effective_date) FROM employee_lifecycle_events r \
      WHERE r.org_id = e.org_id AND r.employee_id = e.id \
        AND r.event_type = 'CONTRACT_RENEWAL' AND r.state = 'APPLIED' \
        AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v WHERE v.org_id = r.org_id \
          AND v.voids_event_id = r.id AND v.state = 'APPLIED')) AS renewed_on, \
    COALESCE( \
      (SELECT c.start_date::TEXT || '~' || COALESCE(c.end_date::TEXT, '') \
         FROM employee_contracts c \
        WHERE c.org_id = e.org_id AND c.employee_id = e.id \
          AND NOT EXISTS (SELECT 1 FROM employee_contracts s \
                           WHERE s.org_id = c.org_id AND s.supersedes_id = c.id) \
        ORDER BY c.start_date DESC, c.created_at DESC LIMIT 1), \
      CASE WHEN p.contract_start_date IS NOT NULL OR p.contract_end_date IS NOT NULL \
           THEN COALESCE(p.contract_start_date::TEXT, '') || '~' || COALESCE(p.contract_end_date::TEXT, '') END \
    ) AS contract_term, \
    to_char(e.exit_on, 'YYYY-MM-DD') AS exit_date, \
    (SELECT f.sex FROM employee_register_facts f WHERE f.org_id = e.org_id AND f.employee_id = e.id) AS sex, \
    (SELECT f.career_none FROM employee_register_facts f WHERE f.org_id = e.org_id AND f.employee_id = e.id) AS career_none, \
    ",
    exit_reason_code_sql!(),
    " AS exit_reason_code, \
    (SELECT f.register_note FROM employee_register_facts f WHERE f.org_id = e.org_id AND f.employee_id = e.id) AS register_note, \
    (SELECT a.road_addr_part1 || COALESCE(', ' || a.detail, '') || COALESCE(' ' || a.road_addr_part2, '') \
       FROM employee_register_facts f \
       JOIN employee_addresses a ON a.org_id = f.org_id AND a.id = f.address_id \
      WHERE f.org_id = e.org_id AND f.employee_id = e.id) AS address_line, \
    (SELECT string_agg(concat_ws(' ', c.employer_name, \
              to_char(c.from_month, 'YYYY-MM') || '~' || COALESCE(to_char(c.to_month, 'YYYY-MM'), ''), \
              c.position, c.duty), '; ' ORDER BY c.seq) \
       FROM employee_careers c \
      WHERE c.org_id = e.org_id AND c.employee_id = e.id AND c.voided_at IS NULL) AS careers_line, \
    (SELECT r.label_ko FROM reason_codes r \
      WHERE r.org_id = e.org_id AND r.domain = 'exit_reason' AND r.code = ",
    exit_reason_code_sql!(),
    ") \
      AS exit_reason_tenant_label"
);

/// Each cell's source column or marker (`None` would be an empty cell).
const REGISTER_COLUMNS: [Option<&str>; 17] = [
    Some("employee_number"),
    Some("name"),
    Some(SEX),
    Some("birth_date"),
    Some("address_line"),
    Some("phone_e164"),
    Some("worksite_name"),
    Some("org_unit"),
    Some("job"),
    Some("hire_date"),
    Some("renewed_on"),
    Some("contract_term"),
    Some("exit_date"),
    Some(RETIRED_ON),
    Some(EXIT_REASON),
    Some(CAREERS),
    Some("register_note"),
];

/// Markers for the cells written from a code or a flag.
const SEX: &str = "#sex";
const EXIT_REASON: &str = "#exit_reason";
const CAREERS: &str = "#careers";

/// Marker for the derived exit date column.
const RETIRED_ON: &str = "#retired_on";

/// Exit date = last working day + 1 (decisions #9: `exit_date` is the last
/// working day); empty when the stored date is not an ISO date.
pub fn retired_on(last_working_day: &str) -> String {
    parse_yyyy_mm_dd(last_working_day)
        .ok()
        .and_then(|day| day.checked_add(Duration::days(1)))
        .map(|day| day.to_string())
        .unwrap_or_default()
}

impl ExportLayout {
    pub fn parse(raw: Option<&str>) -> Result<Self, HrError> {
        match raw.map(str::trim).filter(|raw| !raw.is_empty()) {
            None | Some("standard") => Ok(Self::Standard),
            Some("register") => Ok(Self::Register),
            Some(_) => Err(HrError::validation("layout must be standard or register")),
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            Self::Standard => crate::directory::read_export::EMPLOYEE_EXPORT_FILE_NAME,
            Self::Register => "employees-register.csv",
        }
    }

    pub fn header(self) -> &'static str {
        match self {
            Self::Standard => &crate::directory::read_export::CSV_HEADER,
            Self::Register => REGISTER_HEADER,
        }
    }

    pub fn select(self) -> &'static str {
        match self {
            Self::Standard => crate::directory::read_export::EXPORT_SELECT,
            Self::Register => REGISTER_SELECT,
        }
    }

    pub fn push_row(self, csv: &mut String, row: &sqlx::postgres::PgRow) -> Result<(), HrError> {
        if self == Self::Standard {
            return push_csv_row(csv, row);
        }
        for (index, value) in register_cells(row, false)?.iter().enumerate() {
            if index > 0 {
                csv.push(',');
            }
            csv.push_str(&csv_field(value));
        }
        csv.push_str("\r\n");
        Ok(())
    }
}

/// Canonical register cells shared by CSV, the screen, XLSX and PDF.
pub(crate) fn register_cells(
    row: &sqlx::postgres::PgRow,
    masked: bool,
) -> Result<Vec<String>, HrError> {
    REGISTER_COLUMNS
        .iter()
        .map(|column| {
            let value = match column {
                None => String::new(),
                Some(RETIRED_ON) => retired_on(
                    &row.try_get::<Option<String>, _>("exit_date")?
                        .unwrap_or_default(),
                ),
                Some(SEX) => sex_label(&optional_row_text(row, "sex")?).to_owned(),
                // A reason belongs to a leaving date: a report without one is not a leaving yet.
                Some(EXIT_REASON) if optional_row_text(row, "exit_date")?.is_empty() => {
                    String::new()
                }
                Some(EXIT_REASON) => {
                    let code = optional_row_text(row, "exit_reason_code")?;
                    exit_reason_label(&code)
                        .map(str::to_owned)
                        .unwrap_or(optional_row_text(row, "exit_reason_tenant_label")?)
                }
                Some(CAREERS) => match row.try_get::<Option<bool>, _>("career_none")? {
                    Some(true) => CAREER_NONE.to_owned(),
                    _ => optional_row_text(row, "careers_line")?,
                },
                Some("phone_e164") => {
                    let stored = optional_row_text(row, "phone_e164")?;
                    PhoneE164::parse(&stored).map_or(stored, |phone| phone.display())
                }
                Some(key) => optional_row_text(row, key)?,
            };
            Ok(match column.and_then(RevealField::from_column) {
                Some(field) if masked => field.masked(&value),
                _ => value,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use std::collections::BTreeMap;

    use console_hr_domain::import::detect::{SheetDetection, detect};
    use console_hr_domain::import::exit_day::{ExitColumns, ExitDay};
    use console_hr_domain::import::grid::{Cell, GridRow, GridSheet};

    use super::*;
    use crate::directory::read_export::CSV_HEADER;

    #[test]
    fn register_header_matches_its_columns_and_dates_derive() {
        assert_eq!(
            REGISTER_HEADER.trim_end().split(',').count(),
            REGISTER_COLUMNS.len()
        );
        assert_eq!(retired_on("2026-12-31"), "2027-01-01");
        assert_eq!(retired_on("2026.12.31"), "");
        assert_eq!(ExportLayout::parse(None).unwrap(), ExportLayout::Standard);
        assert_eq!(
            ExportLayout::parse(Some("register")).unwrap(),
            ExportLayout::Register
        );
        assert!(ExportLayout::parse(Some("payroll")).is_err());
    }

    /// Both of our exports head the last working day with the form's own words, so that column is read
    /// without a question. Every other exit column of theirs is asked about, as any system's.
    #[test]
    fn an_export_imported_again_takes_the_last_working_day() {
        let register = vec![(12, Some(ExitDay::LastDay)), (13, None)];
        for (header, exits) in [
            (REGISTER_HEADER, register),
            (CSV_HEADER.as_str(), vec![(10, Some(ExitDay::LastDay))]),
        ] {
            let cells = (0..).zip(header.trim_end().split(','));
            let row = GridRow {
                index: 0,
                cells: cells
                    .map(|(c, text)| (c, Cell::Text(text.into())))
                    .collect(),
            };
            let sheet = GridSheet {
                hidden_columns: Vec::new(),
                name: "Export".into(),
                rows: vec![row],
            };
            let found = detect(&sheet, &BTreeMap::new(), None).unwrap();
            let SheetDetection::Mapped { columns, .. } = found else {
                panic!("{header} was not read");
            };
            let read = ExitColumns::of(&columns, &BTreeMap::new()).0;
            let read: Vec<_> = read.iter().map(|exit| (exit.column, exit.day)).collect();
            assert_eq!(read, exits);
        }
    }
}
