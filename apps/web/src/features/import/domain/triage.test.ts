// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { ImportPreview, ImportRow } from "./contract";
import {
  filterTriageRows,
  firstActionableRowKey,
  hasMappedSexColumn,
  itemRemediationHintKey,
  rowRemediationHintKey,
  rowTriageBucket,
  triageCounts,
} from "./triage";

const mkRow = (over: Partial<ImportRow>): ImportRow => ({
  source_key: `k-${over.row ?? 1}`,
  sheet: "Sheet1",
  row: 1,
  name: "Test Person",
  outcome: "insert",
  ...over,
});

test("separates hard blockers, warnings, and clean ready rows", () => {
  const rows: ImportRow[] = [
    mkRow({ row: 1, outcome: "insert", new_person: { status: "ACTIVE", hire_date: "2024-01-01", migrated_former: false, employee_number: "1001", sex: "MALE" } }),
    mkRow({ row: 2, outcome: "update", deferred: [{ field: "org_unit", route: "lifecycle_transfer" }] }),
    mkRow({ row: 3, outcome: "insert", unit_name: "UnmappedUnit", new_person: { status: "ACTIVE", hire_date: "2024-01-01", migrated_former: false, employee_number: null } }),
    mkRow({ row: 4, outcome: "refused", refusal_code: "invalid_date", refusal_field: "hire_date" }),
    mkRow({ row: 5, outcome: "unresolved_identity" }),
  ];

  expect(triageCounts(rows)).toEqual({ all: 5, valid: 1, warn: 2, blocker: 2 });
  expect(rowTriageBucket(rows[0]!)).toBe("valid");
  expect(rowTriageBucket(rows[1]!)).toBe("warn");
  expect(rowTriageBucket(rows[3]!)).toBe("blocker");
  expect(rowTriageBucket(rows[4]!)).toBe("blocker");
  expect(filterTriageRows(rows, "blocker").map((r) => r.row)).toEqual([4, 5]);
  expect(filterTriageRows(rows, "warn").map((r) => r.row)).toEqual([2, 3]);
  expect(filterTriageRows(rows, "valid").map((r) => r.row)).toEqual([1]);
  expect(firstActionableRowKey({ rows })).toBe("k-4");
});

test("a person who comes in unplaced or flagged for backfill is a warning, so no row with a question counts as ready", () => {
  const person = { status: "ACTIVE", hire_date: "2024-01-01", migrated_former: false, employee_number: "1001" } as const;
  const rows: ImportRow[] = [
    mkRow({ row: 1, new_person: { ...person } }),
    mkRow({ row: 2, new_person: { ...person, unplaced_reason: "no_place" } }),
    mkRow({ row: 3, new_person: { ...person, data_health_flags: ["leave_start_missing"] } }),
  ];
  expect(triageCounts(rows)).toEqual({ all: 3, valid: 1, warn: 2, blocker: 0 });
});

test("maps invalid_date, two_digit_year, and identity/identifier refusals to explicit remediation hints", () => {
  expect(rowRemediationHintKey(mkRow({ outcome: "refused", refusal_code: "invalid_date" }))).toBe("importReview.hint.invalid_date");
  expect(rowRemediationHintKey(mkRow({ outcome: "refused", refusal_code: "two_digit_year" }))).toBe("importReview.hint.two_digit_year");
  expect(rowRemediationHintKey(mkRow({ outcome: "refused", refusal_code: "end_before_contract_start" }))).toBe("importReview.hint.end_before_contract_start");
  expect(rowRemediationHintKey(mkRow({ outcome: "refused", refusal_code: "rrn_mod11_invalid" }))).toBe("importReview.hint.rrn_mod11_invalid");
  expect(rowRemediationHintKey(mkRow({ outcome: "refused", refusal_code: "not_issued_requires_pre_hire" }))).toBe("importReview.hint.not_issued_requires_pre_hire");
  expect(rowRemediationHintKey(mkRow({ outcome: "refused", refusal_code: "id_type_rrn_mismatch" }))).toBe("importReview.hint.id_type_rrn_mismatch");
  expect(rowRemediationHintKey(mkRow({ outcome: "refused", refusal_code: "status_conflict" }))).toBe("importReview.hint.status_conflict");
  expect(rowRemediationHintKey(mkRow({ outcome: "unresolved_identity" }))).toBe("importReview.hint.unresolved_identity");
  expect(rowRemediationHintKey(mkRow({ outcome: "insert" }))).toBeNull();
});

test("detects whether sex was explicitly mapped in preview columns for derived-sex hints", () => {
  const withoutSex = { columns: [{ source_header: "rrn", normalized_header: "rrn", classification: "restricted", preview_allowed: false }] } as ImportPreview;
  const withSex = { columns: [{ source_header: "sex", normalized_header: "sex", target: "sex", classification: "canonical", preview_allowed: true }] } as ImportPreview;
  expect(hasMappedSexColumn(withoutSex)).toBe(false);
  expect(hasMappedSexColumn(withSex)).toBe(true);
});

test("an identity mismatch hint says how the person on file was found", () => {
  const mismatch = (matched_by: ImportRow["matched_by"]) =>
    mkRow({ outcome: "refused", refusal_code: "identity_mismatch", refusal_field: "name", matched_by });
  expect(rowRemediationHintKey(mismatch("rrn"))).toBe("importReview.hint.identity_mismatch.rrn");
  expect(rowRemediationHintKey(mismatch("employee_number"))).toBe("importReview.hint.identity_mismatch.employee_number");
  expect(rowRemediationHintKey(mismatch("alias"))).toBe("importReview.hint.identity_mismatch.employee_number");
  expect(rowRemediationHintKey(mismatch("pick"))).toBe("importReview.hint.identity_mismatch.pick");
  // The queue item for that row takes the same words.
  expect(itemRemediationHintKey("identity_mismatch", mismatch("rrn"))).toBe("importReview.hint.identity_mismatch.rrn");
  expect(itemRemediationHintKey("invalid_date")).toBe("importReview.hint.invalid_date");
});
