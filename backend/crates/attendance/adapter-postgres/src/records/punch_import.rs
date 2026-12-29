// SPDX-License-Identifier: LicenseRef-Proprietary
//! Persists parsed device/CSV/XLSX punch rows into `attendance_batches`
//! (`source = 'IMPORT'`, `evidence_kind = 'DEVICE_FILE'`) and
//! `attendance_entries` with integer-minute KST precision.

use std::collections::HashSet;

use console_attendance_application::CallerScope;
use console_attendance_application::punch_import::{
    LongSpanConfirmationKey, ParsedPunchRow, PunchBatchImportReceipt, PunchImportLongSpan,
    PunchImportRowError,
};
use console_attendance_application::records::{Evidence, EvidenceKind, MAX_CELLS};
use console_attendance_application::records_read::MarkCounts;
use console_kernel_core::OrgId;
use console_platform_db::{with_audits, with_org_snapshot};
use serde_json::json;
use time::Date;
use uuid::Uuid;

#[path = "punch_import_people.rs"]
mod people;
#[path = "punch_import_resolve.rs"]
mod resolve;

use super::cells::{Judging, judge};
use super::save::{tally, write_batch};
use super::save_rules::deltas;
use crate::PgAttendanceStore;
use crate::schedule::{ScheduleStoreError, claim_key, codes, fingerprint};

const MAX_EVIDENCE_NOTE_CHARS: usize = 500;

fn build_import_evidence_note(
    filename: &str,
    evidence_note: Option<&str>,
) -> Result<String, ScheduleStoreError> {
    let file = filename.trim();
    if file.is_empty() {
        return Err(ScheduleStoreError::Invalid(codes::REASON_INVALID));
    }
    let combined = evidence_note
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| file.to_owned(), |note| format!("{file} — {note}"));
    if combined.chars().count() > MAX_EVIDENCE_NOTE_CHARS {
        return Err(ScheduleStoreError::Invalid(codes::REASON_INVALID));
    }
    Ok(combined)
}

fn sort_errors(errors: &mut [PunchImportRowError]) {
    errors.sort_by(|a, b| {
        a.row_number
            .cmp(&b.row_number)
            .then_with(|| a.code.cmp(&b.code))
            .then_with(|| a.message.cmp(&b.message))
    });
}

fn empty_receipt(
    dry_run: bool,
    filename: String,
    parsed_rows: usize,
    mut errors: Vec<PunchImportRowError>,
    long_spans: Vec<PunchImportLongSpan>,
) -> PunchBatchImportReceipt {
    sort_errors(&mut errors);
    PunchBatchImportReceipt {
        dry_run,
        committed: false,
        batch_id: None,
        filename,
        source: "IMPORT",
        evidence_kind: "DEVICE_FILE",
        parsed_rows,
        imported_cells: 0,
        unchanged_cells: 0,
        error_count: errors.len(),
        errors,
        long_spans,
        declared_kept: Vec::new(),
        unread_columns: Vec::new(),
        unnamed_rows: 0,
        subjects: Vec::new(),
        closes: MarkCounts::default(),
        opens: MarkCounts::default(),
    }
}

