// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { parseCatalogEntry, parseDraftRecord, parseSimulationOutcome } from "./api/policy";

test("parseDraftRecord binds real backend wire fields including review_status and normalized_row", () => {
  const record = parseDraftRecord({
    id: "00000000-0000-4000-8000-000000000001",
    draft_key: "hr.self_read",
    title: "Employee self profile read",
    normalized_row: {
      effect: "forbid",
      action: "edit",
      resource_type: "payroll_run",
      conditions: [{ attr: "legal_hold", op: "eq", value: { kind: "bool", value: true } }],
    },
    generated_policy_text: 'forbid(principal, action == Action::"edit", resource);',
    validation_status: "invalid",
    validation_errors: ["undeclared resource attribute"],
    review_status: "review_pending",
    reviewer_id: null,
    created_by: "00000000-0000-4000-8000-000000000002",
    created_at: "2026-10-01T00:00:00Z",
    updated_at: "2026-10-02T00:00:00Z",
  });

  expect(record.review_status).toBe("review_pending");
  expect(record.normalized_row).toEqual({
    effect: "forbid",
    action: "edit",
    resource_type: "payroll_run",
    conditions: [{ attr: "legal_hold", op: "eq", value: { kind: "bool", value: true } }],
  });
  expect(record.generated_policy_text).toBe('forbid(principal, action == Action::"edit", resource);');
  expect(record.validation_errors).toEqual(["undeclared resource attribute"]);
});

test("parseCatalogEntry reads stable_key, source, and validation_status", () => {
  const entry = parseCatalogEntry({
    id: "00000000-0000-4000-8000-000000000010",
    stable_key: "pol.hr_baseline",
    title: "Default HR baseline",
    effect: "permit",
    status: "enforced",
    source: "seed",
    validation_status: "valid",
    updated_at: "2026-10-02T00:00:00Z",
  });

  expect(entry).toEqual({
    id: "00000000-0000-4000-8000-000000000010",
    stable_key: "pol.hr_baseline",
    title: "Default HR baseline",
    effect: "permit",
    status: "enforced",
    source: "seed",
    validation_status: "valid",
    updated_at: "2026-10-02T00:00:00Z",
  });
});

test("parseSimulationOutcome fails closed to deny on missing or malformed payloads", () => {
  expect(parseSimulationOutcome(null)).toEqual({
    effect: "deny",
    determining_policies: [],
    errors: [],
    reason: "",
  });
  expect(
    parseSimulationOutcome({
      effect: "allow",
      determining_policies: ["pol-1"],
      errors: [],
      reason: "matched",
    }),
  ).toEqual({
    effect: "allow",
    determining_policies: ["pol-1"],
    errors: [],
    reason: "matched",
  });
});
