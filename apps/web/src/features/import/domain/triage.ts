// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ImportDryRun, ImportPreview, ImportRow } from "./contract";

export type TriageBucket = "all" | "valid" | "warn" | "blocker";

function isHardBlockerRow(row: ImportRow): boolean {
  return row.outcome === "refused" || row.outcome === "unresolved_identity";
}

function isWarningRow(row: ImportRow): boolean {
  if (isHardBlockerRow(row)) return false;
  return (
    row.outcome === "excluded" ||
    // A date in a column that holds no exit says nothing about the person.
    (row.deferred ?? []).some((d) => d.route !== "not_exit") ||
    Boolean(row.unit_name || row.workplace_name) ||
    (row.new_person != null && row.new_person.employee_number == null) ||
    // Coming in unplaced or flagged for backfill: the row has a question, so it is not ready as is.
    row.new_person?.unplaced_reason != null ||
    (row.new_person?.data_health_flags?.length ?? 0) > 0
  );
}

function isValidRow(row: ImportRow): boolean {
  return !isHardBlockerRow(row) && !isWarningRow(row);
}

export function rowTriageBucket(row: ImportRow): Exclude<TriageBucket, "all"> {
  if (isHardBlockerRow(row)) return "blocker";
  if (isWarningRow(row)) return "warn";
  return "valid";
}

export function triageCounts(rows: readonly ImportRow[]): Record<TriageBucket, number> {
  let valid = 0;
  let warn = 0;
  let blocker = 0;
  for (const row of rows) {
    if (isHardBlockerRow(row)) blocker += 1;
    else if (isWarningRow(row)) warn += 1;
    else valid += 1;
  }
  return { all: rows.length, valid, warn, blocker };
}

export function filterTriageRows(rows: readonly ImportRow[], bucket: TriageBucket): ImportRow[] {
  if (bucket === "all") return [...rows];
  if (bucket === "blocker") return rows.filter(isHardBlockerRow);
  if (bucket === "warn") return rows.filter(isWarningRow);
  return rows.filter(isValidRow);
}

const KNOWN_HINT_CODES = new Set([
  "invalid_date",
  "two_digit_year",
  "rrn_mod11_invalid",
  "rrn_invalid",
  "id_type_invalid",
  "id_type_rrn_mismatch",
  "not_issued_requires_pre_hire",
  "not_issued_with_rrn",
  "not_issued_secondary_key_required",
  "duplicate_candidate",
  "hire_date_required",
  "missing_hire_date",
  "phone_unstored",
  "file_company_missing",
  "file_workplace_missing",
  "file_company_unknown",
  "file_workplace_unknown",
  "unit_to_create",
  "identity_number_required",
  "workplace_conflict",
  "status_conflict",
  "identity_conflict",
  "employee_number_taken",
  "duplicate_in_file",
  "exit_date_required",
  "leave_start_required",
  "leave_type_unmapped",
  "leave_return_required",
  "status_unmapped",
  "former_load_closed",
]);

export function rowRemediationHintKey(row: ImportRow): string | null {
  if (row.outcome === "unresolved_identity") return "importReview.hint.unresolved_identity";
  if (row.outcome === "refused" && row.refusal_code === "identity_mismatch") {
    // Worded by how the person on file was found; the hint names the differing field.
    const basis = row.matched_by === "rrn" || row.matched_by === "pick" ? row.matched_by : "employee_number";
    return `importReview.hint.identity_mismatch.${basis}`;
  }
  if (row.outcome === "refused" && row.refusal_code && KNOWN_HINT_CODES.has(row.refusal_code)) {
    return `importReview.hint.${row.refusal_code}`;
  }
  return null;
}

export function itemRemediationHintKey(reason: string, row?: ImportRow): string | null {
  if (reason === "unresolved_identity") return "importReview.hint.unresolved_identity";
  if (reason === "identity_mismatch" && row) return rowRemediationHintKey(row);
  return KNOWN_HINT_CODES.has(reason) ? `importReview.hint.${reason}` : null;
}

export function hasMappedSexColumn(preview: Pick<ImportPreview, "columns"> | null | undefined): boolean {
  return Boolean(preview?.columns.some((col) => col.target === "sex"));
}

export function firstActionableRowKey(dry: Pick<ImportDryRun, "rows">): string | null {
  return (
    dry.rows.find(isHardBlockerRow)?.source_key ??
    dry.rows.find(isWarningRow)?.source_key ??
    dry.rows[0]?.source_key ??
    null
  );
}