impl PgAttendanceStore {
    #[allow(clippy::too_many_arguments)]
    pub async fn import_punch_batch(
        &self,
        caller: &CallerScope,
        key: &str,
        filename: String,
        evidence_note: Option<String>,
        dry_run: bool,
        rows: Vec<ParsedPunchRow>,
        mut parse_errors: Vec<PunchImportRowError>,
        mut confirmed_long_spans: Vec<LongSpanConfirmationKey>,
    ) -> Result<(PunchBatchImportReceipt, bool), ScheduleStoreError> {
        let parsed_rows = rows.len() + parse_errors.len();
        if rows.len() > MAX_CELLS {
            return Err(ScheduleStoreError::Invalid(codes::BATCH_TOO_LARGE));
        }
        if rows.is_empty() && parse_errors.is_empty() {
            return Err(ScheduleStoreError::Invalid(codes::NOTHING_TO_SAVE));
        }
        confirmed_long_spans.sort();
        confirmed_long_spans.dedup();
        let confirmed_set: HashSet<(Uuid, Date)> = confirmed_long_spans
            .iter()
            .map(|k| (k.employee_id, k.work_date))
            .collect();

        let evidence = Evidence {
            kind: EvidenceKind::DeviceFile,
            note: Some(build_import_evidence_note(
                &filename,
                evidence_note.as_deref(),
            )?),
            confirmer_employee_id: None,
        };

        if dry_run {
            let caller = caller.clone();
            return with_org_snapshot::<_, _, ScheduleStoreError>(
                &self.pool,
                OrgId::from_uuid(caller.org_id),
                move |tx| {
                    Box::pin(async move {
                        let people = people::load_people(tx, &rows).await?;
                        let current = resolve::load_current_for_rows(tx, &rows, &people).await?;
                        let (built, resolve_errors, held) =
                            resolve::build_cells(&rows, &people, &current, &confirmed_set);
                        parse_errors.extend(resolve_errors);
                        let (held, mut subjects) = resolve::held_errors(tx, &caller, held).await?;
                        parse_errors.extend(held);
                        let cell_inputs = built.iter().map(|b| b.cell.clone()).collect();
                        let mut judged = if built.is_empty() {
                            Vec::new()
                        } else {
                            judge(tx, &caller, cell_inputs, Judging::Preview, false).await?
                        };
                        subjects.extend(resolve::subjects(&caller, &judged));
                        let declared_kept =
                            resolve::keep_declared(&caller, &mut judged, &built, &current);
                        let (judged_errors, long_spans) =
                            resolve::collect_judged_outcomes(&mut judged, &built);
                        parse_errors.extend(judged_errors);
                        sort_errors(&mut parse_errors);
                        let (imported_cells, unchanged_cells) = tally(&judged);
                        let (closes, opens) = deltas(&judged);
                        Ok((
                            PunchBatchImportReceipt {
                                dry_run: true,
                                committed: false,
                                batch_id: None,
                                filename,
                                source: "IMPORT",
                                evidence_kind: "DEVICE_FILE",
                                parsed_rows,
                                imported_cells,
                                unchanged_cells,
                                error_count: parse_errors.len(),
                                errors: parse_errors,
                                long_spans,
                                declared_kept,
                                unread_columns: Vec::new(),
                                unnamed_rows: 0,
                                subjects,
                                closes,
                                opens,
                            },
                            false,
                        ))
                    })
                },
            )
            .await;
        }

        if !parse_errors.is_empty() {
            return Ok((
                empty_receipt(false, filename, parsed_rows, parse_errors, Vec::new()),
                false,
            ));
        }

        let print = fingerprint(&json!([filename, evidence, rows, confirmed_long_spans]));
        let (caller, key) = (caller.clone(), key.to_owned());
        with_audits::<_, _, ScheduleStoreError>(
            &self.pool,
            OrgId::from_uuid(caller.org_id),
            move |tx| {
                Box::pin(async move {
                    let key = claim_key(tx, &caller, &key).await?;
                    let prior: Option<(Uuid, String, i32)> = sqlx::query_as(
                        "SELECT id, request_fingerprint, cells FROM attendance_batches \
                         WHERE idempotency_key = $1",
                    )
                    .bind(&key)
                    .fetch_optional(tx.as_mut())
                    .await?;
                    if let Some((batch, stored, cells)) = prior {
                        if stored != print {
                            return Err(ScheduleStoreError::Conflict(
                                codes::IDEMPOTENCY_KEY_REUSED,
                            ));
                        }
                        let mut receipt =
                            empty_receipt(false, filename, parsed_rows, Vec::new(), Vec::new());
                        receipt.committed = true;
                        receipt.batch_id = Some(batch);
                        receipt.imported_cells = i64::from(cells);
                        return Ok(((receipt, false), Vec::new()));
                    }

                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 7320))")
                        .bind(caller.org_id)
                        .execute(tx.as_mut())
                        .await?;
                    let people = people::load_people(tx, &rows).await?;
                    let current = resolve::load_current_for_rows(tx, &rows, &people).await?;
                    let (built, mut errors, held) =
                        resolve::build_cells(&rows, &people, &current, &confirmed_set);
                    let (held, mut subjects) = resolve::held_errors(tx, &caller, held).await?;
                    errors.extend(held);
                    if !errors.is_empty() || built.is_empty() {
                        let mut receipt =
                            empty_receipt(false, filename, parsed_rows, errors, Vec::new());
                        receipt.subjects = subjects;
                        return Ok(((receipt, false), Vec::new()));
                    }
                    let cell_inputs = built.iter().map(|b| b.cell.clone()).collect();
                    let mut judged = judge(tx, &caller, cell_inputs, Judging::Save, false).await?;
                    subjects.extend(resolve::subjects(&caller, &judged));
                    let declared_kept =
                        resolve::keep_declared(&caller, &mut judged, &built, &current);
                    let (judged_errors, long_spans) =
                        resolve::collect_judged_outcomes(&mut judged, &built);
                    errors.extend(judged_errors);
                    if !errors.is_empty() {
                        let mut receipt =
                            empty_receipt(false, filename, parsed_rows, errors, long_spans);
                        receipt.subjects = subjects;
                        return Ok(((receipt, false), Vec::new()));
                    }
                    let (imported_cells, unchanged_cells) = tally(&judged);
                    let (closes, opens) = deltas(&judged);
                    if imported_cells == 0 {
                        let mut receipt =
                            empty_receipt(false, filename, parsed_rows, Vec::new(), long_spans);
                        receipt.subjects = subjects;
                        receipt.declared_kept = declared_kept;
                        receipt.unchanged_cells = unchanged_cells;
                        receipt.closes = closes;
                        receipt.opens = opens;
                        return Ok(((receipt, false), Vec::new()));
                    }
                    let (batch, events) = write_batch(
                        tx,
                        &caller,
                        (key.as_str(), print.as_str()),
                        ("IMPORT", &evidence),
                        &judged,
                        None,
                    )
                    .await?;
                    Ok((
                        (
                            PunchBatchImportReceipt {
                                dry_run: false,
                                committed: true,
                                batch_id: Some(batch),
                                filename,
                                source: "IMPORT",
                                evidence_kind: "DEVICE_FILE",
                                parsed_rows,
                                imported_cells,
                                unchanged_cells,
                                error_count: 0,
                                errors: Vec::new(),
                                long_spans,
                                declared_kept,
                                unread_columns: Vec::new(),
                                unnamed_rows: 0,
                                subjects,
                                closes,
                                opens,
                            },
                            true,
                        ),
                        events,
                    ))
                })
            },
        )
        .await
    }
}

#[cfg(test)]
#[path = "punch_import_tests.rs"]
mod tests;
