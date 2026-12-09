// SPDX-License-Identifier: LicenseRef-Proprietary
//! Persists parsed device/CSV/XLSX punch rows into `attendance_batches`
//! (`source = 'IMPORT'`, `evidence_kind = 'DEVICE_FILE'`) and
//! `attendance_entries` with integer-minute KST precision.

use console_attendance_application::CallerScope;
use console_attendance_application::punch_import::{
    ParsedPunchRow, PunchBatchImportReceipt, PunchImportRowError,
};
use console_attendance_application::records::{Evidence, EvidenceKind, MAX_CELLS};
use console_attendance_application::records_read::MarkCounts;
use console_kernel_core::OrgId;
use console_platform_db::{with_audits, with_org_snapshot};
use serde_json::json;
use uuid::Uuid;

#[path = "punch_import_resolve.rs"]
mod resolve;

use super::cells::{Judging, deltas, judge};
use super::save::{tally, write_batch};
use crate::PgAttendanceStore;
use crate::schedule::{ScheduleStoreError, claim_key, codes, fingerprint};

fn error_receipt(
    dry_run: bool,
    filename: String,
    parsed_rows: usize,
    errors: Vec<PunchImportRowError>,
) -> PunchBatchImportReceipt {
    PunchBatchImportReceipt {
        dry_run,
        batch_id: None,
        filename,
        source: "IMPORT",
        evidence_kind: "DEVICE_FILE",
        parsed_rows,
        imported_cells: 0,
        unchanged_cells: 0,
        error_count: errors.len(),
        errors,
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
    ) -> Result<(PunchBatchImportReceipt, bool), ScheduleStoreError> {
        let parsed_rows = rows.len();
        if rows.len() > MAX_CELLS {
            return Err(ScheduleStoreError::Invalid(codes::BATCH_TOO_LARGE));
        }
        if rows.is_empty() && parse_errors.is_empty() {
            return Err(ScheduleStoreError::Invalid(codes::NOTHING_TO_SAVE));
        }
        let evidence = Evidence {
            kind: EvidenceKind::DeviceFile,
            note: Some(
                evidence_note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| filename.clone(), |note| format!("{filename} — {note}")),
            ),
            confirmer_employee_id: None,
        };

        if dry_run {
            let caller = caller.clone();
            return with_org_snapshot::<_, _, ScheduleStoreError>(
                &self.pool,
                OrgId::from_uuid(caller.org_id),
                move |tx| {
                    Box::pin(async move {
                        let (by_number, known_ids) =
                            resolve::resolve_employee_numbers(tx, &rows).await?;
                        let current =
                            resolve::load_current_for_rows(tx, &rows, &by_number, &known_ids)
                                .await?;
                        let (cells, resolve_errors) =
                            resolve::build_cells(&rows, &by_number, &known_ids, &current);
                        parse_errors.extend(resolve_errors);
                        let judged = if cells.is_empty() {
                            Vec::new()
                        } else {
                            judge(tx, &caller, cells, Judging::Preview).await?
                        };
                        parse_errors.extend(resolve::collect_judged_errors(&judged));
                        let (imported_cells, unchanged_cells) = tally(&judged);
                        let (closes, opens) = deltas(&judged);
                        Ok((
                            PunchBatchImportReceipt {
                                dry_run: true,
                                batch_id: None,
                                filename,
                                source: "IMPORT",
                                evidence_kind: "DEVICE_FILE",
                                parsed_rows,
                                imported_cells,
                                unchanged_cells,
                                error_count: parse_errors.len(),
                                errors: parse_errors,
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
                error_receipt(false, filename, parsed_rows, parse_errors),
                false,
            ));
        }

        let print = fingerprint(&json!([filename, evidence, rows]));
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
                        let mut receipt = error_receipt(false, filename, parsed_rows, Vec::new());
                        receipt.batch_id = Some(batch);
                        receipt.imported_cells = i64::from(cells);
                        return Ok(((receipt, false), Vec::new()));
                    }

                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 7320))")
                        .bind(caller.org_id)
                        .execute(tx.as_mut())
                        .await?;
                    let (by_number, known_ids) =
                        resolve::resolve_employee_numbers(tx, &rows).await?;
                    let current =
                        resolve::load_current_for_rows(tx, &rows, &by_number, &known_ids).await?;
                    let (cells, mut errors) =
                        resolve::build_cells(&rows, &by_number, &known_ids, &current);
                    if !errors.is_empty() || cells.is_empty() {
                        return Ok((
                            (error_receipt(false, filename, parsed_rows, errors), false),
                            Vec::new(),
                        ));
                    }
                    let judged = judge(tx, &caller, cells, Judging::Save).await?;
                    errors.extend(resolve::collect_judged_errors(&judged));
                    if !errors.is_empty() {
                        return Ok((
                            (error_receipt(false, filename, parsed_rows, errors), false),
                            Vec::new(),
                        ));
                    }
                    let (imported_cells, unchanged_cells) = tally(&judged);
                    let (closes, opens) = deltas(&judged);
                    if imported_cells == 0 {
                        let mut receipt = error_receipt(false, filename, parsed_rows, Vec::new());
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
                                batch_id: Some(batch),
                                filename,
                                source: "IMPORT",
                                evidence_kind: "DEVICE_FILE",
                                parsed_rows,
                                imported_cells,
                                unchanged_cells,
                                error_count: 0,
                                errors: Vec::new(),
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
